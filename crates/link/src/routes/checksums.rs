//! The checksums of what phones download, which are also what a file is called in the contract
//! (`ETag`, `revision`).
//!
//! Reading a large original takes a while, so no request waits for it: until it is known, the
//! contract has `preparing` for a file, and the phones hear of the job again when it is. What was
//! computed is kept for the next start, and it is good while the file has the same size and date.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, SystemTime},
};

use aws_lc_rs::digest::{self, SHA256};
use data_encoding::HEXLOWER;
use pt_domain::{
    job::{JobId, JobStatus},
    ports::phone_library::{
        ArtifactFile, ArtifactName, FileStamp, MediaFacts, PhoneError, PhoneJob, PhoneLibrary,
    },
};
use serde::{Deserialize, Serialize};
use tokio::{runtime::Handle, time::Instant};

use super::events::Hub;
use crate::devices::write;

const FORMAT: u32 = 1;
/// Between writing what is known and writing it again, while there is more to compute.
const SAVE_EVERY: Duration = Duration::from_secs(5);
/// A file that could not be read is not read again before this.
const TRY_AGAIN: Duration = Duration::from_secs(60);
const PIECE: usize = 1 << 20;

/// `artifacts[].status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Checksum {
    Known([u8; 32]),
    Preparing,
    Unavailable,
}

impl Checksum {
    pub(super) const fn status(self) -> &'static str {
        match self {
            Self::Known(_) => "ready",
            Self::Preparing => "preparing",
            Self::Unavailable => "unavailable",
        }
    }
}

/// [`FileStamp`] as it can be written.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    bytes: u64,
    /// Nanoseconds since 1970.
    modified: u64,
}

impl From<FileStamp> for Stamp {
    fn from(file: FileStamp) -> Self {
        let modified = file.modified.duration_since(SystemTime::UNIX_EPOCH);
        let modified = modified.map_or(0, |since| since.as_nanos());
        Self {
            bytes: file.bytes,
            modified: u64::try_from(modified).unwrap_or(u64::MAX),
        }
    }
}

#[derive(Clone, Copy)]
enum Found {
    Hash(Stamp, [u8; 32]),
    Nothing { at: Instant },
}

/// In the order in which they are done: first what lets a phone study, newest job first, and in
/// each job what the revision does not tell before what it tells. The originals go last.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Task {
    is_long: bool,
    job: Reverse<JobId>,
    what: What,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    Examine,
    Hash(ArtifactName),
}

#[derive(Default)]
struct State {
    files: HashMap<(JobId, ArtifactName), Found>,
    /// Those that the library does not keep, because nobody could look into the file.
    facts: HashMap<JobId, MediaFacts>,
    tasks: BTreeSet<Task>,
    /// It is asked for again while it is being done.
    doing: Option<Task>,
    is_working: bool,
}

pub(super) struct Checksums {
    library: Arc<dyn PhoneLibrary>,
    hub: Arc<Hub>,
    path: PathBuf,
    runtime: Handle,
    state: Mutex<State>,
    is_closed: AtomicBool,
}

#[derive(Serialize, Deserialize)]
struct Contents {
    version: u32,
    files: Vec<Line>,
}

#[derive(Serialize, Deserialize)]
struct Line {
    job: JobId,
    name: String,
    #[serde(flatten)]
    stamp: Stamp,
    sha256: String,
}

impl Checksums {
    /// With what was known when the application closed, of the jobs that are still there.
    pub(super) fn open(
        path: PathBuf,
        jobs: &HashSet<JobId>,
        library: Arc<dyn PhoneLibrary>,
        hub: Arc<Hub>,
        runtime: Handle,
    ) -> Self {
        let files = read(&path).unwrap_or_else(|error| {
            if error.kind() != io::ErrorKind::NotFound {
                tracing::warn!(%error, "the checksums have to be computed again");
            }
            HashMap::new()
        });
        let files = files.into_iter().filter(|((job, _), _)| jobs.contains(job));
        Self {
            library,
            hub,
            path,
            runtime,
            state: Mutex::new(State {
                files: files.collect(),
                ..State::default()
            }),
            is_closed: AtomicBool::new(false),
        }
    }

    pub(super) fn close(&self) {
        self.is_closed.store(true, Ordering::Relaxed);
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The checksums of the files of a job, in their order. What is not known is computed from
    /// now on, and what was found out about the original is added.
    pub(super) fn describe(self: &Arc<Self>, job: &mut PhoneJob) -> Vec<Checksum> {
        if job.status != JobStatus::Done {
            return vec![Checksum::Preparing; job.artifacts.len()];
        }
        let mut state = self.state();
        if job.media.is_none() {
            job.media = state.facts.get(&job.id).cloned();
        }
        if job.media.is_none() {
            state.want(&job.id, What::Examine);
        }
        let files = job.artifacts.iter();
        let checksums = files
            .map(|artifact| match artifact.file {
                Some(file) => state.checksum(&job.id, artifact.name, file),
                None => Checksum::Unavailable,
            })
            .collect();
        self.work_on(&mut state);
        checksums
    }

    /// Of a file that is already open.
    pub(super) fn of(
        self: &Arc<Self>,
        id: &JobId,
        name: ArtifactName,
        file: &ArtifactFile,
    ) -> Checksum {
        let mut state = self.state();
        let checksum = state.checksum(id, name, file.stamp);
        self.work_on(&mut state);
        checksum
    }

    pub(super) fn forget(&self, id: &JobId) {
        let mut state = self.state();
        state.facts.remove(id);
        state.files.retain(|(job, _), _| job != id);
        state.tasks.retain(|task| task.job.0 != *id);
    }

    fn work_on(self: &Arc<Self>, state: &mut State) {
        if !state.is_working && !state.tasks.is_empty() {
            state.is_working = true;
            let this = Arc::clone(self);
            self.runtime.spawn_blocking(move || this.work());
        }
    }

    /// One thing at a time, until there is nothing left.
    fn work(&self) {
        let mut saved = Instant::now();
        let mut has_news = false;
        loop {
            let task = {
                let mut state = self.state();
                let task = state.tasks.pop_first();
                state.doing.clone_from(&task);
                if self.is_closed.load(Ordering::Relaxed) || (task.is_none() && !has_news) {
                    state.is_working = false;
                    return;
                }
                task
            };
            let has_more = task.is_some();
            if let Some(task) = task {
                let id = task.job.0;
                let is_told = match task.what {
                    What::Examine => self.examine(&id),
                    What::Hash(name) => self.hash(&id, name),
                };
                if is_told {
                    has_news = true;
                    self.hub.changed(&id);
                }
            }
            if has_news && (!has_more || saved.elapsed() >= SAVE_EVERY) {
                has_news = false;
                self.save();
                saved = Instant::now();
            }
        }
    }

    fn examine(&self, id: &JobId) -> bool {
        // Of a job that has gone.
        let Ok(facts) = self.library.examine(id) else {
            return false;
        };
        self.state().facts.insert(id.clone(), facts);
        true
    }

    /// Whether anything is different now.
    fn hash(&self, id: &JobId, name: ArtifactName) -> bool {
        let key = (id.clone(), name);
        let found = match self.library.open(id, name) {
            Err(PhoneError::UnknownJob | PhoneError::UnknownArtifact) => return false,
            Err(_) => None,
            Ok(mut file) => {
                let stamp = file.stamp.into();
                match self.read(&mut file) {
                    Ok(None) => return false,
                    Ok(Some(hash)) => Some(Found::Hash(stamp, hash)),
                    Err(error) => {
                        let (job, reason) = (id.as_str(), error.kind());
                        tracing::warn!(job, ?name, ?reason, "the checksum of a file is not known");
                        None
                    }
                }
            }
        };
        let found = found.unwrap_or_else(|| Found::Nothing { at: Instant::now() });
        let before = self.state().files.insert(key, found);
        // Nobody has to hear a second time that it cannot be read.
        !matches!(
            (before, found),
            (Some(Found::Nothing { .. }), Found::Nothing { .. })
        )
    }

    /// Nothing when the application closes.
    fn read(&self, file: &mut ArtifactFile) -> io::Result<Option<[u8; 32]>> {
        let mut context = digest::Context::new(&SHA256);
        let mut piece = vec![0; PIECE];
        let mut left = file.stamp.bytes;
        while left > 0 {
            if self.is_closed.load(Ordering::Relaxed) {
                return Ok(None);
            }
            let length = usize::try_from(left).unwrap_or(PIECE).min(PIECE);
            match file.content.read(&mut piece[..length]) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(read) => {
                    context.update(&piece[..read]);
                    left -= read as u64;
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        let mut hash = [0; 32];
        hash.copy_from_slice(context.finish().as_ref());
        Ok(Some(hash))
    }

    fn save(&self) {
        let mut files: Vec<_> = self
            .state()
            .files
            .iter()
            .filter_map(|((job, name), found)| match found {
                Found::Hash(stamp, hash) => Some(Line {
                    job: job.clone(),
                    name: name.as_str().into(),
                    stamp: *stamp,
                    sha256: HEXLOWER.encode(hash),
                }),
                Found::Nothing { .. } => None,
            })
            .collect();
        files.sort_by(|a, b| (&a.job, &a.name).cmp(&(&b.job, &b.name)));
        let contents = Contents {
            version: FORMAT,
            files,
        };
        let written = serde_json::to_vec(&contents)
            .map_err(io::Error::from)
            .and_then(|text| write(&self.path, &text));
        if let Err(error) = written {
            let reason = error.kind();
            tracing::warn!(?reason, "the checksums could not be kept");
        }
    }
}

impl State {
    fn want(&mut self, id: &JobId, what: What) {
        let task = Task {
            is_long: what == What::Hash(ArtifactName::Original),
            job: Reverse(id.clone()),
            what,
        };
        if self.doing.as_ref() != Some(&task) {
            self.tasks.insert(task);
        }
    }

    fn checksum(&mut self, id: &JobId, name: ArtifactName, file: FileStamp) -> Checksum {
        let meanwhile = match self.files.get(&(id.clone(), name)) {
            Some(Found::Hash(stamp, hash)) if *stamp == file.into() => {
                return Checksum::Known(*hash);
            }
            Some(Found::Nothing { at }) if at.elapsed() < TRY_AGAIN => {
                return Checksum::Unavailable;
            }
            Some(Found::Nothing { .. }) => Checksum::Unavailable,
            _ => Checksum::Preparing,
        };
        self.want(id, What::Hash(name));
        meanwhile
    }
}

fn read(path: &Path) -> io::Result<HashMap<(JobId, ArtifactName), Found>> {
    let contents: Contents = serde_json::from_slice(&fs::read(path)?)?;
    if contents.version != FORMAT {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let files = contents.files.into_iter().filter_map(|line| {
        let name = line.name.parse().ok()?;
        let hash = HEXLOWER.decode(line.sha256.as_bytes()).ok()?;
        let found = Found::Hash(line.stamp, hash.try_into().ok()?);
        Some(((line.job, name), found))
    });
    Ok(files.collect())
}
