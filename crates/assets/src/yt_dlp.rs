//! Keeping yt-dlp current without a release of this application.

use std::{fs, path::PathBuf};

use pt_domain::ports::Monitor;

use crate::{
    catalog::{Platform, YT_DLP_FOLDER},
    error::AssetError,
    fetch::{Remote, Size},
    store::{Store, Tool, make_executable, put},
};

pub(crate) const RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases";
const CHECKSUMS: &str = "SHA2-256SUMS";
const CHECKSUMS_BYTES: usize = 64 * 1024;
/// The checksums say nothing about sizes; the program is around 40 MB.
const PROGRAM_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Update {
    /// The installed version is the last one published.
    AlreadyCurrent {
        version: String,
    },
    Installed {
        version: String,
        path: PathBuf,
    },
}

/// The date of a release, `2026.12.12`, and a fourth number when a day has several.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version(Vec<u32>);

impl Version {
    /// It names a folder and a part of a URL, so nothing else is accepted.
    fn parse(text: &str) -> Option<Self> {
        let numbers: Vec<u32> = text
            .split('.')
            .map(|part| {
                let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
                digits.then(|| part.parse().ok()).flatten()
            })
            .collect::<Option<_>>()?;
        matches!(numbers.len(), 3 | 4).then_some(Self(numbers))
    }
}

impl Store {
    /// The newest version in the managed directory.
    pub(crate) fn newest_yt_dlp(&self) -> Option<(Version, PathBuf)> {
        self.yt_dlp_versions()
            .into_iter()
            .map(|(version, folder)| (version, folder.join(Tool::YtDlp.file_name())))
            .filter(|(_, program)| program.is_file())
            .max()
    }

    fn yt_dlp_versions(&self) -> Vec<(Version, PathBuf)> {
        let Ok(folders) = fs::read_dir(self.folder(YT_DLP_FOLDER)) else {
            return Vec::new();
        };
        folders
            .flatten()
            .filter_map(|folder| {
                let version = Version::parse(folder.file_name().to_str()?)?;
                Some((version, folder.path()))
            })
            .collect()
    }

    pub(crate) fn update_yt_dlp_from(
        &self,
        releases: &str,
        monitor: &dyn Monitor,
    ) -> Result<Update, AssetError> {
        let published_as = match Platform::current() {
            Some(Platform::WindowsX64) => "yt-dlp.exe",
            Some(Platform::LinuxX64) => "yt-dlp_linux",
            None => return Err(AssetError::UnsupportedPlatform("yt-dlp")),
        };
        // The page of the last release redirects to its tag. The API says it too, but it refuses
        // an address after a few requests.
        let location = self
            .fetcher
            .redirection(&format!("{releases}/latest"), monitor)?;
        let tag = location.rsplit('/').next().unwrap_or_default();
        let version = Version::parse(tag)
            .ok_or_else(|| AssetError::BadRelease(format!("{location} is not a version")))?;
        if self
            .newest_yt_dlp()
            .is_some_and(|(newest, _)| newest >= version)
        {
            return Ok(Update::AlreadyCurrent {
                version: tag.to_owned(),
            });
        }

        let release = format!("{releases}/download/{tag}");
        let checksums =
            self.fetcher
                .text(&format!("{release}/{CHECKSUMS}"), CHECKSUMS_BYTES, monitor)?;
        let sha256 = checksum_of(published_as, &checksums).ok_or_else(|| {
            AssetError::BadRelease(format!("no checksum for {published_as} in {tag}"))
        })?;
        let path = self
            .folder(YT_DLP_FOLDER)
            .join(tag)
            .join(Tool::YtDlp.file_name());
        let remote = Remote {
            url: &format!("{release}/{published_as}"),
            sha256: &sha256,
            size: Size::AtMost(PROGRAM_BYTES),
        };
        self.with_download(
            &remote,
            monitor,
            || path.is_file(),
            |download| {
                make_executable(download)?;
                put(download, &path)
            },
        )?;
        self.remove_yt_dlp_before(&version);
        Ok(Update::Installed {
            version: tag.to_owned(),
            path,
        })
    }

    /// Windows does not delete a version that is running; the next update will.
    fn remove_yt_dlp_before(&self, version: &Version) {
        for (old, folder) in self.yt_dlp_versions() {
            if old < *version
                && let Err(error) = fs::remove_dir_all(&folder)
            {
                tracing::debug!(%error, path = %folder.display(), "an old version stays");
            }
        }
    }
}

/// Lines are `<hash>  <file>`, as `sha256sum` writes them.
fn checksum_of(file: &str, checksums: &str) -> Option<String> {
    checksums.lines().find_map(|line| {
        let (hash, name) = line.split_once(char::is_whitespace)?;
        let wanted = name.trim_start().trim_start_matches('*').trim_end() == file;
        let is_hash = hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit());
        (wanted && is_hash).then(|| hash.to_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use pt_domain::ports::Unmonitored;
    use tempfile::TempDir;

    use super::*;
    use crate::{
        catalog,
        fetch::Fetcher,
        test_server::{Reply, Server, sha256},
    };

    const PROGRAM: &[u8] = b"a new yt-dlp";

    /// A project whose last release is `tag`, with these checksums for its files.
    fn project(tag: &'static str, hash: String) -> Server {
        Server::start(move |request, _| match request.path.as_str() {
            "/releases/latest" => {
                let mut reply = Reply::status(302);
                reply
                    .headers
                    .push(format!("Location: https://example.org/releases/tag/{tag}"));
                reply
            }
            path if path == format!("/releases/download/{tag}/{CHECKSUMS}") => Reply::whole(
                format!("{hash}  yt-dlp.exe\n{hash}  yt-dlp_linux\n{hash}  other\n").as_bytes(),
            ),
            path if path.starts_with(&format!("/releases/download/{tag}/yt-dlp")) => {
                Reply::file(PROGRAM, request)
            }
            _ => Reply::status(404),
        })
    }

    fn store_with(versions: &[&str]) -> (TempDir, Store) {
        let folder = tempfile::tempdir().unwrap();
        let store = Store {
            root: folder.path().to_owned(),
            fetcher: Fetcher::for_tests(),
        };
        for version in versions {
            let folder = store.root.join(YT_DLP_FOLDER).join(version);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(Tool::YtDlp.file_name()), *version).unwrap();
        }
        (folder, store)
    }

    fn update(store: &Store, server: &Server) -> Result<Update, AssetError> {
        store.update_yt_dlp_from(&server.url("releases"), &Unmonitored)
    }

    #[test]
    fn a_newer_release_replaces_the_installed_one() {
        let (_folder, store) = store_with(&["2026.9.30", "2026.12.12"]);
        let server = project("2027.01.05", sha256(PROGRAM));
        let Update::Installed { version, path } = update(&store, &server).unwrap() else {
            panic!("nothing was installed");
        };
        assert_eq!(version, "2027.01.05");
        assert_eq!(fs::read(&path).unwrap(), PROGRAM);
        assert_eq!(store.tool(Tool::YtDlp), Some(path));
        assert_eq!(store.yt_dlp_versions().len(), 1);

        let again = update(&store, &server).unwrap();
        assert_eq!(
            again,
            Update::AlreadyCurrent {
                version: "2027.01.05".into()
            }
        );
        // The redirection, the checksums, the program and the second redirection.
        assert_eq!(server.requests().len(), 4);
    }

    #[test]
    fn a_program_that_is_not_the_published_one_is_refused() {
        let (_folder, store) = store_with(&["2026.12.12"]);
        let server = project("2027.01.05", sha256(b"something else"));
        assert!(matches!(
            update(&store, &server),
            Err(AssetError::WrongHash { .. })
        ));
        let (version, _) = store.newest_yt_dlp().unwrap();
        assert_eq!(version, Version(vec![2026, 12, 12]));
        assert_eq!(store.yt_dlp_versions().len(), 1);
    }

    #[test]
    fn a_release_that_makes_no_sense_changes_nothing() {
        let (_folder, store) = store_with(&[]);
        for (tag, hash) in [
            ("..", sha256(PROGRAM)),
            ("nightly", sha256(PROGRAM)),
            ("2027.01.05", "not a hash".to_owned()),
        ] {
            let server = project(tag, hash);
            assert!(matches!(
                update(&store, &server),
                Err(AssetError::BadRelease(_))
            ));
        }
        assert!(store.newest_yt_dlp().is_none());
    }

    #[test]
    fn versions_are_compared_as_dates() {
        let version = |text| Version::parse(text).unwrap();
        assert!(version("2026.12.12") > version("2026.9.30"));
        assert!(version("2026.12.12.1") > version("2026.12.12"));
        assert_eq!(version("2026.02.04"), version("2026.2.4"));
        for text in [
            "",
            "2026",
            "2026.12",
            "2026..12",
            "2026.12.12/..",
            "+1.2.3",
            "a.b.c",
        ] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
    }

    #[test]
    fn the_checksum_of_the_whole_name_is_taken() {
        let (first, second) = ("a".repeat(64), "B".repeat(64));
        let sums = format!("{first}  yt-dlp.exe.old\n{second} *yt-dlp.exe\r\nshort  yt-dlp\n");
        assert_eq!(checksum_of("yt-dlp.exe", &sums), Some("b".repeat(64)));
        assert_eq!(checksum_of("yt-dlp", &sums), None);
    }

    #[test]
    fn the_pinned_version_can_be_updated_like_any_other() {
        for asset in catalog::TOOLS.iter().filter(|a| a.id == catalog::YT_DLP) {
            assert!(Version::parse(asset.version).is_some());
        }
    }
}
