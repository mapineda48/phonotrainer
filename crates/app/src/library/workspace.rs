//! The folder of a library.
//!
//! ```text
//! library.json              who this library is
//! .library.lock             held by the process that has it open
//! 20261224-101500-4be1/     one job
//!     job.json              its record
//!     media/                what it downloaded, or a phone sent
//!     analysis.json, audio.wav, audio_dialogue.wav
//! .20261224-101500-4be1.deleted   a job deleted while something still used its files
//! ```
//!
//! A job was deleted if it has a tombstone and exists if it has a record. A folder with neither
//! is not the library's, and nothing here touches it.

use std::{
    fs::{self, File, TryLockError},
    io::{self, Write},
    path::{Path, PathBuf},
    thread,
    time::Duration,
};

use pt_domain::job::JobId;
use serde_json::{Value, json};
use time::OffsetDateTime;

use super::record::{MEDIA, Record};

const IDENTITY: &str = "library.json";
const LOCK: &str = ".library.lock";
const RECORD: &str = "job.json";
/// What the files of an analysis are called until they are complete.
const PARTIAL: &str = ".partial";

/// Windows does not replace a file that another program is reading, such as an antivirus. It
/// takes a moment.
const REPLACE_TRIES: u32 = 20;
const REPLACE_PAUSE: Duration = Duration::from_millis(50);

#[derive(Debug, thiserror::Error)]
pub enum OpenError {
    #[error("this library is already open in another PhonoTrainer")]
    InUse,
    #[error("the folder of the library cannot be used")]
    Folder(#[from] io::Error),
}

/// Whether a folder may be made a library: it is one already, or there is nothing in it.
pub fn accepts(folder: &Path) -> io::Result<bool> {
    let mut is_empty = true;
    for entry in fs::read_dir(folder)? {
        let name = entry?.file_name();
        let is_job = || {
            let id = name.to_str().map(str::parse::<JobId>);
            matches!(id, Some(Ok(_))) && folder.join(&name).join(RECORD).is_file()
        };
        if name == IDENTITY || name == LOCK || is_job() {
            return Ok(true);
        }
        is_empty = false;
    }
    Ok(is_empty)
}

#[derive(Debug)]
pub(super) struct Workspace {
    root: PathBuf,
    library_id: String,
    /// The system lets go of it when the process ends, however it ends.
    lock: File,
}

impl Drop for Workspace {
    /// Closing the file would do, were it not for a program started at this moment: until it
    /// runs, on Linux, it has a copy of the file that keeps the lock.
    fn drop(&mut self) {
        if let Err(error) = self.lock.unlock() {
            tracing::warn!(%error, "the library was not unlocked");
        }
    }
}

#[derive(Debug, Default)]
pub(super) struct Contents {
    pub(super) jobs: Vec<(JobId, Record)>,
    /// Those that were deleted and left something behind.
    pub(super) deleted: Vec<JobId>,
}

impl Workspace {
    /// Creates the folder when it is missing.
    pub(super) fn open(root: &Path) -> Result<Self, OpenError> {
        fs::create_dir_all(root)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join(LOCK))?;
        match lock.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => return Err(OpenError::InUse),
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        Ok(Self {
            library_id: identify(root)?,
            root: std::path::absolute(root)?,
            lock,
        })
    }

    pub(super) fn root(&self) -> &Path {
        &self.root
    }

    pub(super) fn library_id(&self) -> &str {
        &self.library_id
    }

    pub(super) fn folder(&self, id: &JobId) -> PathBuf {
        self.root.join(id.as_str())
    }

    pub(super) fn read(&self) -> io::Result<Contents> {
        let mut folders = Vec::new();
        let mut deleted = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let name = entry?.file_name();
            let Some(name) = name.to_str() else { continue };
            if let Ok(id) = name.parse::<JobId>() {
                folders.push(id);
            } else if let Some(id) = buried_in(name) {
                deleted.push(id);
            }
        }
        folders.sort();
        let jobs = folders
            .into_iter()
            .filter(|id| !deleted.contains(id))
            .filter_map(|id| {
                let json = fs::read(self.folder(&id).join(RECORD)).ok()?;
                match Record::from_json(&json) {
                    Ok(record) => Some((id, record)),
                    Err(error) => {
                        tracing::warn!(%id, %error, "a job was left out: its record is damaged");
                        None
                    }
                }
            })
            .collect();
        Ok(Contents { jobs, deleted })
    }

    /// A new folder for a job, empty and of nobody else.
    pub(super) fn create(&self, now: OffsetDateTime) -> io::Result<JobId> {
        self.create_with(now, || {
            let mut suffix = [0; 2];
            getrandom::fill(&mut suffix)?;
            Ok(u16::from_le_bytes(suffix))
        })
    }

    fn create_with(
        &self,
        now: OffsetDateTime,
        mut draw: impl FnMut() -> io::Result<u16>,
    ) -> io::Result<JobId> {
        let date = now.year().unsigned_abs() * 10_000
            + u32::from(u8::from(now.month())) * 100
            + u32::from(now.day());
        let time = u32::from(now.hour()) * 10_000
            + u32::from(now.minute()) * 100
            + u32::from(now.second());
        loop {
            let id = JobId::new(date, time, draw()?);
            if self.tombstone(&id).exists() {
                continue;
            }
            match fs::create_dir(self.folder(&id)) {
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                created => return created.map(|()| id),
            }
        }
    }

    pub(super) fn save(&self, id: &JobId, record: &Record) -> io::Result<()> {
        write(&self.folder(id).join(RECORD), &record.to_json()?)
    }

    /// Takes what one job downloaded to the folder of another. False when there is nothing.
    pub(super) fn move_media(&self, from: &JobId, to: &JobId) -> io::Result<bool> {
        match fs::rename(self.folder(from).join(MEDIA), self.folder(to).join(MEDIA)) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
            moved => moved.map(|()| true),
        }
    }

    /// Brings a file from anywhere into the folder of a job. False when it is in another disk: then
    /// it was copied, and is also where it was.
    pub(super) fn adopt(&self, file: &Path, id: &JobId, name: &str) -> io::Result<bool> {
        let folder = self.folder(id).join(MEDIA);
        fs::create_dir_all(&folder)?;
        let target = folder.join(name);
        match fs::rename(file, &target) {
            Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
                fs::copy(file, target).map(|_| false)
            }
            moved => moved.map(|()| true),
        }
    }

    /// Undoes [`Workspace::adopt`] when it moved the file.
    pub(super) fn give_back(&self, file: &Path, id: &JobId, name: &str) -> io::Result<()> {
        fs::rename(self.folder(id).join(MEDIA).join(name), file)
    }

    /// From here on the job does not exist, even if the process ends now.
    pub(super) fn mark_deleted(&self, id: &JobId) -> io::Result<()> {
        let marked = File::create(self.tombstone(id)).map(drop);
        match fs::remove_file(self.folder(id).join(RECORD)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => marked,
            _ => Ok(()),
        }
    }

    /// Removes the folder of a deleted job. False when something still uses one of its files:
    /// Windows does not remove those.
    pub(super) fn bury(&self, id: &JobId) -> bool {
        match fs::remove_dir_all(self.folder(id)) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => {
                tracing::debug!(%id, %error, "files of a deleted job are still in use");
                false
            }
            _ => {
                if let Err(error) = fs::remove_file(self.tombstone(id))
                    && error.kind() != io::ErrorKind::NotFound
                {
                    tracing::warn!(%id, %error, "the mark of a deleted job stays");
                }
                true
            }
        }
    }

    /// Removes what an analysis was writing when the process ended: it can be hundreds of MB.
    pub(super) fn remove_partial_files(&self, id: &JobId) {
        let Ok(entries) = fs::read_dir(self.folder(id)) else {
            return;
        };
        for entry in entries.flatten() {
            if entry.file_name().to_string_lossy().ends_with(PARTIAL)
                && let Err(error) = fs::remove_file(entry.path())
            {
                tracing::warn!(%id, %error, "an unfinished file stays");
            }
        }
    }

    fn tombstone(&self, id: &JobId) -> PathBuf {
        self.root.join(format!(".{id}.deleted"))
    }
}

fn buried_in(name: &str) -> Option<JobId> {
    let id = name.strip_prefix('.')?.strip_suffix(".deleted")?;
    id.parse().ok()
}

/// The id of the library, made the first time it is opened. A phone knows the library by it.
fn identify(root: &Path) -> io::Result<String> {
    let path = root.join(IDENTITY);
    match fs::read(&path) {
        Ok(json) => {
            let identity: Value = serde_json::from_slice(&json).unwrap_or_default();
            if let Some(id) = identity["library_id"].as_str()
                && is_identity(id)
            {
                return Ok(id.to_owned());
            }
            tracing::warn!("{IDENTITY} is damaged: this library gets a new identity");
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    let mut random = [0; 16];
    getrandom::fill(&mut random)?;
    let id = format!("lib_{}", base32(u128::from_be_bytes(random)));
    let identity = json!({
        "library_id": id,
        "created_at": timestamp(OffsetDateTime::now_utc()),
    });
    write(&path, &serde_json::to_vec_pretty(&identity)?)?;
    Ok(id)
}

/// It goes into the names of files, and a library may come from someone else.
fn is_identity(id: &str) -> bool {
    let is_plain = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    id.starts_with("lib_") && id.len() <= 64 && id.bytes().all(is_plain)
}

/// 26 characters: the 128 bits, five at a time.
fn base32(number: u128) -> String {
    const DIGITS: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";
    (0..26)
        .rev()
        .map(|place| char::from(DIGITS[(number >> (5 * place)) as usize % 32]))
        .collect()
}

/// ISO 8601 with milliseconds. Python wrote whole seconds, which sort before any of these.
pub(super) fn timestamp(at: OffsetDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}+00:00",
        at.year(),
        u8::from(at.month()),
        at.day(),
        at.hour(),
        at.minute(),
        at.second(),
        at.millisecond(),
    )
}

/// Writes a file whole or not at all.
pub(super) fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::Builder::new()
        .prefix(".saving-")
        .suffix(PARTIAL)
        .tempfile_in(folder)?;
    file.write_all(content)?;
    file.as_file().sync_all()?;
    let mut tries = REPLACE_TRIES;
    loop {
        tries -= 1;
        file = match file.persist(path) {
            Ok(_) => return Ok(()),
            Err(failed) if cfg!(windows) && tries > 0 && is_in_use(&failed.error) => failed.file,
            Err(failed) => return Err(failed.error),
        };
        thread::sleep(REPLACE_PAUSE);
    }
}

fn is_in_use(error: &io::Error) -> bool {
    /// `ERROR_SHARING_VIOLATION`.
    const SHARING_VIOLATION: i32 = 32;
    error.kind() == io::ErrorKind::PermissionDenied
        || error.raw_os_error() == Some(SHARING_VIOLATION)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open() -> (tempfile::TempDir, Workspace) {
        let folder = tempfile::tempdir().unwrap();
        let workspace = Workspace::open(folder.path()).unwrap();
        (folder, workspace)
    }

    #[test]
    fn two_jobs_of_the_same_second_never_share_a_folder() {
        let (_folder, workspace) = open();
        let now = OffsetDateTime::UNIX_EPOCH;
        let buried = JobId::new(19_700_101, 0, 2);
        fs::write(workspace.tombstone(&buried), "").unwrap();
        let mut draws = [1, 1, 2, 3].into_iter();
        let mut create = || workspace.create_with(now, || Ok(draws.next().unwrap()));
        assert_eq!(create().unwrap().as_str(), "19700101-000000-0001");
        assert_eq!(create().unwrap().as_str(), "19700101-000000-0003");
    }

    #[test]
    fn a_library_keeps_its_identity() {
        let (folder, workspace) = open();
        let id = workspace.library_id().to_owned();
        assert_eq!(id.len(), 30);
        assert!(
            id[4..]
                .bytes()
                .all(|b| b"abcdefghijklmnopqrstuvwxyz234567".contains(&b))
        );
        drop(workspace);
        assert_eq!(Workspace::open(folder.path()).unwrap().library_id(), id);

        let python = r#"{"library_id": "lib_of_python", "created_at": "2026-07-26T12:00:00Z"}"#;
        fs::write(folder.path().join(IDENTITY), python).unwrap();
        let workspace = Workspace::open(folder.path()).unwrap();
        assert_eq!(workspace.library_id(), "lib_of_python");
        assert_eq!(
            fs::read_to_string(folder.path().join(IDENTITY)).unwrap(),
            python
        );
    }

    #[test]
    fn a_damaged_identity_is_replaced() {
        let folder = tempfile::tempdir().unwrap();
        for damaged in ["{\"library", r#"{"library_id": "lib_/../../elsewhere"}"#] {
            fs::write(folder.path().join(IDENTITY), damaged).unwrap();
            let id = identify(folder.path()).unwrap();
            assert!(is_identity(&id), "{id}");
            assert_eq!(identify(folder.path()).unwrap(), id);
        }
    }

    #[test]
    fn python_wrote_base32_from_the_first_bits() {
        assert_eq!(base32(0), "a".repeat(26));
        assert_eq!(base32(u128::MAX), format!("h{}", "7".repeat(25)));
    }

    #[test]
    fn dates_sort_as_text() {
        let first = OffsetDateTime::UNIX_EPOCH;
        let later = first + time::Duration::milliseconds(1);
        assert_eq!(timestamp(later), "1970-01-01T00:00:00.001+00:00");
        assert!("1970-01-01T00:00:00+00:00" < timestamp(first).as_str());
        assert!(timestamp(first) < timestamp(later));
    }

    #[test]
    fn a_folder_with_other_things_does_not_become_a_library() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path();
        assert!(accepts(path).unwrap());
        fs::write(path.join("thesis.docx"), "").unwrap();
        let job = path.join("20260726-120000-ab12");
        fs::create_dir(&job).unwrap();
        assert!(!accepts(path).unwrap());
        // One of the Python application, which had no identity until a phone was paired.
        fs::write(job.join(RECORD), "{}").unwrap();
        assert!(accepts(path).unwrap());
        assert!(accepts(&path.join("missing")).is_err());
    }

    #[test]
    fn only_deleted_jobs_are_removed() {
        let (folder, workspace) = open();
        let now = OffsetDateTime::now_utc();
        let [deleted, unknown] = [(); 2].map(|()| workspace.create(now).unwrap());
        for id in [&deleted, &unknown] {
            fs::write(workspace.folder(id).join("audio.wav"), "sound").unwrap();
        }
        fs::create_dir(folder.path().join("notes")).unwrap();
        workspace.mark_deleted(&deleted).unwrap();
        let contents = workspace.read().unwrap();
        assert!(contents.jobs.is_empty());
        assert_eq!(contents.deleted, std::slice::from_ref(&deleted));

        assert!(workspace.bury(&deleted));
        assert!(!workspace.folder(&deleted).exists());
        assert!(!workspace.tombstone(&deleted).exists());
        assert!(workspace.folder(&unknown).join("audio.wav").exists());
        assert!(folder.path().join("notes").exists());
    }

    /// Not like Rust opens files, but like most programs do.
    #[cfg(windows)]
    fn open_without_sharing(path: &Path) -> File {
        use std::os::windows::fs::OpenOptionsExt;
        /// `FILE_SHARE_READ`: neither writing nor deleting.
        const SHARE_READ: u32 = 1;
        File::options()
            .read(true)
            .share_mode(SHARE_READ)
            .open(path)
            .unwrap()
    }

    #[cfg(windows)]
    #[test]
    fn a_file_in_use_is_removed_later() {
        let (_folder, workspace) = open();
        let id = workspace.create(OffsetDateTime::now_utc()).unwrap();
        let audio = workspace.folder(&id).join("audio.wav");
        fs::write(&audio, "sound").unwrap();
        workspace.mark_deleted(&id).unwrap();
        let playing = open_without_sharing(&audio);
        assert!(!workspace.bury(&id));
        assert_eq!(workspace.read().unwrap().deleted, std::slice::from_ref(&id));
        drop(playing);
        assert!(workspace.bury(&id));
        assert!(workspace.read().unwrap().deleted.is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn a_record_is_saved_even_if_something_reads_it() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join(RECORD);
        write(&path, b"old").unwrap();
        let reader = open_without_sharing(&path);
        let reading = thread::spawn(move || {
            thread::sleep(REPLACE_PAUSE * 4);
            drop(reader);
        });
        write(&path, b"new").unwrap();
        reading.join().unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"new");
    }
}
