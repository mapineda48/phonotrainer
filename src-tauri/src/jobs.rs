//! A job as the interface receives it.

use pt_app::{
    library::{FailureCode, Job, JobState, JobSummary, Library, Source},
    store::Track,
};
use pt_domain::job::{AnalysisOptions, JobId, JobStatus, Progress};
use serde::Serialize;

/// An analysis of the library, or on its way there. Always complete.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "Job"))]
pub(crate) struct JobView {
    id: JobId,
    /// The name of the file, or the title of the video.
    source: String,
    /// The link it was downloaded from.
    source_url: Option<String>,
    status: JobStatus,
    /// 1 for the next to start.
    queue_position: Option<usize>,
    /// It was told to stop and has not noticed yet.
    cancelling: bool,
    /// Where it is, or where it was when it stopped.
    progress: Option<Progress>,
    /// Of the whole job, 0 to 100.
    percent: u8,
    options: AnalysisOptions,
    created: String,
    started: Option<String>,
    finished: Option<String>,
    error: Option<JobFailure>,
    /// An analysis made elsewhere, in its own folder.
    imported: bool,
    can_rerun: bool,
    has_audio: bool,
    /// The dialogue track the analysis listened to.
    has_dialogue_audio: bool,
    /// The original has a picture to show.
    has_video: bool,
    /// Someone has said how good the analysis is.
    has_review: bool,
    phone_engine: Option<String>,
    /// Generation of the labeling rules. None is the first one.
    rules_version: Option<u32>,
    summary: Option<JobSummary>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct JobFailure {
    code: FailureCode,
    message: &'static str,
}

impl JobView {
    pub(crate) fn new(library: &Library, job: Job) -> Self {
        let media = library.media(&job.id);
        let tracks = library.analysis(&job.id);
        let has = |track| {
            tracks
                .as_ref()
                .is_some_and(|folder| folder.track(track).is_file())
        };
        let at = |stage| Progress {
            stage,
            fraction: None,
        };
        let progress = match job.state {
            JobState::Running { progress, .. } => Some(progress),
            JobState::Failed { stage, .. } | JobState::Cancelled { stage } => stage.map(at),
            JobState::Queued { .. } | JobState::Done => None,
        };
        let status = job.status();
        let stopped = matches!(status, JobStatus::Error | JobStatus::Cancelled);
        Self {
            status,
            queue_position: match job.state {
                JobState::Queued { position } => Some(position),
                _ => None,
            },
            cancelling: matches!(
                job.state,
                JobState::Running {
                    cancelling: true,
                    ..
                }
            ),
            progress,
            percent: match status {
                JobStatus::Done => 100,
                _ => progress.map_or(0, Progress::percent),
            },
            error: match job.state {
                JobState::Failed { code, .. } => Some(JobFailure {
                    code,
                    message: code.message(),
                }),
                _ => None,
            },
            imported: matches!(job.source, Source::Folder(_)),
            can_rerun: stopped
                && match job.source {
                    Source::File(_) | Source::Upload { .. } => media.is_some(),
                    Source::Link { .. } => true,
                    Source::Folder(_) => false,
                },
            has_audio: has(Track::Mix),
            has_dialogue_audio: job.has_dialogue && has(Track::Dialogue),
            has_review: tracks
                .as_ref()
                .is_some_and(|folder| folder.review().is_file()),
            has_video: media.is_some_and(|media| media.is_video),
            source_url: match job.source {
                Source::Link { url, .. } => Some(url),
                _ => None,
            },
            id: job.id,
            source: job.name,
            options: job.options,
            created: job.created,
            started: job.started,
            finished: job.finished,
            phone_engine: job.phone_engine,
            rules_version: job.rules_version,
            summary: job.summary,
        }
    }
}
