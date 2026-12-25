//! A job of the library as a phone sees it.

use std::{
    fs::{self, Metadata},
    path::PathBuf,
    time::UNIX_EPOCH,
};

use pt_domain::{
    job::{JobStatus, Progress},
    ports::phone_library::{
        Allowed, AnalysisFacts, Artifact, ArtifactName, DeviceId, FileStamp, MediaFacts, MediaKind,
        PhoneJob, PhoneSource, Problem, ProblemCode,
    },
    web,
};

use super::names;
use crate::{
    library::{FailureCode, Job, JobState, Library, Source},
    store::Track,
};

pub(super) fn seen_by(device: &DeviceId, library: &Library, job: Job) -> PhoneJob {
    let status = job.status();
    let own = is_own(device, &job);
    let progress = progress(&job.state);
    let is_done = status == JobStatus::Done;
    PhoneJob {
        status,
        queue_position: match job.state {
            JobState::Queued { position } => Some(position),
            _ => None,
        },
        progress,
        percent: match status {
            JobStatus::Done => 100,
            _ => progress.map_or(0, Progress::percent),
        },
        title: title(&job),
        separate_dialogue: job.options.separate_dialogue,
        own,
        client_request_id: job
            .client_request_id
            .as_deref()
            .filter(|_| own)
            .and_then(|id| id.parse().ok()),
        created: to_the_second(&job.created),
        started: job.started.as_deref().map(to_the_second),
        finished: job.finished.as_deref().map(to_the_second),
        problem: problem(&job.state),
        analysis: is_done.then(|| AnalysisFacts {
            rules_version: job.rules_version,
            phone_engine: job.phone_engine.clone(),
            dialogue_separation: job.has_dialogue,
            phonotrainer_version: job.phonotrainer_version.clone(),
        }),
        media: is_done.then(|| known_facts(library, &job)).flatten(),
        artifacts: artifacts(library, &job)
            .into_iter()
            .map(|(name, path)| Artifact {
                name,
                media_type: media_type(name, &job),
                file: path
                    .and_then(|path| fs::metadata(path).ok())
                    .and_then(|file| stamp(&file)),
            })
            .collect(),
        allowed: Allowed {
            cancel: own
                && matches!(
                    job.state,
                    JobState::Queued { .. }
                        | JobState::Running {
                            cancelling: false,
                            ..
                        }
                ),
            delete: own && is_stopped(status),
            delete_finished: is_done,
            rerun: own && is_stopped(status) && !matches!(job.source, Source::Folder(_)),
        },
        source: source(&job),
        summary: job.summary.filter(|_| is_done),
        rerun_of: job.rerun_of,
        id: job.id,
    }
}

pub(super) fn is_own(device: &DeviceId, job: &Job) -> bool {
    job.device_id.as_deref() == Some(device.as_str())
}

/// It ended without an analysis.
pub(super) const fn is_stopped(status: JobStatus) -> bool {
    matches!(status, JobStatus::Error | JobStatus::Cancelled)
}

/// The files that a phone may have of a finished job, and where the ones that should be there are.
pub(super) fn artifacts(library: &Library, job: &Job) -> Vec<(ArtifactName, Option<PathBuf>)> {
    let Some(folder) = library.analysis(&job.id) else {
        return Vec::new();
    };
    let mut files = vec![
        (ArtifactName::Analysis, Some(folder.document())),
        (ArtifactName::AudioMix, Some(folder.track(Track::Mix))),
    ];
    if job.has_dialogue {
        let track = folder.track(Track::Dialogue);
        files.push((ArtifactName::AudioDialogue, Some(track)));
    }
    if kind_by_name(job) == MediaKind::Video {
        let path = library.media(&job.id).map(|media| media.path);
        files.push((ArtifactName::Original, path));
    }
    files
}

pub(super) fn media_type(name: ArtifactName, job: &Job) -> &'static str {
    match name {
        ArtifactName::Analysis => "application/json",
        ArtifactName::AudioMix | ArtifactName::AudioDialogue => "audio/wav",
        ArtifactName::Original => match extension(job).as_str() {
            "mp4" => "video/mp4",
            "m4v" => "video/x-m4v",
            "mov" => "video/quicktime",
            "webm" => "video/webm",
            "mkv" => "video/x-matroska",
            "avi" => "video/x-msvideo",
            _ => "application/octet-stream",
        },
    }
}

/// `None` for what is not a file.
pub(super) fn stamp(file: &Metadata) -> Option<FileStamp> {
    file.is_file().then(|| FileStamp {
        bytes: file.len(),
        // Every system this runs on knows it. Without it, the size is what there is.
        modified: file.modified().unwrap_or(UNIX_EPOCH),
    })
}

/// What the media should be, for its name: nobody has looked, or it could not be read.
pub(super) fn kind_by_name(job: &Job) -> MediaKind {
    let only_audio = matches!(
        job.source,
        Source::Link {
            audio_only: true,
            ..
        }
    );
    match extension(job).as_str() {
        _ if matches!(job.source, Source::Folder(_)) => MediaKind::None,
        "" => MediaKind::None,
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "avi" if !only_audio => MediaKind::Video,
        _ => MediaKind::Audio,
    }
}

/// `None` as well when the file is another one since it was examined.
pub(super) fn known_facts(library: &Library, job: &Job) -> Option<MediaFacts> {
    if matches!(job.source, Source::Folder(_)) {
        return Some(MediaFacts::unknown(MediaKind::None));
    }
    let known = job.media_facts.as_ref()?;
    let is_other = library
        .media(&job.id)
        .and_then(|media| fs::metadata(media.path).ok())
        .is_some_and(|file| file.len() != known.bytes);
    (!is_other).then(|| known.facts.clone())
}

fn extension(job: &Job) -> String {
    let name = job.media_name.as_deref().unwrap_or_default();
    let extension = name.rsplit_once('.').map(|(_, extension)| extension);
    extension.unwrap_or_default().to_ascii_lowercase()
}

fn progress(state: &JobState) -> Option<Progress> {
    let reached = |stage| Progress {
        stage,
        fraction: None,
    };
    match *state {
        JobState::Running { progress, .. } => Some(progress),
        JobState::Failed { stage, .. } | JobState::Cancelled { stage } => stage.map(reached),
        JobState::Queued { .. } | JobState::Done => None,
    }
}

fn title(job: &Job) -> Option<String> {
    let title = match &job.source {
        // The name of its job is the link until there is a better one.
        Source::Link { url, .. } if *url == job.name => return None,
        Source::Link { .. } | Source::Folder(_) => names::title_of_download(&job.name),
        Source::File(_) | Source::Upload { .. } => names::title(&job.name),
    };
    Some(title.to_owned())
}

fn source(job: &Job) -> PhoneSource {
    let file_name = || names::base(&job.name).to_owned();
    match &job.source {
        Source::Link { url, audio_only } => PhoneSource::Link {
            url: web::without_user(url),
            site: web::site(url),
            audio_only: *audio_only,
        },
        Source::Upload { .. } => PhoneSource::Upload {
            file_name: file_name(),
        },
        Source::File(_) => PhoneSource::Path {
            file_name: file_name(),
        },
        Source::Folder(_) => PhoneSource::Import,
    }
}

fn problem(state: &JobState) -> Option<Problem> {
    match state {
        JobState::Failed { code, .. } => Some(Problem {
            code: problem_code(*code),
            message: code.message(),
        }),
        JobState::Cancelled { .. } => Some(Problem {
            code: ProblemCode::Cancelled,
            message: "This analysis was cancelled.",
        }),
        JobState::Queued { .. } | JobState::Running { .. } | JobState::Done => None,
    }
}

const fn problem_code(code: FailureCode) -> ProblemCode {
    match code {
        FailureCode::Interrupted => ProblemCode::Interrupted,
        FailureCode::SourceMissing => ProblemCode::ExtractFailed,
        FailureCode::BadMedia => ProblemCode::NotMedia,
        FailureCode::Unavailable | FailureCode::Blocked => ProblemCode::ToolMissing,
        FailureCode::Playlist => ProblemCode::Playlist,
        FailureCode::LiveStream => ProblemCode::LiveStream,
        FailureCode::DownloadFailed | FailureCode::SiteChanged => ProblemCode::DownloadForbidden,
        FailureCode::RefusedAddress => ProblemCode::RefusedAddress,
        FailureCode::TooLong => ProblemCode::TooLong,
        FailureCode::NoSpace | FailureCode::Storage => ProblemCode::NoSpace,
        FailureCode::UnsupportedSite => ProblemCode::UnsupportedSite,
        FailureCode::VideoUnavailable => ProblemCode::DownloadUnavailable,
        FailureCode::Network => ProblemCode::Network,
        FailureCode::AnalysisFailed | FailureCode::Internal | FailureCode::Unknown => {
            ProblemCode::ProcessingFailed
        }
    }
}

/// The records have milliseconds, which put the jobs in order here. The contract has none.
fn to_the_second(date: &str) -> String {
    let is_fraction = |c: char| c == '.' || c.is_ascii_digit();
    match date.split_once('.') {
        Some((seconds, rest)) => format!("{seconds}{}", rest.trim_start_matches(is_fraction)),
        None => date.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_lose_only_their_milliseconds() {
        for (date, expected) in [
            ("2026-10-10T09:15:03.120+00:00", "2026-10-10T09:15:03+00:00"),
            ("2026-10-10T09:15:03+00:00", "2026-10-10T09:15:03+00:00"),
            ("2026-10-10T09:15:03.120Z", "2026-10-10T09:15:03Z"),
            ("", ""),
        ] {
            assert_eq!(to_the_second(date), expected);
        }
    }
}
