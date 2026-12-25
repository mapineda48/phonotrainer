//! The library as a paired phone sees it, and what a phone may ask of it.
//!
//! `pt-link` turns this into the routes of `android/docs/server-contract.md`, and the application
//! implements it. The link keeps what is not the library's: checksums and what is computed from
//! them (`revision`), uploads in pieces, how often a phone may ask, and which phones there are.
//!
//! **Nothing that comes out of here says where something is in this computer, who uses it or what
//! a program printed** (4.6 of the contract). That is why a file is opened here instead of named,
//! and why the text of a problem is one of ours and not of the program that failed.
//!
//! Every call may touch the disk, and those that take a link also ask for its host, which takes up
//! to some seconds: they are not for the thread of an event loop.

use std::{
    fmt,
    io::{Read, Seek},
    path::PathBuf,
    str::FromStr,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};

use crate::job::{JobEvent, JobId, JobStatus, JobSummary, Progress};

/// The library, for one or several phones.
pub trait PhoneLibrary: Send + Sync {
    /// Who this library is, wherever its folder is moved.
    fn library_id(&self) -> &str;

    fn limits(&self) -> PhoneLimits;

    /// Free in the disk of the library. `None` when the system does not say.
    fn free_bytes(&self) -> Option<u64>;

    /// Every job, whoever made it, in the order of their ids. `device` is who looks: it is told
    /// which ones are its own.
    fn jobs(&self, device: &DeviceId) -> Vec<PhoneJob>;

    fn job(&self, device: &DeviceId, id: &JobId) -> Result<PhoneJob, PhoneError>;

    /// The job that a request made. For the answers that a phone lost.
    fn requested(&self, request: &RequestKey) -> Result<PhoneJob, PhoneError>;

    /// Opens a file of a finished job, of any phone.
    fn open(&self, id: &JobId, name: ArtifactName) -> Result<ArtifactFile, PhoneError>;

    /// Looks into the original of a finished job, which takes a moment the first time. From then
    /// on it is [`PhoneJob::media`], unless nobody could look. For whoever computes the checksums
    /// to call as well.
    fn examine(&self, id: &JobId) -> Result<MediaFacts, PhoneError>;

    /// What [`PhoneLibrary::add_file`] would answer, before the phone sends a byte: the job, when
    /// this request already made it, or `None` when the file can come. `reserved` is what the
    /// disk still has to receive of other files.
    fn offer(
        &self,
        request: &RequestKey,
        file: &FileOffer,
        reserved: u64,
    ) -> Result<Option<PhoneJob>, PhoneError>;

    /// Queues a file that has arrived whole. It is moved into the library, so it should be in the
    /// same disk: from another one it is copied first. If this fails, it stays where it was; if
    /// the request had already made its job, it is no longer needed and stays too.
    fn add_file(&self, request: &RequestKey, file: ReceivedFile) -> Result<Made, PhoneError>;

    /// Queues the video of a link. It is downloaded under [`PhoneLimits`], and only from
    /// addresses that anybody can reach.
    fn add_link(&self, request: &RequestKey, link: &NewLink) -> Result<Made, PhoneError>;

    /// Makes a new job in the place of one that failed or was cancelled, which goes. `audio_only`
    /// changes what is downloaded; only a link has that choice.
    fn rerun(
        &self,
        request: &RequestKey,
        id: &JobId,
        audio_only: Option<bool>,
    ) -> Result<Made, PhoneError>;

    /// Stops a job of the phone. One that waits is cancelled at once, one that runs in a moment,
    /// and one that failed or was cancelled stays as it is.
    fn cancel(&self, device: &DeviceId, id: &JobId) -> Result<PhoneJob, PhoneError>;

    /// Removes a job of the phone that failed or was cancelled.
    fn delete(&self, device: &DeviceId, id: &JobId) -> Result<(), PhoneError>;

    /// Removes a finished analysis, whoever made it. It cannot be undone and the order may have
    /// waited in the phone for days, so it names the library it was given for.
    ///
    /// How many of these a phone may ask for, and writing down who did, are the link's.
    fn delete_finished(&self, library: &str, id: &JobId) -> Result<Deletion, PhoneError>;

    /// Hears about every job from now on.
    fn subscribe(&self) -> Box<dyn JobNews>;

    /// The texts and names every interface shows (6.8), as a JSON object. It has no `api_version`:
    /// that number is of the protocol, and the link adds it.
    fn reference(&self) -> Result<String, PhoneError>;
}

/// What happens to the jobs, for one listener.
pub trait JobNews: Send {
    /// Waits until something happens and gives everything that did, or nothing if nothing does in
    /// time, or `None` once the library is closed. A job that changed ten times is told once: what
    /// is true of it now is in [`PhoneLibrary::job`].
    fn wait(&self, timeout: Duration) -> Option<Vec<JobEvent>>;
}

/// One paired phone (`dev_…`).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DeviceId(String);

impl DeviceId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The `client_request_id` a phone gives to something it asks for: a UUID, in lower case.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct RequestId(String);

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("that is not the id of a request")]
pub struct InvalidRequestId;

impl RequestId {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for RequestId {
    type Err = InvalidRequestId;

    fn from_str(id: &str) -> Result<Self, InvalidRequestId> {
        let is_uuid = id.len() == 36
            && id.bytes().enumerate().all(|(i, byte)| match i {
                8 | 13 | 18 | 23 => byte == b'-',
                _ => byte.is_ascii_hexdigit(),
            });
        match is_uuid {
            true => Ok(Self(id.to_ascii_lowercase())),
            false => Err(InvalidRequestId),
        }
    }
}

impl fmt::Display for RequestId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// One request of one phone. Asked again, it gives the job it made the first time, for as long as
/// that job is there. Another phone may use the same id for something else.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RequestKey {
    pub device: DeviceId,
    pub id: RequestId,
}

/// What something may cost when whoever asks for it is not at this computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PhoneLimits {
    /// Of a file that a phone sends, and of a video that it asks for.
    pub max_bytes: u64,
    /// Of a video that it asks for.
    pub max_link_duration: Duration,
    /// What must be left in the disk after either.
    pub min_free_bytes: u64,
}

const GIB: u64 = 1 << 30;

impl Default for PhoneLimits {
    /// Those of 4.7 of the contract.
    fn default() -> Self {
        Self {
            max_bytes: 2 * GIB,
            max_link_duration: Duration::from_secs(3600),
            min_free_bytes: 2 * GIB,
        }
    }
}

/// A job, as one phone sees it.
#[derive(Clone, Debug, PartialEq)]
pub struct PhoneJob {
    pub id: JobId,
    pub status: JobStatus,
    /// 1 for the next to start. Only while it waits.
    pub queue_position: Option<usize>,
    /// Where it is, or how far it got when it stopped. `None` while it waits and once it is done.
    pub progress: Option<Progress>,
    /// Of the whole job, 0 to 100.
    pub percent: u8,
    /// `None` for a link until its video is downloaded: nobody knows it before.
    pub title: Option<String>,
    pub source: PhoneSource,
    /// Isolating the dialogue was asked for. [`AnalysisFacts::dialogue_separation`] says whether it
    /// could be done.
    pub separate_dialogue: bool,
    /// The phone that looks made it. Whose a job of another one is, is not told.
    pub own: bool,
    /// The request that made it. Only of its own jobs.
    pub client_request_id: Option<RequestId>,
    /// The failed or cancelled job that this one took the place of.
    pub rerun_of: Option<JobId>,
    /// ISO 8601 in UTC with whole seconds, like the other two.
    pub created: String,
    pub started: Option<String>,
    pub finished: Option<String>,
    /// Of a job that failed or was cancelled.
    pub problem: Option<Problem>,
    /// This and the rest, of a finished one.
    pub summary: Option<JobSummary>,
    pub analysis: Option<AnalysisFacts>,
    /// Also `None` until [`PhoneLibrary::examine`] has looked.
    pub media: Option<MediaFacts>,
    pub artifacts: Vec<Artifact>,
    pub allowed: Allowed,
}

/// What the phone that looks may do with a job now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Allowed {
    pub cancel: bool,
    pub delete: bool,
    pub delete_finished: bool,
    pub rerun: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PhoneSource {
    /// A video of the web.
    Link {
        /// Without the user and the password that it may have.
        url: String,
        site: Site,
        audio_only: bool,
    },
    /// A file that a phone sent.
    Upload { file_name: String },
    /// A file of this computer.
    Path { file_name: String },
    /// An analysis made elsewhere. Deleting it only takes it off the list.
    Import,
}

impl PhoneSource {
    /// `source.kind` in the contract.
    pub const fn kind(&self) -> &'static str {
        match self {
            Self::Link { .. } => "link",
            Self::Upload { .. } => "upload",
            Self::Path { .. } => "path",
            Self::Import => "import",
        }
    }
}

/// The sites that a phone shows in a way of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Site {
    YoutubeShorts,
    Youtube,
    X,
    Other,
}

/// Why a job did not finish.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Problem {
    pub code: ProblemCode,
    /// For a person. It is one of ours, whatever the program that failed said.
    pub message: &'static str,
}

/// The codes of 8.2 of the contract. The phone takes one it does not know for
/// `processing_failed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    Cancelled,
    Interrupted,
    RefusedAddress,
    LiveStream,
    TooLong,
    Playlist,
    DownloadForbidden,
    DownloadUnavailable,
    UnsupportedSite,
    Network,
    NoSpace,
    ToolMissing,
    NotMedia,
    ExtractFailed,
    ProcessingFailed,
}

/// How an analysis was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnalysisFacts {
    /// `None` is the first rules.
    pub rules_version: Option<u32>,
    pub phone_engine: Option<String>,
    /// It listened to the dialogue apart from the rest.
    pub dialogue_separation: bool,
    pub phonotrainer_version: Option<String>,
}

/// What is inside the original of a job. The names are those of the contract and of the records.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaFacts {
    pub kind: MediaKind,
    /// As ffmpeg calls it (`h264`), of the video.
    pub codec: Option<String>,
    /// As it is stored, before `rotation`.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// Degrees clockwise to show it: 0, 90, 180 or 270.
    pub rotation: u16,
    /// Where, in the time of the video, the audio begins, which is the zero of the analysis.
    pub start_offset_ms: i64,
    pub duration_s: Option<f64>,
}

impl MediaFacts {
    /// Of a file that nobody could look into.
    pub const fn unknown(kind: MediaKind) -> Self {
        Self {
            kind,
            codec: None,
            width: None,
            height: None,
            rotation: 0,
            start_offset_ms: 0,
            duration_s: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    Video,
    Audio,
    None,
}

/// A file that a phone may have of a job.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Artifact {
    pub name: ArtifactName,
    pub media_type: &'static str,
    /// `None` when it is no longer there. The library loses no file of its own: it is the original,
    /// or an analysis made elsewhere.
    pub file: Option<FileStamp>,
}

/// Tells one content of a file from another without reading it. What is computed from the content,
/// such as its checksum, is good for as long as this is the same.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FileStamp {
    pub bytes: u64,
    pub modified: SystemTime,
}

/// The files of a job that leave the computer. The rest (the report, the review, the records)
/// never do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ArtifactName {
    /// The document, `analysis.json`.
    Analysis,
    AudioMix,
    /// Only when the analysis listened to it.
    AudioDialogue,
    /// The original, when there is a picture to show.
    Original,
}

impl ArtifactName {
    pub const ALL: [Self; 4] = [
        Self::Analysis,
        Self::AudioMix,
        Self::AudioDialogue,
        Self::Original,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Analysis => "analysis",
            Self::AudioMix => "audio_mix",
            Self::AudioDialogue => "audio_dialogue",
            Self::Original => "original",
        }
    }

    /// What it is for, `role` in the contract. Several files may serve for the same.
    pub const fn role(self) -> &'static str {
        match self {
            Self::Analysis => "clip_data",
            Self::AudioMix => "audio_mix",
            Self::AudioDialogue => "audio_dialogue",
            Self::Original => "video",
        }
    }
}

impl FromStr for ArtifactName {
    type Err = PhoneError;

    fn from_str(name: &str) -> Result<Self, PhoneError> {
        let known = Self::ALL.into_iter().find(|known| known.as_str() == name);
        known.ok_or(PhoneError::UnknownArtifact)
    }
}

/// Something to read from any point. It ends or fails if the file goes, but never turns into
/// another file.
pub trait Content: Read + Seek + Send {}

impl<T: Read + Seek + Send> Content for T {}

/// An open file. Its job may be deleted meanwhile: what is open can be read to its end.
pub struct ArtifactFile {
    pub media_type: &'static str,
    /// Of what is open, which may not be what was listed a moment ago.
    pub stamp: FileStamp,
    pub content: Box<dyn Content>,
}

impl fmt::Debug for ArtifactFile {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ArtifactFile")
            .field("media_type", &self.media_type)
            .field("stamp", &self.stamp)
            .finish_non_exhaustive()
    }
}

/// A file, as a phone declares it before sending it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileOffer {
    /// A name and not a path. The library keeps it as like it as this system lets it.
    pub name: String,
    pub bytes: u64,
    pub sha256: [u8; 32],
}

/// A file that arrived. Whoever received it has checked that it is the one that was offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReceivedFile {
    pub offer: FileOffer,
    pub path: PathBuf,
    /// `None` is what the application does when nobody says.
    pub separate_dialogue: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewLink {
    pub url: String,
    pub audio_only: bool,
    /// `None` is what the application does when nobody says.
    pub separate_dialogue: Option<bool>,
}

/// The job of a request.
#[derive(Clone, Debug, PartialEq)]
pub struct Made {
    pub job: PhoneJob,
    /// False when an earlier one like this had already made it.
    pub is_new: bool,
}

/// What became of a finished analysis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deletion {
    Deleted,
    /// It was made elsewhere and its files stay there.
    LeftTheList,
    /// Nobody has to ask again: this is as good as having deleted it now.
    AlreadyGone,
}

/// Why a phone does not get what it asked for: one for each code of 8.1 of the contract that
/// depends on the library.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, thiserror::Error)]
pub enum PhoneError {
    #[error("There is no such analysis.")]
    UnknownJob,
    #[error("No analysis was made by that request.")]
    UnknownRequest,
    #[error("There is no such file.")]
    UnknownArtifact,
    #[error("That file is not available now.")]
    ArtifactNotReady,
    #[error("The request is not valid.")]
    InvalidRequest,
    #[error("Only complete http and https links can be analyzed.")]
    InvalidUrl,
    #[error("This link points to a private or local address.")]
    RefusedAddress,
    #[error("The computer could not check where this link leads. Try again later.")]
    CannotCheckLink,
    #[error("That is not an audio or video file PhonoTrainer reads.")]
    UnsupportedType,
    #[error("The file is larger than this computer accepts.")]
    TooLarge,
    #[error("The computer is low on space.")]
    NoSpace,
    #[error("That request was already used for something else.")]
    KeyConflict,
    #[error("Another device made that analysis.")]
    NotOwnJob,
    /// Too late to cancel.
    #[error("That analysis is already finished.")]
    AlreadyFinished,
    #[error("Only an analysis that failed or was cancelled can be removed like this.")]
    NotDeletable,
    #[error("Only an analysis that failed or was cancelled can run again.")]
    NotRerunnable,
    #[error("The computer no longer has the file of that analysis.")]
    SourceGone,
    #[error("Only a link can be analyzed with audio only.")]
    InvalidOption,
    /// The current one is [`PhoneLibrary::library_id`].
    #[error("The computer is using another library now.")]
    LibraryChanged,
    #[error("Only a finished analysis can be deleted from a phone.")]
    NotFinished,
    /// The disk could not be read or written. The log says why.
    #[error("The computer could not do it. Try again later.")]
    ServerError,
}

impl PhoneError {
    pub const ALL: [Self; 21] = [
        Self::UnknownJob,
        Self::UnknownRequest,
        Self::UnknownArtifact,
        Self::ArtifactNotReady,
        Self::InvalidRequest,
        Self::InvalidUrl,
        Self::RefusedAddress,
        Self::CannotCheckLink,
        Self::UnsupportedType,
        Self::TooLarge,
        Self::NoSpace,
        Self::KeyConflict,
        Self::NotOwnJob,
        Self::AlreadyFinished,
        Self::NotDeletable,
        Self::NotRerunnable,
        Self::SourceGone,
        Self::InvalidOption,
        Self::LibraryChanged,
        Self::NotFinished,
        Self::ServerError,
    ];

    /// Its name in the contract.
    pub const fn code(self) -> &'static str {
        match self {
            Self::UnknownJob => "unknown_job",
            Self::UnknownRequest => "unknown_request",
            Self::UnknownArtifact => "unknown_artifact",
            Self::ArtifactNotReady => "artifact_not_ready",
            Self::InvalidRequest => "invalid_request",
            Self::InvalidUrl => "invalid_url",
            Self::RefusedAddress => "refused_address",
            Self::CannotCheckLink => "cannot_check_link",
            Self::UnsupportedType => "unsupported_type",
            Self::TooLarge => "too_large",
            Self::NoSpace => "no_space",
            Self::KeyConflict => "key_conflict",
            Self::NotOwnJob => "not_own_job",
            Self::AlreadyFinished => "already_finished",
            Self::NotDeletable => "not_deletable",
            Self::NotRerunnable => "not_rerunnable",
            Self::SourceGone => "source_gone",
            Self::InvalidOption => "invalid_option",
            Self::LibraryChanged => "library_changed",
            Self::NotFinished => "not_finished",
            Self::ServerError => "server_error",
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    const CONTRACT: &str = include_str!("../../../../android/docs/server-contract.md");

    /// A section of the contract, from its heading to the next one.
    fn section(heading: &str) -> &'static str {
        let from = CONTRACT.find(heading).unwrap() + heading.len();
        let rest = &CONTRACT[from..];
        &rest[..rest.find("\n##").unwrap_or(rest.len())]
    }

    #[test]
    fn every_error_has_a_code_of_the_contract_and_no_other_has_it() {
        let table = section("### 8.1 Request-level codes");
        let codes: BTreeSet<_> = PhoneError::ALL.map(PhoneError::code).into();
        assert_eq!(codes.len(), PhoneError::ALL.len());
        for code in codes {
            assert!(table.contains(&format!("`{code}`")), "{code}");
        }
    }

    #[test]
    fn every_problem_has_a_code_of_the_contract() {
        use ProblemCode::*;
        let table = section("### 8.2 Job failure codes");
        let codes = [
            Cancelled,
            Interrupted,
            RefusedAddress,
            LiveStream,
            TooLong,
            Playlist,
            DownloadForbidden,
            DownloadUnavailable,
            UnsupportedSite,
            Network,
            NoSpace,
            ToolMissing,
            NotMedia,
            ExtractFailed,
            ProcessingFailed,
        ];
        for (row, code) in codes.into_iter().enumerate() {
            let code = serde_json::to_value(code).unwrap();
            let code = code.as_str().unwrap();
            assert!(
                table.contains(&format!("| {} | `{code}` |", row + 1)),
                "{code}"
            );
        }
    }

    #[test]
    fn every_file_has_the_name_and_the_role_of_the_contract() {
        let table = section("#### 6.4.1 Artifact names");
        for name in ArtifactName::ALL {
            let row = format!("| `{}` | `{}` |", name.as_str(), name.role());
            assert!(table.contains(&row), "{row}");
            assert_eq!(name.as_str().parse(), Ok(name));
            assert_eq!(serde_json::to_value(name).unwrap(), name.as_str());
        }
        for other in ["", "job", "report", "../analysis", "Analysis", "poster"] {
            assert_eq!(
                other.parse::<ArtifactName>(),
                Err(PhoneError::UnknownArtifact)
            );
        }
    }

    #[test]
    fn the_id_of_a_request_is_a_uuid_in_any_case() {
        let id: RequestId = "0000000A-0000-4000-8000-00000000000F".parse().unwrap();
        assert_eq!(id.as_str(), "0000000a-0000-4000-8000-00000000000f");
        for id in [
            "",
            "ab-1",
            "0000000a000040008000000000000000000f",
            "0000000a-0000-4000-8000-00000000000g",
            "{000000a-0000-4000-8000-00000000000f",
        ] {
            assert_eq!(id.parse::<RequestId>(), Err(InvalidRequestId), "{id}");
        }
    }
}
