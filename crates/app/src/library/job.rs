//! A job as the outside sees it.

use std::path::PathBuf;

use pt_domain::{
    job::{AnalysisOptions, JobId, JobStatus, JobSummary, Progress, Stage},
    ports::phone_library::MediaFacts,
};
use serde::{Deserialize, Serialize};

/// One analysis of the library, or on its way there. It is a picture: the library gives a new one
/// each time it is asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Job {
    pub id: JobId,
    /// The name of the file, or the title of the video once it is downloaded.
    pub name: String,
    pub source: Source,
    pub options: AnalysisOptions,
    /// ISO 8601 in UTC, like the other two. Later jobs sort after earlier ones.
    pub created: String,
    pub started: Option<String>,
    pub finished: Option<String>,
    pub state: JobState,
    /// The phone engine and the rules of a finished analysis. No rules means the first ones.
    pub phone_engine: Option<String>,
    pub rules_version: Option<u32>,
    pub phonotrainer_version: Option<String>,
    /// The analysis listened to the dialogue apart from the rest, and keeps that track.
    pub has_dialogue: bool,
    pub summary: Option<JobSummary>,
    /// The name of its media, also when the file is no longer there.
    pub media_name: Option<String>,
    /// What [`super::Library::keep_facts`] was given.
    pub media_facts: Option<KnownMedia>,
    /// The failed or cancelled job this one took the place of.
    pub rerun_of: Option<JobId>,
    /// A phone chose what it analyzes, whoever ran it again later: its download has limits.
    pub from_phone: bool,
    pub device_id: Option<String>,
    pub client_request_id: Option<String>,
}

/// What is inside a file, for as long as it is this file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnownMedia {
    pub bytes: u64,
    #[serde(flatten)]
    pub facts: MediaFacts,
}

impl Job {
    pub const fn status(&self) -> JobStatus {
        self.state.status()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Source {
    /// A file of this computer. It stays where it is.
    File(PathBuf),
    /// A video of the web, kept with the job.
    Link { url: String, audio_only: bool },
    /// A file that a phone sent, kept with the job. What it was told to be is missing in the
    /// oldest records.
    Upload {
        bytes: Option<u64>,
        /// In hexadecimal, lower case.
        sha256: Option<String>,
    },
    /// An analysis made elsewhere, in a folder that is not the library's.
    Folder(PathBuf),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum JobState {
    /// `position` is 1 for the next to start.
    Queued {
        position: usize,
    },
    /// `cancelling` until the engine at work notices.
    Running {
        progress: Progress,
        cancelling: bool,
    },
    Done,
    /// `stage` is how far it got.
    Failed {
        code: FailureCode,
        stage: Option<Stage>,
    },
    Cancelled {
        stage: Option<Stage>,
    },
}

impl JobState {
    pub const fn status(&self) -> JobStatus {
        match self {
            Self::Queued { .. } => JobStatus::Queued,
            Self::Running { .. } => JobStatus::Running,
            Self::Done => JobStatus::Done,
            Self::Failed { .. } => JobStatus::Error,
            Self::Cancelled { .. } => JobStatus::Cancelled,
        }
    }
}

/// Why a job failed. The names are kept in the records: add, never rename.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum FailureCode {
    /// PhonoTrainer ended while it was running.
    Interrupted,
    SourceMissing,
    BadMedia,
    Unavailable,
    Blocked,
    Playlist,
    LiveStream,
    DownloadFailed,
    /// The downloader does not know the site as it is now; a later version of it may.
    SiteChanged,
    /// This and the ones up to `Network` are of the downloads that phones ask for.
    RefusedAddress,
    TooLong,
    NoSpace,
    UnsupportedSite,
    VideoUnavailable,
    Network,
    Storage,
    AnalysisFailed,
    Internal,
    /// Written by another version of PhonoTrainer.
    #[serde(other)]
    Unknown,
}

impl FailureCode {
    /// For a person, with nothing of the computer in it: the details are in the log.
    pub const fn message(self) -> &'static str {
        match self {
            Self::Interrupted => "PhonoTrainer closed before this analysis finished.",
            Self::SourceMissing => "The file is no longer where it was.",
            Self::BadMedia => "This file has no audio that can be read.",
            Self::Unavailable => "Something this analysis needs is not installed.",
            Self::Blocked => "Windows did not let one of the tools run.",
            Self::Playlist => "That link is a playlist. Use the link of a single video.",
            Self::LiveStream => "That link is a live or upcoming stream, which cannot be analyzed.",
            Self::DownloadFailed => "The video could not be downloaded.",
            Self::SiteChanged => "yt-dlp could not get the video out of this site.",
            Self::RefusedAddress => "That link leads to a private or local address.",
            Self::TooLong => "That video is longer or larger than a phone may ask for.",
            Self::NoSpace => "There is not enough free space for that video.",
            Self::UnsupportedSite => "Phones cannot ask for videos of that site.",
            Self::VideoUnavailable => "That video is private, was removed or needs an account.",
            Self::Network => "The site could not be reached.",
            Self::Storage => "The results could not be saved. Is the disk full?",
            Self::AnalysisFailed => "The analysis could not be completed.",
            Self::Internal => "Something went wrong inside PhonoTrainer.",
            Self::Unknown => "This analysis failed in another version of PhonoTrainer.",
        }
    }
}
