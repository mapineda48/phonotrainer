//! The library: every analysis of a workspace, finished or on its way, and the queue that makes
//! them one at a time.
//!
//! ```text
//! callers ──► Library ──► Shared ◄── thread of the queue ──► Equipment (engines, downloader)
//!                           │                            └─► LibraryIndex, if it is given one
//!                           └──► Subscription, one per listener
//! ```
//!
//! It knows nothing of windows or networks, and any thread may call it.

mod equipment;
mod job;
mod queue;
mod record;
mod shared;
mod subscribers;
mod workspace;

use std::{
    fmt, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError, atomic::Ordering},
    thread::{self, JoinHandle},
};

use pt_domain::job::{AnalysisOptions, JobId, JobStatus};
use serde_json::json;
use time::OffsetDateTime;

use crate::{index::LibraryIndex, store::AnalysisFolder};
pub use equipment::{Analyze, Component, Equipment, Needs, NotReady};
pub use job::{FailureCode, Job, JobState, KnownMedia, Source};
pub use pt_domain::job::{JobEvent, JobSummary};
use record::Record;
use shared::{Entry, Shared, State};
pub use subscribers::Subscription;
pub use workspace::{OpenError, accepts};
use workspace::{Workspace, timestamp};

const VIDEO: [&str; 6] = ["webm", "mp4", "mkv", "mov", "avi", "m4v"];
const AUDIO: [&str; 7] = ["mp3", "wav", "m4a", "flac", "ogg", "opus", "aac"];

/// The extensions of the files that can be analyzed.
pub fn media_extensions() -> impl Iterator<Item = &'static str> {
    VIDEO.into_iter().chain(AUDIO)
}

/// What is asked for.
#[derive(Clone, Debug)]
pub struct NewJob {
    pub media: NewMedia,
    pub options: AnalysisOptions,
    pub request: Request,
}

#[derive(Clone, Debug)]
pub enum NewMedia {
    File(PathBuf),
    Link {
        url: String,
        audio_only: bool,
    },
    /// A file that a phone sent. The job keeps it, and it is no longer where it was.
    Received {
        path: PathBuf,
        /// What it is called in the library.
        name: String,
        bytes: u64,
        sha256: String,
    },
}

/// Who asks, when it is a phone. Asking again with the same `client_request_id` gives the job
/// that the first time made: a phone that lost the answer can repeat the question.
#[derive(Clone, Debug, Default)]
pub struct Request {
    pub device_id: Option<String>,
    pub client_request_id: Option<String>,
}

/// Where a new job gets media that is already here.
enum Bring<'a> {
    Nothing,
    /// What another job had downloaded or received.
    Of(&'a JobId),
    File {
        path: &'a Path,
        name: &'a str,
    },
}

/// The media a job analyzed or will analyze.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Media {
    pub path: PathBuf,
    /// There is a picture to show.
    pub is_video: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum LibraryError {
    #[error("that analysis is not in the library")]
    NotFound,
    #[error("there is no file there")]
    SourceMissing,
    #[error("that is not an audio or video file PhonoTrainer reads")]
    NotMedia,
    #[error("that is not the link of a web page")]
    NotALink,
    #[error("there is no analysis in that folder")]
    NotAnAnalysis,
    #[error(transparent)]
    NotReady(#[from] NotReady),
    #[error("only analyses that failed or were cancelled can run again")]
    NotRerunnable,
    #[error("the file of that analysis is no longer there")]
    SourceGone,
    #[error("the library could not be written to disk")]
    Storage(#[from] io::Error),
}

/// An open workspace. Dropping it closes it.
pub struct Library {
    shared: Arc<Shared>,
    /// Until it closes.
    queue: Mutex<Option<JoinHandle<()>>>,
}

impl fmt::Debug for Library {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Library")
            .field("id", &self.id())
            .finish_non_exhaustive()
    }
}

impl Library {
    /// Opens the library of a folder, which is created if needed, or refuses if another process
    /// has it open. What was waiting still waits. What was running failed, and can run again.
    pub fn open(root: &Path, equipment: Arc<dyn Equipment>) -> Result<Self, OpenError> {
        let workspace = Workspace::open(root)?;
        let contents = workspace.read()?;
        let mut state = State {
            to_bury: contents.deleted,
            ..State::default()
        };
        let mut waiting = Vec::new();
        for (id, mut record) in contents.jobs {
            match record.status() {
                JobStatus::Queued => waiting.push((record.created(), id.clone())),
                JobStatus::Running => {
                    recover(&workspace, &id, &mut record);
                    if let Err(error) = workspace.save(&id, &record) {
                        tracing::error!(%id, %error, "the record of a job could not be written");
                    }
                }
                JobStatus::Done | JobStatus::Error | JobStatus::Cancelled => {}
            }
            state.jobs.insert(id, Entry::new(record));
        }
        waiting.sort();
        state.queue = waiting.into_iter().map(|(_, id)| id).collect();
        state.to_bury.retain(|id| !workspace.bury(id));

        let shared = Arc::new(Shared::new(workspace, equipment, state));
        let queue = thread::Builder::new().name("queue".to_owned()).spawn({
            let shared = Arc::clone(&shared);
            move || queue::work(&shared)
        })?;
        Ok(Self {
            shared,
            queue: Mutex::new(Some(queue)),
        })
    }

    /// Stops what is running, which the next opening finds interrupted, waits until the engine at
    /// work notices, and lets go of the engines. Nothing runs from then on. For a process that ends
    /// without dropping its values.
    pub fn close(&self) {
        {
            // Under the lock, or the thread could miss it between looking and going to sleep.
            let _state = lock(&self.shared.state);
            self.shared.closing.store(true, Ordering::Relaxed);
        }
        self.shared.work.notify_all();
        // Whoever closes it at the same time waits too.
        let mut queue = lock(&self.queue);
        if let Some(queue) = queue.take()
            && queue.join().is_err()
        {
            tracing::error!("the thread of the queue panicked");
        }
        self.shared.subscribers.close();
    }

    /// Who this library is, wherever its folder is moved.
    pub fn id(&self) -> &str {
        self.shared.workspace.library_id()
    }

    pub fn root(&self) -> &Path {
        self.shared.workspace.root()
    }

    /// Keeps `index` up to date from now on, beginning with what it lacks and what it has in
    /// excess. It comes after opening because where it is may depend on [`Library::id`], and
    /// because only who has the library open should touch it.
    pub fn set_index(&self, index: Arc<dyn LibraryIndex>) {
        lock(&self.shared.state).index = Some(index);
        self.shared.check_index();
    }

    /// For an index to call when it may have lost what it had. It holds nothing open.
    pub fn index_checker(&self) -> impl Fn() + Send + Sync + use<> {
        let shared = Arc::downgrade(&self.shared);
        move || {
            if let Some(shared) = shared.upgrade() {
                shared.check_index();
            }
        }
    }

    /// How many finished analyses the index may lack, because their turn has not come yet.
    pub fn unindexed(&self) -> usize {
        lock(&self.shared.state).unindexed()
    }

    /// Every job, the newest first.
    pub fn list(&self) -> Vec<Job> {
        self.shared.list()
    }

    pub fn get(&self, id: &JobId) -> Option<Job> {
        self.shared.get(id)
    }

    /// Hears about every job from now on.
    pub fn subscribe(&self) -> Subscription {
        self.shared.subscribers.subscribe()
    }

    /// Where the analysis of a finished job is.
    pub fn analysis(&self, id: &JobId) -> Option<AnalysisFolder> {
        self.shared.analysis_folder(id)
    }

    /// The media of a job, if it is still there.
    pub fn media(&self, id: &JobId) -> Option<Media> {
        let record = lock(&self.shared.state).jobs.get(id)?.record.clone();
        let path = record.media(&self.shared.workspace.folder(id))?;
        let audio_only = matches!(
            record.source(),
            Source::Link {
                audio_only: true,
                ..
            }
        );
        Some(Media {
            is_video: !audio_only && has_extension(&path, &VIDEO),
            path,
        })
    }

    /// Queues an analysis.
    pub fn create(&self, new: NewJob) -> Result<Job, LibraryError> {
        let mut clock = lock(&self.shared.creating);
        if let Some(job) = self.made_by(&new.request) {
            return Ok(job);
        }
        let mut received = None;
        let (name, source) = match new.media {
            NewMedia::Received {
                path,
                name,
                bytes,
                sha256,
            } => {
                if !path.is_file() {
                    return Err(LibraryError::SourceMissing);
                }
                received = Some(path);
                let sha256 = Some(sha256);
                let bytes = Some(bytes);
                (name, Source::Upload { bytes, sha256 })
            }
            NewMedia::File(path) => {
                let path = std::path::absolute(path)?;
                if !path.is_file() {
                    return Err(LibraryError::SourceMissing);
                }
                if !has_extension(&path, &VIDEO) && !has_extension(&path, &AUDIO) {
                    return Err(LibraryError::NotMedia);
                }
                (file_name(&path), Source::File(path))
            }
            NewMedia::Link { url, audio_only } => {
                let url = url.trim().to_owned();
                if !is_link(&url) {
                    return Err(LibraryError::NotALink);
                }
                (url.clone(), Source::Link { url, audio_only })
            }
        };
        let from_phone = new.request.device_id.is_some();
        // A phone cannot install what is missing. Its job waits its turn, and fails if whoever is
        // at the computer has not done it by then.
        if !from_phone {
            self.shared.equipment.check(&Needs {
                options: &new.options,
                download: matches!(source, Source::Link { .. }),
            })?;
        }
        let now = clock.tick();
        let mut record = Record::new(&name, &source, json!(new.options), &timestamp(now));
        record.set_request(&new.request);
        let bring = match &received {
            Some(path) => {
                record.set_own_media(&name);
                Bring::File { path, name: &name }
            }
            None => {
                if from_phone && matches!(source, Source::Link { .. }) {
                    record.set_from_phone();
                }
                Bring::Nothing
            }
        };
        self.add(now, record, &bring)
    }

    /// Puts a failed or cancelled job at the end of the queue, as a new job that takes its place
    /// and what it had downloaded.
    pub fn rerun(&self, id: &JobId, request: &Request) -> Result<Job, LibraryError> {
        self.rerun_with(id, request, None)
    }

    /// [`Library::rerun`], and perhaps with only the sound of the link, or with its picture again.
    pub(crate) fn rerun_with(
        &self,
        id: &JobId,
        request: &Request,
        change: Option<bool>,
    ) -> Result<Job, LibraryError> {
        let mut clock = lock(&self.shared.creating);
        if let Some(job) = self.made_by(request) {
            return Ok(job);
        }
        let mut old = self.get(id).ok_or(LibraryError::NotFound)?;
        if !matches!(old.status(), JobStatus::Error | JobStatus::Cancelled) {
            return Err(LibraryError::NotRerunnable);
        }
        let mut media = self.media(id).map(|media| media.path);
        let is_link = match &mut old.source {
            Source::Folder(_) => return Err(LibraryError::NotRerunnable),
            Source::File(_) | Source::Upload { .. } if media.is_none() => {
                return Err(LibraryError::SourceGone);
            }
            Source::File(_) | Source::Upload { .. } => false,
            Source::Link { audio_only, .. } => {
                let had_only_audio = *audio_only;
                *audio_only = change.unwrap_or(had_only_audio);
                // The picture is not in what was downloaded.
                if had_only_audio && !*audio_only {
                    media = None;
                }
                true
            }
        };
        if request.device_id.is_none() {
            self.shared.equipment.check(&Needs {
                options: &old.options,
                download: is_link && media.is_none(),
            })?;
        }
        let now = clock.tick();
        let mut record = Record::new(&old.name, &old.source, json!(old.options), &timestamp(now));
        record.set_request(request);
        record.set_rerun_of(id);
        if old.from_phone && is_link {
            record.set_from_phone();
        }
        let own_media = media.filter(|path| path.starts_with(self.shared.workspace.folder(id)));
        if let Some(path) = own_media {
            record.set_own_media(&file_name(&path));
        }
        let job = self.add(now, record, &Bring::Of(id))?;
        // Its place is taken. If it cannot be removed, there are two, which harms nobody.
        if let Err(error) = self.shared.remove(id) {
            tracing::warn!(%id, %error, "the job that ran again is still there");
        }
        Ok(job)
    }

    /// Adds an analysis made elsewhere, which stays in its folder. One that is already here is
    /// indexed again, in case it changed.
    pub fn import(&self, folder: &Path) -> Result<Job, LibraryError> {
        let mut clock = lock(&self.shared.creating);
        let folder = std::path::absolute(folder)?;
        let analysis_folder = AnalysisFolder::new(&folder);
        let analysis = analysis_folder.read().map_err(|error| {
            tracing::warn!(error = shared::chain(&error), "not imported");
            LibraryError::NotAnAnalysis
        })?;
        if let Some(id) = self.holder_of(&folder)? {
            self.shared.index_analysis(&id, &analysis_folder, &analysis);
            self.shared.subscribers.changed(&id);
            return self.get(&id).ok_or(LibraryError::NotFound);
        }
        let now = clock.tick();
        let date = timestamp(now);
        let name = match analysis.meta.source.as_str() {
            "" => file_name(&folder),
            name => name.to_owned(),
        };
        let separated = analysis.meta.dialogue_separation.as_ref();
        let options = json!({
            "language": analysis.meta.language,
            "separate_dialogue": separated.is_some_and(|separation| separation.applied),
        });
        let mut record = Record::new(&name, &Source::Folder(folder), options, &date);
        record.finish(&analysis, &date);
        let job = self.add(now, record, &Bring::Nothing)?;
        self.shared
            .index_analysis(&job.id, &analysis_folder, &analysis);
        Ok(job)
    }

    /// Stops a job. One that waits is cancelled at once, one that runs as soon as its engine
    /// notices, and one that ended stays as it is.
    pub fn cancel(&self, id: &JobId) -> Result<Job, LibraryError> {
        let mut moved_up = Vec::new();
        {
            let mut state = lock(&self.shared.state);
            let State {
                jobs,
                queue,
                running,
                ..
            } = &mut *state;
            let entry = jobs.get_mut(id).ok_or(LibraryError::NotFound)?;
            match running {
                Some(job) if job.id == *id => job.stop.store(true, Ordering::Relaxed),
                _ if entry.record.status() == JobStatus::Queued => {
                    let position = queue.iter().position(|queued| queued == id);
                    if let Some(position) = position {
                        queue.remove(position);
                        moved_up.extend(queue.range(position..).cloned());
                    }
                    entry.record.cancel(&timestamp(OffsetDateTime::now_utc()));
                }
                _ => {}
            }
        }
        self.shared.save(id);
        self.shared.subscribers.changed(id);
        self.shared.moved_up(&moved_up);
        self.get(id).ok_or(LibraryError::NotFound)
    }

    /// Removes a job and its files, also while it runs. The file it analyzed stays, and so does
    /// the folder of an imported analysis.
    pub fn delete(&self, id: &JobId) -> Result<(), LibraryError> {
        match self.shared.remove(id)? {
            true => Ok(()),
            false => Err(LibraryError::NotFound),
        }
    }

    /// Something next to the analysis of a job changed, such as its review.
    pub fn touch(&self, id: &JobId) {
        if self.shared.contains(id) {
            self.shared.subscribers.changed(id);
        }
    }

    /// Tools or models were installed or removed: the engines are loaded again for the next job.
    pub fn equipment_changed(&self) {
        lock(&self.shared.state).equipment_version += 1;
        self.shared.work.notify_one();
    }

    /// Keeps what is inside the media of a job with its record.
    pub(crate) fn keep_facts(&self, id: &JobId, known: &KnownMedia) {
        if let Some(entry) = lock(&self.shared.state).jobs.get_mut(id) {
            entry.record.set_media_facts(known);
        }
        self.shared.save(id);
        self.touch(id);
    }

    /// The job that a request made.
    pub(crate) fn made_by(&self, request: &Request) -> Option<Job> {
        let key = request.client_request_id.as_deref()?;
        let state = lock(&self.shared.state);
        let id = state.jobs.iter().find_map(|(id, entry)| {
            let same = entry.record.device_id() == request.device_id
                && entry
                    .record
                    .client_request_id()
                    .is_some_and(|used| used.eq_ignore_ascii_case(key));
            same.then(|| id.clone())
        });
        drop(state);
        self.get(&id?)
    }

    /// The finished job whose analysis is in a folder.
    fn holder_of(&self, folder: &Path) -> io::Result<Option<JobId>> {
        let folder = folder.canonicalize()?;
        let holds = |job: &Job| {
            let its = match &job.source {
                Source::Folder(folder) => folder.canonicalize(),
                _ => self.shared.workspace.folder(&job.id).canonicalize(),
            };
            job.state == JobState::Done && its.is_ok_and(|its| its == folder)
        };
        Ok(self.list().into_iter().find(holds).map(|job| job.id))
    }

    /// Writes the record of a new job, with its media, and then shows the job. If it fails, the
    /// media is where it was.
    fn add(
        &self,
        now: OffsetDateTime,
        mut record: Record,
        bring: &Bring<'_>,
    ) -> Result<Job, LibraryError> {
        let workspace = &self.shared.workspace;
        let id = workspace.create(now)?;
        record.set_id(&id);
        let moved = match bring {
            Bring::Nothing => Ok(false),
            Bring::Of(old) => workspace.move_media(old, &id),
            Bring::File { path, name } => workspace.adopt(path, &id, name),
        };
        let was_moved = matches!(moved, Ok(true));
        if let Err(error) = moved.and_then(|_| workspace.save(&id, &record)) {
            let returned = match bring {
                _ if !was_moved => Ok(()),
                Bring::Nothing => Ok(()),
                Bring::Of(old) => workspace.move_media(&id, old).map(drop),
                Bring::File { path, name } => workspace.give_back(path, &id, name),
            };
            if let Err(error) = returned {
                tracing::error!(%id, %error, "the media of a job stays in another");
                return Err(error.into());
            }
            workspace.bury(&id);
            return Err(error.into());
        }
        if let Bring::File { path, .. } = bring
            && !was_moved
            && let Err(error) = std::fs::remove_file(path)
        {
            tracing::warn!(%id, %error, "a file that was copied is also where it was");
        }
        self.shared.add(&id, record);
        self.get(&id).ok_or(LibraryError::NotFound)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        self.close();
    }
}

/// A job that was running when the process ended.
fn recover(workspace: &Workspace, id: &JobId, record: &mut Record) {
    let now = timestamp(OffsetDateTime::now_utc());
    // The document is the last thing an analysis writes: with it, only the record was missing.
    match AnalysisFolder::new(workspace.folder(id)).read() {
        Ok(analysis) => record.finish(&analysis, &now),
        Err(_) => {
            record.fail(FailureCode::Interrupted, &now);
            workspace.remove_partial_files(id);
        }
    }
}

fn is_link(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    let host = ["https://", "http://"]
        .iter()
        .find_map(|scheme| lower.strip_prefix(scheme));
    host.is_some_and(|host| host.starts_with(|c: char| c.is_alphanumeric() || c == '['))
        && !text.contains(|c: char| c.is_whitespace() || c.is_control())
}

fn has_extension(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .is_some_and(|its| extensions.iter().any(|e| its.eq_ignore_ascii_case(e)))
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// What the locks protect is never left half changed, so a panic elsewhere does not spoil it.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
