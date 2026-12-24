//! What the application tells the interface without being asked.

use pt_domain::job::JobId;
use serde::Serialize;
use tauri::{Emitter, Runtime};

/// The event that carries [`JobsMessage`].
pub(crate) const JOBS: &str = "jobs";

/// The job list, kept up to date. A job is always sent complete, so applying a message twice
/// changes nothing and a lost one is made good by the next.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "type", rename_all = "snake_case")]
#[allow(dead_code, reason = "pt-app will send the changes once it queues jobs")]
pub(crate) enum JobsMessage<J> {
    /// Every job there is.
    Snapshot {
        jobs: Vec<J>,
    },
    /// One job is new or changed.
    Job {
        job: J,
    },
    Deleted {
        id: JobId,
    },
}

pub(crate) fn send_jobs<R: Runtime, J: Serialize + Clone>(
    target: &impl Emitter<R>,
    message: &JobsMessage<J>,
) -> tauri::Result<()> {
    target.emit(JOBS, message)
}
