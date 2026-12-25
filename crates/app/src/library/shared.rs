//! What the callers of the library and the thread of its queue both work on.
//!
//! Three locks, always taken in this order: `creating`, `disk`, `state`. Nothing slow happens
//! under `state`. Under `disk` a record is written from what `state` says at that moment, so the
//! last one written is the last one that was true.

use std::{
    collections::{HashMap, VecDeque},
    panic::{AssertUnwindSafe, catch_unwind},
    path::PathBuf,
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use pt_domain::{
    Analysis,
    job::{JobId, JobStatus, Progress, Stage},
};
use time::OffsetDateTime;

use super::{
    equipment::Equipment,
    job::{Job, JobState, Source},
    lock,
    record::Record,
    subscribers::Subscribers,
    workspace::Workspace,
};
use crate::{index::LibraryIndex, store::AnalysisFolder};

pub(super) struct Shared {
    pub(super) workspace: Workspace,
    pub(super) equipment: Arc<dyn Equipment>,
    pub(super) creating: Mutex<Clock>,
    disk: Mutex<()>,
    pub(super) state: Mutex<State>,
    /// Something for the thread of the queue to do.
    pub(super) work: Condvar,
    pub(super) closing: AtomicBool,
    pub(super) subscribers: Subscribers,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) jobs: HashMap<JobId, Entry>,
    pub(super) queue: VecDeque<JobId>,
    pub(super) running: Option<Running>,
    pub(super) index: Option<Arc<dyn LibraryIndex>>,
    /// Which comparison of the index with the jobs was asked for last, and which was made.
    pub(super) index_check: u64,
    pub(super) index_checked: u64,
    /// What the last comparison found missing. Each leaves once it has been indexed.
    pub(super) to_index: VecDeque<JobId>,
    pub(super) to_bury: Vec<JobId>,
    /// Grows when the engines have to be loaded again.
    pub(super) equipment_version: u64,
}

pub(super) struct Entry {
    pub(super) record: Record,
    /// Meaningful while it runs.
    pub(super) progress: Progress,
}

#[derive(Clone)]
pub(super) struct Running {
    pub(super) id: JobId,
    pub(super) stop: Arc<AtomicBool>,
}

/// Gives each job a date of its own, which is what puts them in order.
#[derive(Debug)]
pub(super) struct Clock(OffsetDateTime);

impl Clock {
    pub(super) fn new() -> Self {
        Self(OffsetDateTime::UNIX_EPOCH)
    }

    pub(super) fn tick(&mut self) -> OffsetDateTime {
        let after_the_last = self.0 + time::Duration::milliseconds(1);
        self.0 = OffsetDateTime::now_utc().max(after_the_last);
        self.0
    }
}

impl Entry {
    pub(super) fn new(record: Record) -> Self {
        Self {
            record,
            progress: Progress {
                stage: Stage::Download,
                fraction: None,
            },
        }
    }
}

impl State {
    pub(super) fn finished(&self) -> impl Iterator<Item = &JobId> {
        let done = |entry: &Entry| entry.record.status() == JobStatus::Done;
        let jobs = self.jobs.iter().filter(move |(_, entry)| done(entry));
        jobs.map(|(id, _)| id)
    }

    pub(super) fn unindexed(&self) -> usize {
        match &self.index {
            None => 0,
            // Nobody knows what it has.
            Some(_) if self.index_checked != self.index_check => self.finished().count(),
            Some(_) => self.to_index.len(),
        }
    }

    fn job(&self, id: &JobId, position: Option<usize>) -> Option<Job> {
        let Entry { record, progress } = self.jobs.get(id)?;
        let state = match record.status() {
            JobStatus::Queued => JobState::Queued {
                position: position.unwrap_or(0) + 1,
            },
            JobStatus::Running => JobState::Running {
                progress: *progress,
                cancelling: self
                    .running
                    .as_ref()
                    .is_some_and(|job| job.id == *id && job.stop.load(Ordering::Relaxed)),
            },
            JobStatus::Done => JobState::Done,
            JobStatus::Error => JobState::Failed {
                code: record.failure(),
                stage: record.stage(),
            },
            JobStatus::Cancelled => JobState::Cancelled {
                stage: record.stage(),
            },
        };
        Some(Job {
            id: id.clone(),
            name: record.name(),
            source: record.source(),
            options: record.options(),
            created: record.created(),
            started: record.started(),
            finished: record.finished(),
            state,
            phone_engine: record.phone_engine(),
            rules_version: record.rules_version(),
            phonotrainer_version: record.phonotrainer_version(),
            has_dialogue: record.has_dialogue(),
            summary: record.summary(),
            media_name: record.media_name(),
            media_facts: record.media_facts(),
            rerun_of: record.rerun_of(),
            from_phone: record.is_from_phone(),
            device_id: record.device_id(),
            client_request_id: record.client_request_id(),
        })
    }
}

impl Shared {
    pub(super) fn new(workspace: Workspace, equipment: Arc<dyn Equipment>, state: State) -> Self {
        Self {
            workspace,
            equipment,
            creating: Mutex::new(Clock::new()),
            disk: Mutex::default(),
            state: Mutex::new(state),
            work: Condvar::new(),
            closing: AtomicBool::new(false),
            subscribers: Subscribers::default(),
        }
    }

    /// The newest first.
    pub(super) fn list(&self) -> Vec<Job> {
        let state = lock(&self.state);
        let positions: HashMap<&JobId, usize> = state.queue.iter().zip(0..).collect();
        let mut jobs: Vec<Job> = state
            .jobs
            .keys()
            .filter_map(|id| state.job(id, positions.get(id).copied()))
            .collect();
        drop(state);
        jobs.sort_by(|a, b| (&b.created, &b.id).cmp(&(&a.created, &a.id)));
        jobs
    }

    pub(super) fn get(&self, id: &JobId) -> Option<Job> {
        let state = lock(&self.state);
        let position = state.queue.iter().position(|queued| queued == id);
        state.job(id, position)
    }

    pub(super) fn contains(&self, id: &JobId) -> bool {
        lock(&self.state).jobs.contains_key(id)
    }

    /// Where the finished analysis of a job is.
    pub(super) fn analysis_folder(&self, id: &JobId) -> Option<AnalysisFolder> {
        let state = lock(&self.state);
        let record = &state.jobs.get(id)?.record;
        (record.status() == JobStatus::Done)
            .then(|| AnalysisFolder::new(self.result_folder(id, record)))
    }

    fn result_folder(&self, id: &JobId, record: &Record) -> PathBuf {
        match record.source() {
            Source::Folder(folder) => folder,
            _ => self.workspace.folder(id),
        }
    }

    /// Writes what `state` says of a job. A record that cannot be written costs what happened to
    /// the job since the last one if the process ends, which is no reason to stop its analysis.
    pub(super) fn save(&self, id: &JobId) {
        let _disk = lock(&self.disk);
        let record = lock(&self.state).jobs.get(id).map(|e| e.record.clone());
        // Without one, it was deleted meanwhile.
        if let Some(record) = record
            && let Err(error) = self.workspace.save(id, &record)
        {
            tracing::error!(%id, %error, "the record of a job could not be written");
        }
    }

    /// Adds a job whose record is already on disk.
    pub(super) fn add(&self, id: &JobId, record: Record) {
        let mut state = lock(&self.state);
        if record.status() == JobStatus::Queued {
            state.queue.push_back(id.clone());
        }
        state.jobs.insert(id.clone(), Entry::new(record));
        drop(state);
        self.work.notify_one();
        self.subscribers.changed(id);
    }

    /// Takes a job out of the library. False when there was none.
    pub(super) fn remove(&self, id: &JobId) -> std::io::Result<bool> {
        let disk = lock(&self.disk);
        if !self.contains(id) {
            return Ok(false);
        }
        // Before anybody is told: deleted means deleted even if the process ends now.
        self.workspace.mark_deleted(id)?;
        let (running, waiting) = {
            let mut state = lock(&self.state);
            state.jobs.remove(id);
            state.queue.retain(|queued| queued != id);
            let running = state.running.as_ref().filter(|job| job.id == *id);
            if let Some(job) = running {
                job.stop.store(true, Ordering::Relaxed);
            }
            (running.is_some(), state.queue.clone())
        };
        drop(disk);
        self.forget(id);
        self.subscribers.deleted(id);
        self.moved_up(&waiting);
        // The thread of the queue does it for a running one, once it stops.
        if !running {
            self.bury(id);
        }
        Ok(true)
    }

    pub(super) fn bury(&self, id: &JobId) {
        if !self.workspace.bury(id) {
            lock(&self.state).to_bury.push(id.clone());
            self.work.notify_one();
        }
    }

    /// The position in the queue is part of a job.
    pub(super) fn moved_up<'a>(&self, waiting: impl IntoIterator<Item = &'a JobId>) {
        for id in waiting {
            self.subscribers.changed(id);
        }
    }

    /// Has the thread of the queue compare the index with the jobs.
    pub(super) fn check_index(&self) {
        lock(&self.state).index_check += 1;
        self.work.notify_one();
    }

    pub(super) fn index(&self) -> Option<Arc<dyn LibraryIndex>> {
        lock(&self.state).index.clone()
    }

    pub(super) fn index_analysis(&self, id: &JobId, folder: &AnalysisFolder, analysis: &Analysis) {
        let Some(index) = self.index() else { return };
        match guarded(|| index.index(id, folder, analysis)) {
            Some(Ok(())) => {}
            Some(Err(error)) => tracing::warn!(%id, error = chain(&error), "not indexed"),
            None => tracing::error!(%id, "the index panicked"),
        }
        // Deleted while it was being indexed: that deletion found nothing to forget.
        if !self.contains(id) {
            self.forget(id);
        }
    }

    pub(super) fn forget(&self, id: &JobId) {
        if let Some(index) = self.index()
            && let Some(Err(error)) = guarded(|| index.forget(id))
        {
            tracing::warn!(%id, error = chain(&error), "still in the index");
        }
    }
}

/// `None` when it panics. The index is not worth losing an analysis, nor the queue.
pub(super) fn guarded<T>(call: impl FnOnce() -> T) -> Option<T> {
    catch_unwind(AssertUnwindSafe(call)).ok()
}

/// An error and what caused it, in one line, for the log.
pub(super) fn chain(error: &(dyn std::error::Error + 'static)) -> String {
    let causes: Vec<String> = std::iter::successors(Some(error), |error| error.source())
        .map(ToString::to_string)
        .collect();
    causes.join(": ")
}
