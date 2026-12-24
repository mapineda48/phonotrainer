//! The managed directory: what is installed in it, and installing more.

use std::{
    env, fs,
    fs::{File, TryLockError},
    io,
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use pt_domain::ports::Monitor;

use crate::{
    catalog::{self, Asset, Content, Platform},
    error::{AssetError, checkpoint},
    fetch::{Fetcher, Remote, Size},
    unpack, yt_dlp,
};

/// Downloads in progress and their locks. On the same disk as everything else, so that the final
/// step is a rename.
const DOWNLOADS: &str = "downloads";
const LOCK_POLL: Duration = Duration::from_millis(100);

/// A program the application runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Ffmpeg,
    Ffprobe,
    YtDlp,
    Deno,
    /// Never downloaded: used in place of Deno when the user already has it.
    Node,
}

impl Tool {
    const fn name(self) -> &'static str {
        match self {
            Self::Ffmpeg => "ffmpeg",
            Self::Ffprobe => "ffprobe",
            Self::YtDlp => "yt-dlp",
            Self::Deno => "deno",
            Self::Node => "node",
        }
    }

    pub(crate) fn file_name(self) -> String {
        format!("{}{}", self.name(), env::consts::EXE_SUFFIX)
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    pub(crate) root: PathBuf,
    pub(crate) fetcher: Fetcher,
}

impl Store {
    /// `root` is created with the first download.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self {
            root: root.into(),
            fetcher: Fetcher::new(),
        }
    }

    /// Where the asset is once installed: its file, or the folder of an archive.
    pub fn path(&self, asset: &Asset) -> PathBuf {
        let folder = self.folder(asset.folder);
        match asset.content {
            Content::File { name } => folder.join(name),
            Content::Archive { .. } => folder,
        }
    }

    /// A folder of the catalog, with the separators of this system.
    pub(crate) fn folder(&self, relative: &str) -> PathBuf {
        let mut path = self.root.clone();
        path.extend(relative.split('/'));
        path
    }

    pub fn installed(&self, asset: &Asset) -> Option<PathBuf> {
        let path = self.path(asset);
        let complete = match asset.content {
            Content::File { .. } => fs::metadata(&path)
                .is_ok_and(|metadata| metadata.is_file() && metadata.len() == asset.size),
            // An antivirus may have taken one away since.
            Content::Archive { members, .. } => members
                .iter()
                .all(|member| path.join(unpack::base_name(member)).is_file()),
        };
        complete.then_some(path)
    }

    /// A program to run: the managed one, or else the user's own from PATH.
    pub fn tool(&self, tool: Tool) -> Option<PathBuf> {
        let managed = match tool {
            Tool::Ffmpeg | Tool::Ffprobe => self.program(catalog::FFMPEG, tool),
            Tool::Deno => self.program(catalog::DENO, tool),
            Tool::YtDlp => self.newest_yt_dlp().map(|(_, path)| path),
            Tool::Node => None,
        };
        managed.or_else(|| on_path(&tool.file_name(), &env::var_os("PATH")?))
    }

    fn program(&self, id: &str, tool: Tool) -> Option<PathBuf> {
        let folder = self.installed(catalog::find(id)?)?;
        Some(folder.join(tool.file_name()))
    }

    /// Downloads the asset unless it is there already, and returns [`Store::path`].
    ///
    /// Any number of processes may ask for the same asset at once: one downloads it and the others
    /// wait for it.
    pub fn install(&self, asset: &Asset, monitor: &dyn Monitor) -> Result<PathBuf, AssetError> {
        if asset
            .platform
            .is_some_and(|platform| Platform::current() != Some(platform))
        {
            return Err(AssetError::UnsupportedPlatform(asset.name));
        }
        if let Some(path) = self.installed(asset) {
            return Ok(path);
        }
        let remote = Remote {
            url: asset.url,
            sha256: asset.sha256,
            size: Size::Exactly(asset.size),
        };
        let path = self.path(asset);
        self.with_download(
            &remote,
            monitor,
            || self.installed(asset).is_some(),
            |download| match asset.content {
                Content::File { .. } => {
                    if asset.platform.is_some() {
                        make_executable(download)?;
                    }
                    put(download, &path)
                }
                Content::Archive {
                    format,
                    root,
                    members,
                } => {
                    let folder = tempfile::tempdir_in(self.root.join(DOWNLOADS))
                        .map_err(|error| AssetError::file(&self.root, error))?;
                    let content = folder.path().join("content");
                    fs::create_dir(&content).map_err(|error| AssetError::file(&content, error))?;
                    unpack::unpack(download, format, root, members, &content, monitor)?;
                    if asset.platform.is_some() {
                        for member in members {
                            make_executable(&content.join(unpack::base_name(member)))?;
                        }
                    }
                    if path.exists() {
                        // Something is missing in it, or it would count as installed.
                        fs::remove_dir_all(&path)
                            .map_err(|error| AssetError::file(&path, error))?;
                    }
                    put(&content, &path)?;
                    discard(download);
                    Ok(())
                }
            },
        )?;
        Ok(path)
    }

    /// Runs `install` with the verified download, unless `is_installed` once this process is the
    /// only one working on that download.
    pub(crate) fn with_download(
        &self,
        remote: &Remote<'_>,
        monitor: &dyn Monitor,
        is_installed: impl FnOnce() -> bool,
        install: impl FnOnce(&Path) -> Result<(), AssetError>,
    ) -> Result<(), AssetError> {
        let downloads = self.root.join(DOWNLOADS);
        fs::create_dir_all(&downloads).map_err(|error| AssetError::file(&downloads, error))?;
        // Named after the content, so that a partial file is never continued with another one.
        // The lock file stays: deleting it would let two processes lock two different files.
        let _lock = lock(&downloads.join(format!("{}.lock", remote.sha256)), monitor)?;
        if is_installed() {
            return Ok(());
        }
        let download = downloads.join(format!("{}.part", remote.sha256));
        self.fetcher.fetch(remote, &download, monitor)?;
        install(&download)
    }

    /// Installs the current release of yt-dlp if it is newer than the installed one.
    ///
    /// Sites change and old versions stop working, so this cannot wait for a release of this
    /// application. The new version is checked against the checksums its project publishes, and it
    /// takes the place of the one in the catalog: [`Store::tool`] finds it, while
    /// [`Store::installed`] only knows the version of the catalog.
    pub fn update_yt_dlp(&self, monitor: &dyn Monitor) -> Result<yt_dlp::Update, AssetError> {
        self.update_yt_dlp_from(yt_dlp::RELEASES, monitor)
    }
}

/// The lock ends with the returned file, or with the process.
fn lock(path: &Path, monitor: &dyn Monitor) -> Result<File, AssetError> {
    let failed = |error| AssetError::file(path, error);
    let file = File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)
        .map_err(failed)?;
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) => {
                checkpoint(monitor)?;
                thread::sleep(LOCK_POLL);
            }
            Err(TryLockError::Error(error)) => return Err(failed(error)),
        }
    }
}

/// Gives a complete file or folder its final name.
pub(crate) fn put(from: &Path, to: &Path) -> Result<(), AssetError> {
    /// An antivirus holds new programs open for a moment, and Windows then refuses the rename.
    const TRIES: u32 = 20;
    const PAUSE: Duration = Duration::from_millis(150);

    let failed = |error| AssetError::file(to, error);
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder).map_err(failed)?;
    }
    let mut tries = 1;
    loop {
        match fs::rename(from, to) {
            Err(error)
                if cfg!(windows)
                    && error.kind() == io::ErrorKind::PermissionDenied
                    && tries < TRIES =>
            {
                tries += 1;
                thread::sleep(PAUSE);
            }
            result => return result.map_err(failed),
        }
    }
}

pub(crate) fn make_executable(path: &Path) -> Result<(), AssetError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        fs::set_permissions(path, fs::Permissions::from_mode(0o755))
            .map_err(|error| AssetError::file(path, error))?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn discard(path: &Path) {
    if let Err(error) = fs::remove_file(path) {
        tracing::warn!(%error, path = %path.display(), "cannot delete a finished download");
    }
}

/// Relative entries of PATH are skipped: they depend on the current folder.
fn on_path(file_name: &str, path: &std::ffi::OsStr) -> Option<PathBuf> {
    env::split_paths(path)
        .filter(|folder| folder.is_absolute())
        .map(|folder| folder.join(file_name))
        .find(|file| is_program(file))
}

fn is_program(file: &Path) -> bool {
    let Ok(metadata) = fs::metadata(file) else {
        return false;
    };
    #[cfg(unix)]
    let executable = {
        use std::os::unix::fs::PermissionsExt;

        metadata.permissions().mode() & 0o111 != 0
    };
    #[cfg(not(unix))]
    let executable = true;
    metadata.is_file() && executable
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Write};

    use lzma_rust2::{XzOptions, XzWriter};
    use pt_domain::ports::Unmonitored;
    use tempfile::TempDir;
    use zip::{ZipWriter, write::SimpleFileOptions};

    use super::*;
    use crate::{
        catalog::ArchiveFormat,
        test_server::{Reply, Server, content, sha256},
    };

    const MEMBERS: &[&str] = &["bin/program", "LICENSE.txt"];

    struct Case {
        store: Store,
        server: Server,
        asset: Asset,
        _folder: TempDir,
    }

    impl Case {
        fn new(served: Vec<u8>, content: Content) -> Self {
            let folder = tempfile::tempdir().unwrap();
            let store = Store {
                root: folder.path().join("carpeta ñ"),
                fetcher: Fetcher::for_tests(),
            };
            let (size, hash) = (served.len() as u64, sha256(&served));
            let server = Server::start(move |request, _| Reply::file(&served, request));
            let asset = Asset {
                id: "test",
                name: "Test",
                purpose: "",
                version: "1",
                license: "",
                source: "",
                platform: Platform::current(),
                url: String::leak(server.url("asset")),
                size,
                sha256: String::leak(hash),
                folder: "tools/test/1",
                content,
            };
            Self {
                store,
                server,
                asset,
                _folder: folder,
            }
        }

        fn install(&self) -> Result<PathBuf, AssetError> {
            self.store.install(&self.asset, &Unmonitored)
        }

        /// What the downloads folder keeps, locks aside.
        fn leftovers(&self) -> Vec<String> {
            fs::read_dir(self.store.root.join(DOWNLOADS))
                .unwrap()
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .filter(|name| !name.ends_with(".lock"))
                .collect()
        }
    }

    fn files() -> [(&'static str, &'static [u8]); 4] {
        [
            ("root-1/bin/other", b"not wanted"),
            ("root-1/bin/program", b"the program"),
            ("root-1/../../escape", b"not wanted either"),
            ("root-1/LICENSE.txt", b"the license"),
        ]
    }

    fn zip_archive() -> Vec<u8> {
        let mut archive = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, bytes) in files() {
            archive
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            archive.write_all(bytes).unwrap();
        }
        archive.finish().unwrap().into_inner()
    }

    fn tar_xz_archive() -> Vec<u8> {
        let xz = XzWriter::new(Vec::new(), XzOptions::with_preset(1)).unwrap();
        let mut archive = tar::Builder::new(xz);
        for (name, bytes) in files() {
            let mut header = tar::Header::new_gnu();
            header.as_gnu_mut().unwrap().name[..name.len()].copy_from_slice(name.as_bytes());
            header.set_size(bytes.len() as u64);
            header.set_mode(0o644);
            header.set_cksum();
            archive.append(&header, bytes).unwrap();
        }
        archive.into_inner().unwrap().finish().unwrap()
    }

    fn archive(format: ArchiveFormat, members: &'static [&'static str]) -> Content {
        Content::Archive {
            format,
            root: "root-1/",
            members,
        }
    }

    #[test]
    fn a_file_is_installed_once() {
        let case = Case::new(content(), Content::File { name: "model.bin" });
        assert_eq!(case.store.installed(&case.asset), None);
        let path = case.install().unwrap();
        let expected: PathBuf = ["carpeta ñ", "tools", "test", "1", "model.bin"]
            .iter()
            .collect();
        assert!(path.ends_with(&expected));
        assert!(path.to_str().unwrap().ends_with(expected.to_str().unwrap()));
        assert!(fs::read(&path).unwrap() == content());
        assert_eq!(case.store.installed(&case.asset), Some(path.clone()));
        assert_eq!(case.install().unwrap(), path);
        assert_eq!(case.server.requests().len(), 1);
        assert!(case.leftovers().is_empty());
    }

    #[test]
    fn only_the_wanted_members_of_an_archive_are_kept() {
        for (format, bytes) in [
            (ArchiveFormat::Zip, zip_archive()),
            (ArchiveFormat::TarXz, tar_xz_archive()),
        ] {
            let case = Case::new(bytes, archive(format, MEMBERS));
            let folder = case.install().unwrap();
            assert_eq!(fs::read(folder.join("program")).unwrap(), b"the program");
            assert_eq!(
                fs::read(folder.join("LICENSE.txt")).unwrap(),
                b"the license"
            );
            assert_eq!(fs::read_dir(&folder).unwrap().count(), 2);
            assert!(is_program(&folder.join("program")));
            assert!(case.leftovers().is_empty());
        }
    }

    #[test]
    fn an_archive_without_a_member_installs_nothing() {
        for (format, bytes) in [
            (ArchiveFormat::Zip, zip_archive()),
            (ArchiveFormat::TarXz, tar_xz_archive()),
        ] {
            let case = Case::new(bytes, archive(format, &["bin/program", "bin/missing"]));
            assert!(matches!(
                case.install(),
                Err(AssetError::MissingMember { member }) if member == "bin/missing"
            ));
            assert!(!case.store.path(&case.asset).exists());
            assert_eq!(case.store.installed(&case.asset), None);
        }
    }

    #[test]
    fn a_folder_that_lost_a_file_is_installed_again() {
        let case = Case::new(zip_archive(), archive(ArchiveFormat::Zip, MEMBERS));
        let folder = case.install().unwrap();
        fs::remove_file(folder.join("program")).unwrap();
        assert_eq!(case.store.installed(&case.asset), None);
        assert_eq!(case.install().unwrap(), folder);
        assert!(folder.join("program").is_file());
    }

    #[test]
    fn a_failed_download_never_takes_the_place_of_a_good_file() {
        let mut case = Case::new(content(), Content::File { name: "model.bin" });
        case.asset.sha256 = String::leak("0".repeat(64));
        assert!(matches!(case.install(), Err(AssetError::WrongHash { .. })));
        assert!(!case.store.path(&case.asset).exists());
        assert!(case.leftovers().is_empty());
    }

    #[test]
    fn the_same_asset_asked_for_twice_at_once_is_downloaded_once() {
        let case = Case::new(content(), Content::File { name: "model.bin" });
        thread::scope(|scope| {
            // Each store opens its own lock, as another process would.
            for store in [case.store.clone(), case.store.clone(), case.store.clone()] {
                let asset = &case.asset;
                scope.spawn(move || store.install(asset, &Unmonitored).unwrap());
            }
        });
        assert!(fs::read(case.store.path(&case.asset)).unwrap() == content());
        assert_eq!(case.server.requests().len(), 1);
    }

    #[test]
    fn a_program_for_another_platform_is_refused() {
        let mut case = Case::new(content(), Content::File { name: "program" });
        case.asset.platform = match Platform::current() {
            Some(Platform::WindowsX64) => Some(Platform::LinuxX64),
            _ => Some(Platform::WindowsX64),
        };
        assert!(matches!(
            case.install(),
            Err(AssetError::UnsupportedPlatform(_))
        ));
        assert!(case.server.requests().is_empty());
    }

    #[test]
    fn a_program_is_looked_for_in_the_folders_of_path() {
        let folder = tempfile::tempdir().unwrap();
        let (empty, full) = (folder.path().join("empty"), folder.path().join("con ñ"));
        for folder in [&empty, &full] {
            fs::create_dir(folder).unwrap();
        }
        let program = full.join("tool.exe");
        fs::write(&program, "").unwrap();
        make_executable(&program).unwrap();
        // A folder with the name of the program is not the program.
        fs::create_dir(empty.join("tool.exe")).unwrap();
        let path = env::join_paths([&empty, &full]).unwrap();
        assert_eq!(on_path("tool.exe", &path), Some(program));
        assert_eq!(on_path("other.exe", &path), None);
        let relative = env::join_paths([".", ""]).unwrap();
        assert_eq!(on_path("Cargo.toml", &relative), None);
    }

    #[test]
    fn the_managed_program_comes_before_the_one_on_path() {
        let folder = tempfile::tempdir().unwrap();
        let store = Store::new(folder.path());
        let ffmpeg = catalog::find(catalog::FFMPEG).unwrap();
        let Content::Archive { members, .. } = ffmpeg.content else {
            panic!("{ffmpeg:?}");
        };
        let managed = store.path(ffmpeg);
        assert_ne!(
            store.tool(Tool::Ffmpeg),
            Some(managed.join(Tool::Ffmpeg.file_name()))
        );
        fs::create_dir_all(&managed).unwrap();
        for member in members {
            fs::write(managed.join(unpack::base_name(member)), "").unwrap();
        }
        for tool in [Tool::Ffmpeg, Tool::Ffprobe] {
            assert_eq!(store.tool(tool), Some(managed.join(tool.file_name())));
        }
    }

    #[test]
    fn whoever_waits_for_the_lock_can_cancel() {
        struct Cancelled;
        impl Monitor for Cancelled {
            fn progress(&self, _fraction: f32) {}
            fn is_cancelled(&self) -> bool {
                true
            }
        }
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.lock");
        let held = lock(&path, &Unmonitored).unwrap();
        assert!(matches!(
            lock(&path, &Cancelled),
            Err(AssetError::Cancelled)
        ));
        drop(held);
        assert!(lock(&path, &Cancelled).is_ok());
    }
}
