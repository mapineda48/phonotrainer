//! A job as the contract writes it: `android/docs/server-contract.md`, 6.3 and 6.4.

use aws_lc_rs::digest::{SHA256, digest};
use data_encoding::HEXLOWER;
use indexmap::IndexMap;
use pt_domain::{
    job::{JobId, JobStatus, Stage},
    ports::phone_library::{
        Artifact, MediaFacts, PhoneJob, PhoneSource, Problem, ProblemCode, RequestId, Site,
    },
};
use serde::Serialize;
use time::OffsetDateTime;

use super::checksums::Checksum;

/// Of a SHA-256, in the revisions.
const REVISION: usize = 16;

#[derive(Serialize)]
pub(super) struct Job<'a> {
    pub(super) id: &'a JobId,
    revision: String,
    status: JobStatus,
    stage: Option<&'static str>,
    progress: Progress,
    separation: Option<&'static str>,
    queue_position: Option<usize>,
    title: Option<&'a str>,
    source: Source<'a>,
    options: Options,
    device_id: Option<&'a str>,
    own: bool,
    client_request_id: Option<&'a str>,
    rerun_of: Option<&'a JobId>,
    created: &'a str,
    started: Option<&'a str>,
    finished: Option<&'a str>,
    error: Option<JobError<'a>>,
    summary: Option<Summary<'a>>,
    analysis: Option<Analysis<'a>>,
    media: Option<&'a MediaFacts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    artifacts: Option<Vec<Entry>>,
}

#[derive(Serialize)]
struct Progress {
    percent: u8,
    /// Of what is said in the recording. This computer does not count them.
    segment: Option<u32>,
    segments: Option<u32>,
    download_percent: Option<u8>,
}

#[derive(Serialize)]
struct Source<'a> {
    kind: &'static str,
    url: Option<&'a str>,
    site: Option<Site>,
    file_name: Option<&'a str>,
}

#[derive(Serialize)]
struct Options {
    audio_only: bool,
    separate_dialogue: bool,
}

#[derive(Serialize)]
struct JobError<'a> {
    code: ProblemCode,
    message: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    downloader_version: Option<&'a str>,
}

#[derive(Serialize)]
struct Summary<'a> {
    duration_s: Option<f64>,
    segments: u32,
    words: u32,
    phenomena_counts: &'a IndexMap<String, u32>,
}

#[derive(Serialize)]
struct Analysis<'a> {
    rules_version: Option<u32>,
    phone_engine: Option<&'a str>,
    dialogue_separation: bool,
    phonotrainer_version: Option<&'a str>,
}

/// A file of a job. All that lets a phone download it is there once its checksum is.
#[derive(Serialize)]
struct Entry {
    name: &'static str,
    role: &'static str,
    status: &'static str,
    bytes: Option<u64>,
    sha256: Option<String>,
    revision: Option<String>,
    content_type: &'static str,
    url: Option<String>,
    error: Option<String>,
}

impl Entry {
    fn new(job: &JobId, artifact: &Artifact, checksum: Checksum) -> Self {
        let name = artifact.name.as_str();
        let ready = match (checksum, artifact.file) {
            (Checksum::Known(hash), Some(file)) => Some((HEXLOWER.encode(&hash), file.bytes)),
            _ => None,
        };
        Self {
            name,
            role: artifact.name.role(),
            status: checksum.status(),
            bytes: ready.as_ref().map(|(_, bytes)| *bytes),
            revision: ready.as_ref().map(|(hash, _)| hash[..REVISION].into()),
            url: ready
                .is_some()
                .then(|| format!("/api/phone/jobs/{job}/artifacts/{name}")),
            sha256: ready.map(|(hash, _)| hash),
            content_type: artifact.media_type,
            error: None,
        }
    }
}

/// Who looks at the jobs, and what is not theirs to say.
#[derive(Clone, Copy, Debug)]
pub(super) struct Viewer<'a> {
    pub(super) device_id: &'a str,
    pub(super) downloader_version: Option<&'a str>,
}

impl<'a> Job<'a> {
    /// The checksums are those of `job.artifacts`, in their order.
    pub(super) fn new(viewer: &Viewer<'a>, job: &'a PhoneJob, checksums: &[Checksum]) -> Self {
        let files = job.artifacts.iter().zip(checksums);
        let entries: Vec<_> = files
            .map(|(artifact, checksum)| Entry::new(&job.id, artifact, *checksum))
            .collect();
        let progress = job.progress;
        let downloaded = progress.filter(|progress| progress.stage == Stage::Download);
        Self {
            id: &job.id,
            revision: revision(job.status, job.problem, &entries),
            status: job.status,
            stage: progress.map(|progress| stage(progress.stage)),
            progress: Progress {
                percent: job.percent,
                segment: None,
                segments: None,
                download_percent: downloaded
                    .and_then(|progress| progress.fraction)
                    .map(|fraction| (fraction.clamp(0.0, 1.0) * 100.0) as u8),
            },
            separation: separation(job),
            queue_position: job.queue_position,
            title: job.title.as_deref(),
            source: source(&job.source),
            options: Options {
                audio_only: matches!(
                    job.source,
                    PhoneSource::Link {
                        audio_only: true,
                        ..
                    }
                ),
                separate_dialogue: job.separate_dialogue,
            },
            device_id: job.own.then_some(viewer.device_id),
            own: job.own,
            client_request_id: job.client_request_id.as_ref().map(RequestId::as_str),
            rerun_of: job.rerun_of.as_ref(),
            created: &job.created,
            started: job.started.as_deref(),
            finished: job.finished.as_deref(),
            error: job.problem.map(|problem| JobError {
                code: problem.code,
                message: problem.message,
                downloader_version: is_of_the_downloader(problem.code)
                    .then_some(viewer.downloader_version)
                    .flatten(),
            }),
            summary: job.summary.as_ref().map(|summary| Summary {
                duration_s: summary.duration,
                segments: summary.segments,
                words: summary.words,
                phenomena_counts: &summary.phenomena_counts,
            }),
            analysis: job.analysis.as_ref().map(|analysis| Analysis {
                rules_version: analysis.rules_version,
                phone_engine: analysis.phone_engine.as_deref(),
                dialogue_separation: analysis.dialogue_separation,
                phonotrainer_version: analysis.phonotrainer_version.as_deref(),
            }),
            media: job.media.as_ref(),
            artifacts: Some(entries),
        }
    }

    /// Without its files, for the events. The revision tells whether they are others.
    pub(super) fn lean(mut self) -> Self {
        self.artifacts = None;
        self
    }
}

/// Changes with what makes a phone fetch the job again, and with nothing else.
fn revision(status: JobStatus, problem: Option<Problem>, entries: &[Entry]) -> String {
    let files: Vec<_> = entries
        .iter()
        .map(|entry| (entry.name, entry.status, &entry.sha256))
        .collect();
    let content = (status, problem.map(|problem| problem.code), files);
    let text = serde_json::to_vec(&content).unwrap_or_default();
    HEXLOWER.encode(&digest(&SHA256, &text).as_ref()[..REVISION / 2])
}

/// The phone knows the steps that the first application had.
const fn stage(stage: Stage) -> &'static str {
    match stage {
        Stage::Download => "download",
        Stage::ExtractAudio => "extract",
        Stage::SeparateDialogue => "separate",
        Stage::Transcribe => "transcribe",
        Stage::RecognizePhones | Stage::MeasureProsody => "phones",
        Stage::LabelPhenomena | Stage::Save => "save",
    }
}

fn separation(job: &PhoneJob) -> Option<&'static str> {
    // Of an analysis made elsewhere nobody knows what was asked for.
    if matches!(job.source, PhoneSource::Import) {
        return None;
    }
    match &job.analysis {
        _ if !job.separate_dialogue => Some("off"),
        Some(analysis) if !analysis.dialogue_separation => Some("skipped"),
        _ => None,
    }
}

fn source(source: &PhoneSource) -> Source<'_> {
    let (url, site, file_name) = match source {
        PhoneSource::Link { url, site, .. } => (Some(&**url), Some(*site), None),
        PhoneSource::Upload { file_name } | PhoneSource::Path { file_name } => {
            (None, None, Some(&**file_name))
        }
        PhoneSource::Import => (None, None, None),
    };
    Source {
        kind: source.kind(),
        url,
        site,
        file_name,
    }
}

/// Those that a newer downloader may solve (8.2).
const fn is_of_the_downloader(code: ProblemCode) -> bool {
    use ProblemCode::*;
    matches!(
        code,
        LiveStream
            | TooLong
            | Playlist
            | DownloadForbidden
            | DownloadUnavailable
            | UnsupportedSite
            | Network
    )
}

/// `2026-10-10T09:41:00+00:00`, like the dates of the jobs. The time is in seconds since 1970.
pub(super) fn timestamp(time: u64) -> String {
    let time = i64::try_from(time)
        .ok()
        .and_then(|time| OffsetDateTime::from_unix_timestamp(time).ok())
        .unwrap_or(OffsetDateTime::UNIX_EPOCH);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}+00:00",
        time.year(),
        u8::from(time.month()),
        time.day(),
        time.hour(),
        time.minute(),
        time.second(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_has_whole_seconds_and_its_offset() {
        assert_eq!(timestamp(1_791_625_260), "2026-10-10T09:41:00+00:00");
    }

    /// Computed with the reference, `revision_of` of the Python application.
    #[test]
    fn the_revision_is_that_of_the_contract() {
        let failed = Problem {
            code: ProblemCode::DownloadForbidden,
            message: "",
        };
        assert_eq!(
            revision(JobStatus::Error, Some(failed), &[]),
            "fa67e80b4df9cdf9"
        );
        let entry = |name, status, sha256| Entry {
            name,
            role: "",
            status,
            bytes: None,
            sha256,
            revision: None,
            content_type: "",
            url: None,
            error: None,
        };
        let entries = [
            entry("analysis", "ready", Some("ab".repeat(32))),
            entry("audio_mix", "preparing", None),
        ];
        assert_eq!(
            revision(JobStatus::Done, None, &entries),
            "e3d455875d9006aa"
        );
    }
}
