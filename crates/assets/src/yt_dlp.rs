//! Keeping yt-dlp current without a release of this application.
//!
//! Sites change and old versions stop working, so a later version than the one in the catalog can
//! be installed when the user asks. Nothing here looks for one by itself.
//!
//! # What is checked, and what that proves
//!
//! The version of the catalog is known byte by byte. A later one cannot be, and is trusted because
//! of who published it:
//!
//! 1. yt-dlp signs the checksums of each release, and the key that made the signature is compiled
//!    in here. Neither the network, nor GitHub, nor anybody who can only change the files of a
//!    release can give us something else.
//! 2. The program has the signed checksum.
//! 3. It runs on this computer and says it is the version it was published as. An old release is
//!    signed too, and its checksums do not name their version.
//!
//! What it does not prove:
//!
//! - That the release does what it should. The key is a secret of the workflow that builds yt-dlp:
//!   whoever takes over that repository gets what they want signed.
//! - That there is nothing newer. Whoever answers for GitHub can hide a release.
//! - That the key is still good. If yt-dlp changes it, updates stop until a new version of this
//!   application knows the new one.
//!
//! # Where the versions are
//!
//! Each one has its folder, and the newest is the one in use. An update leaves in place the one it
//! replaces and the one of the catalog, so going back is deleting it.

use std::{
    fs, io,
    path::{Path, PathBuf},
};

use pt_domain::ports::{Monitor, PortError};

use crate::{
    catalog::{self, Platform, YT_DLP_FOLDER},
    error::AssetError,
    fetch::{Remote, Size},
    openpgp,
    store::{DOWNLOADS, Store, Tool, make_executable, put},
};

const RELEASES: &str = "https://github.com/yt-dlp/yt-dlp/releases";
/// `public.key` in the repository of yt-dlp, without its armor.
pub(crate) const KEY: &[u8] = include_bytes!("../keys/yt-dlp.gpg");
const CHECKSUMS: &str = "SHA2-256SUMS";
const SIGNATURE: &str = "SHA2-256SUMS.sig";
/// Each of the two takes around 1 KB.
const CHECKSUMS_BYTES: usize = 64 * 1024;
/// The checksums say nothing about sizes; the program is around 40 MB.
const PROGRAM_BYTES: u64 = 256 * 1024 * 1024;

/// Runs a program and answers the version it says it is.
pub type TryOut<'a> = &'a dyn Fn(&Path) -> Result<String, PortError>;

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

/// The yt-dlp of the managed directory that runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YtDlpInUse {
    pub version: String,
    pub program: PathBuf,
    /// What takes its place after [`Store::undo_yt_dlp_update`]. `None` if it is no update.
    pub before: Option<Before>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Before {
    Version(String),
    /// A copy of the user, on the PATH.
    Own,
}

/// The date of a release, `2026.12.12`, and a fourth number when a day has several.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Version(Vec<u32>);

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

/// A version with its folder.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Kept {
    version: Version,
    name: String,
    folder: PathBuf,
}

impl Kept {
    fn program(&self) -> PathBuf {
        self.folder.join(Tool::YtDlp.file_name())
    }

    /// Takes the version out of use at once, also while it runs: Windows does not delete the file
    /// of a running program, but renames it. What stays is deleted the next time.
    fn remove(&self) -> Result<(), AssetError> {
        let program = self.program();
        match fs::rename(&program, program.with_extension("removed")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                return Err(AssetError::file(&program, error));
            }
            _ => {}
        }
        if let Err(error) = fs::remove_dir_all(&self.folder) {
            tracing::debug!(%error, path = %self.folder.display(), "an old version stays");
        }
        Ok(())
    }
}

/// The version of the catalog.
fn pinned() -> Option<Version> {
    Version::parse(catalog::find(catalog::YT_DLP)?.version)
}

impl Store {
    /// The newest version in the managed directory.
    pub fn yt_dlp(&self) -> Option<YtDlpInUse> {
        let mut complete = self.yt_dlp_versions();
        complete.retain(|kept| kept.program().is_file());
        let in_use = complete.pop()?;
        let before = if Some(&in_use.version) == pinned().as_ref() {
            None
        } else if let Some(before) = complete.pop() {
            Some(Before::Version(before.name))
        } else {
            Self::own_tool(Tool::YtDlp).map(|_| Before::Own)
        };
        Some(YtDlpInUse {
            program: in_use.program(),
            version: in_use.name,
            before,
        })
    }

    /// The oldest first, also those that lost their program.
    fn yt_dlp_versions(&self) -> Vec<Kept> {
        let Ok(folders) = fs::read_dir(self.folder(YT_DLP_FOLDER)) else {
            return Vec::new();
        };
        let mut versions: Vec<_> = folders
            .flatten()
            .filter_map(|folder| {
                let name = folder.file_name().into_string().ok()?;
                Some(Kept {
                    version: Version::parse(&name)?,
                    name,
                    folder: folder.path(),
                })
            })
            .collect();
        versions.sort();
        versions
    }

    /// Installs the current release of yt-dlp if it is newer than the one in use, and if it passes
    /// `try_out`. Until then, and when anything fails, the one in use stays.
    ///
    /// From then on [`Store::tool`] finds it, while [`Store::installed`] only knows the version of
    /// the catalog.
    pub fn update_yt_dlp(
        &self,
        try_out: TryOut<'_>,
        monitor: &dyn Monitor,
    ) -> Result<Update, AssetError> {
        self.update_yt_dlp_from(RELEASES, KEY, try_out, monitor)
    }

    fn update_yt_dlp_from(
        &self,
        releases: &str,
        key: &[u8],
        try_out: TryOut<'_>,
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
        let in_use = self
            .yt_dlp()
            .and_then(|in_use| Version::parse(&in_use.version));
        if in_use.as_ref().is_some_and(|in_use| *in_use >= version) {
            return Ok(Update::AlreadyCurrent {
                version: tag.to_owned(),
            });
        }

        let release = format!("{releases}/download/{tag}");
        let small = |file| {
            self.fetcher
                .small(&format!("{release}/{file}"), CHECKSUMS_BYTES, monitor)
        };
        let checksums = small(CHECKSUMS)?;
        if !openpgp::is_signed(&checksums, &small(SIGNATURE)?, key) {
            return Err(AssetError::NotSigned(tag.to_owned()));
        }
        let sha256 =
            checksum_of(published_as, &String::from_utf8_lossy(&checksums)).ok_or_else(|| {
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
                // Away from the versions that count, but with the name it will have.
                let downloads = self.root.join(DOWNLOADS);
                let folder = tempfile::tempdir_in(&downloads)
                    .map_err(|error| AssetError::file(&downloads, error))?;
                let program = folder.path().join(Tool::YtDlp.file_name());
                make_executable(download)?;
                put(download, &program)?;
                let said = try_out(&program).map_err(|error| match error {
                    PortError::Cancelled => AssetError::Cancelled,
                    source => AssetError::DoesNotRun {
                        version: tag.to_owned(),
                        source,
                    },
                })?;
                if Version::parse(said.trim()).as_ref() != Some(&version) {
                    return Err(AssetError::BadRelease(format!("{tag} says it is {said}")));
                }
                put(&program, &path)
            },
        )?;
        let stays = [Some(version), in_use, pinned()];
        for old in self.yt_dlp_versions() {
            if !stays.contains(&Some(old.version.clone()))
                && let Err(error) = old.remove()
            {
                tracing::warn!(%error, "an old version stays");
            }
        }
        Ok(Update::Installed {
            version: tag.to_owned(),
            path,
        })
    }

    /// Goes back to what [`YtDlpInUse::before`] says. Without it, nothing happens.
    pub fn undo_yt_dlp_update(&self) -> Result<(), AssetError> {
        let Some(YtDlpInUse {
            version,
            before: Some(_),
            ..
        }) = self.yt_dlp()
        else {
            return Ok(());
        };
        let mut versions = self.yt_dlp_versions().into_iter();
        versions
            .find(|kept| kept.name == version)
            .map_or(Ok(()), |kept| kept.remove())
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
        fetch::Fetcher,
        openpgp::signer::Signer,
        test_server::{Reply, Server, sha256},
    };

    /// What a program of the tests holds, and what it says when it is tried: its version.
    const PROGRAM: &str = "2099.01.05";

    /// A project with one release, and its key.
    struct Project {
        server: Server,
        signer: Signer,
    }

    impl Project {
        /// The release `tag` has a program with this checksum.
        fn new(tag: &'static str, hash: String) -> Self {
            Self::signed_by(Signer::new(), tag, hash)
        }

        fn signed_by(signer: Signer, tag: &'static str, hash: String) -> Self {
            let checksums = format!("{hash}  yt-dlp.exe\n{hash}  yt-dlp_linux\n{hash}  other\n");
            let signature = signer.sign(checksums.as_bytes());
            let server = Server::start(move |request, _| {
                let file = |name: &str| format!("/releases/download/{tag}/{name}");
                match request.path.as_str() {
                    "/releases/latest" => {
                        let mut reply = Reply::status(302);
                        reply
                            .headers
                            .push(format!("Location: https://example.org/releases/tag/{tag}"));
                        reply
                    }
                    path if path == file(CHECKSUMS) => Reply::whole(checksums.as_bytes()),
                    path if path == file(SIGNATURE) => Reply::whole(&signature),
                    path if path.starts_with(&file("yt-dlp")) => {
                        Reply::file(PROGRAM.as_bytes(), request)
                    }
                    _ => Reply::status(404),
                }
            });
            Self { server, signer }
        }

        fn update(&self, store: &Store) -> Result<Update, AssetError> {
            self.update_trying(store, &|program| Ok(fs::read_to_string(program).unwrap()))
        }

        fn update_trying(&self, store: &Store, try_out: TryOut<'_>) -> Result<Update, AssetError> {
            store.update_yt_dlp_from(
                &self.server.url("releases"),
                &self.signer.public_key(),
                try_out,
                &Unmonitored,
            )
        }
    }

    fn good_release() -> Project {
        Project::new(PROGRAM, sha256(PROGRAM.as_bytes()))
    }

    fn pinned_version() -> &'static str {
        catalog::find(catalog::YT_DLP).unwrap().version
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

    fn versions(store: &Store) -> Vec<String> {
        let versions = store.yt_dlp_versions().into_iter();
        versions.map(|kept| kept.name).collect()
    }

    fn before(version: &str) -> Option<Before> {
        Some(Before::Version(version.to_owned()))
    }

    #[test]
    fn an_update_keeps_the_version_it_replaces_and_the_one_of_the_catalog() {
        let (_folder, store) = store_with(&["2020.01.01", pinned_version(), "2098.12.31"]);
        let project = good_release();
        let Update::Installed { version, path } = project.update(&store).unwrap() else {
            panic!("nothing was installed");
        };
        assert_eq!(version, PROGRAM);
        assert_eq!(fs::read_to_string(&path).unwrap(), PROGRAM);
        assert_eq!(store.tool(Tool::YtDlp), Some(path));
        assert_eq!(versions(&store), [pinned_version(), "2098.12.31", PROGRAM]);
        assert_eq!(store.yt_dlp().unwrap().before, before("2098.12.31"));

        let again = project.update(&store).unwrap();
        assert_eq!(
            again,
            Update::AlreadyCurrent {
                version: PROGRAM.into()
            }
        );
        // The redirection, the checksums, their signature, the program and the second redirection.
        assert_eq!(project.server.requests().len(), 5);
        // Only the lock stays of the download.
        assert_eq!(fs::read_dir(store.root.join(DOWNLOADS)).unwrap().count(), 1);
    }

    #[test]
    fn going_back_ends_in_the_version_of_the_catalog() {
        let (_folder, store) = store_with(&[pinned_version(), "2098.12.31", PROGRAM]);
        for (in_use, back_to) in [
            (PROGRAM, before("2098.12.31")),
            ("2098.12.31", before(pinned_version())),
            (pinned_version(), None),
            (pinned_version(), None),
        ] {
            let now = store.yt_dlp().unwrap();
            assert_eq!((now.version.as_str(), now.before), (in_use, back_to));
            store.undo_yt_dlp_update().unwrap();
        }
        assert_eq!(versions(&store), [pinned_version()]);
        // The one that was undone can be installed again.
        assert!(matches!(
            good_release().update(&store).unwrap(),
            Update::Installed { .. }
        ));
    }

    /// Windows does not delete what is in use. It is renamed, as the update of yt-dlp itself does.
    #[cfg(windows)]
    #[test]
    fn a_version_that_runs_can_be_undone() {
        let (_folder, store) = store_with(&[pinned_version(), PROGRAM]);
        let program = store.yt_dlp().unwrap().program;
        fs::copy("C:/Windows/System32/PING.EXE", &program).unwrap();
        let mut running = std::process::Command::new(&program)
            .args(["-n", "60", "127.0.0.1"])
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        store.undo_yt_dlp_update().unwrap();
        assert_eq!(store.yt_dlp().unwrap().version, pinned_version());
        assert!(running.try_wait().unwrap().is_none(), "it goes on");
        running.kill().unwrap();
        running.wait().unwrap();
    }

    #[test]
    fn a_program_that_is_not_the_published_one_is_refused() {
        let (_folder, store) = store_with(&[pinned_version()]);
        let project = Project::new(PROGRAM, sha256(b"something else"));
        assert!(matches!(
            project.update(&store),
            Err(AssetError::WrongHash { .. })
        ));
        assert_eq!(versions(&store), [pinned_version()]);
    }

    #[test]
    fn a_release_without_the_signature_of_yt_dlp_is_not_even_downloaded() {
        let (_folder, store) = store_with(&[pinned_version()]);
        let mut project = good_release();
        project.signer = Signer::new();
        assert!(matches!(
            project.update(&store),
            Err(AssetError::NotSigned(version)) if version == PROGRAM
        ));
        assert_eq!(versions(&store), [pinned_version()]);
        let requests = project.server.requests();
        assert!(requests.last().unwrap().path.ends_with(SIGNATURE));
    }

    #[test]
    fn what_does_not_run_here_never_takes_the_place_of_what_does() {
        let (_folder, store) = store_with(&[pinned_version()]);
        let project = good_release();
        let blocked = |_: &Path| {
            Err(PortError::Blocked {
                what: "yt-dlp".into(),
            })
        };
        assert!(matches!(
            project.update_trying(&store, &blocked),
            Err(AssetError::DoesNotRun { version, .. }) if version == PROGRAM
        ));
        assert!(matches!(
            project.update_trying(&store, &|_| Err(PortError::Cancelled)),
            Err(AssetError::Cancelled)
        ));
        // Signed, but not what its release says.
        assert!(matches!(
            project.update_trying(&store, &|_| Ok("2021.01.01".into())),
            Err(AssetError::BadRelease(_))
        ));
        assert_eq!(versions(&store), [pinned_version()]);
        assert_eq!(store.yt_dlp().unwrap().before, None);
    }

    #[test]
    fn a_release_that_makes_no_sense_changes_nothing() {
        let (_folder, store) = store_with(&[]);
        for (tag, hash) in [
            ("..", sha256(PROGRAM.as_bytes())),
            ("nightly", sha256(PROGRAM.as_bytes())),
            (PROGRAM, "not a hash".to_owned()),
        ] {
            assert!(matches!(
                Project::new(tag, hash).update(&store),
                Err(AssetError::BadRelease(_))
            ));
        }
        assert!(store.yt_dlp().is_none());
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
