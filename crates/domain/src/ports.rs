//! What the application needs from the outside world.
//!
//! Each trait is implemented by one crate (`pt-asr`, `pt-onnx`, `pt-media`) and by the fakes the
//! tests use. Calls block: the application runs them on threads of its own, one model at a time.
//!
//! [`PhoneLibrary`] is the exception: `pt-link` needs it, and the application implements it.

pub mod phone_library;

use std::{
    io,
    net::IpAddr,
    path::{Path, PathBuf},
};

use crate::{Audio, Emissions, Transcript, job::WhisperModel};
use phone_library::MediaFacts;
pub use phone_library::{PhoneLibrary, PhoneLimits};

/// How a long call reports back, and how it learns it should stop.
pub trait Monitor: Sync {
    /// Work done so far within the call, 0 to 1.
    fn progress(&self, fraction: f32);

    fn is_cancelled(&self) -> bool;

    /// Call it between units of work: `checkpoint()?` ends the call once the user cancels.
    fn checkpoint(&self) -> Result<(), PortError> {
        if self.is_cancelled() {
            Err(PortError::Cancelled)
        } else {
            Ok(())
        }
    }
}

/// Reports nothing and never cancels.
#[derive(Clone, Copy, Debug, Default)]
pub struct Unmonitored;

impl Monitor for Unmonitored {
    fn progress(&self, _fraction: f32) {}

    fn is_cancelled(&self) -> bool {
        false
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PortError {
    /// The user cancelled: an order, not a failure.
    #[error("cancelled")]
    Cancelled,
    /// Something this needs is not installed or not downloaded yet.
    #[error("{what} is not available: {reason}")]
    Unavailable { what: String, reason: String },
    /// A program is there, but the system refuses to start it: installing it again changes nothing.
    #[error("the system does not let {what} run")]
    Blocked { what: String },
    /// The input cannot be processed (a corrupt file, a file with no audio).
    #[error("{0}")]
    BadInput(String),
    #[error("{context}")]
    Failed {
        context: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
}

impl PortError {
    pub fn failed(
        context: impl Into<String>,
        source: impl Into<Box<dyn std::error::Error + Send + Sync>>,
    ) -> Self {
        Self::Failed {
            context: context.into(),
            source: source.into(),
        }
    }
}

pub trait SpeechToText: Send {
    /// What the document names as the author of the transcript: the engine and its model.
    fn model_id(&self, model: WhisperModel) -> String {
        format!("whisper {}", model.key())
    }

    /// `audio` is mono at [`crate::audio::ANALYSIS_RATE`]. The text is not post-processed.
    fn transcribe(
        &mut self,
        audio: &Audio,
        model: WhisperModel,
        language: &str,
        monitor: &dyn Monitor,
    ) -> Result<Transcript, PortError>;
}

/// A CTC phone recognizer.
pub trait PhoneRecognizer: Send {
    /// Key written in the document (`timit61`).
    fn engine(&self) -> &str;

    fn model_id(&self) -> &str;

    /// The labels of the emission columns, in order.
    fn labels(&self) -> &[String];

    /// `samples` is a mono excerpt at [`crate::audio::ANALYSIS_RATE`].
    fn emissions(&mut self, samples: &[f32]) -> Result<Emissions, PortError>;
}

pub trait DialogueSeparator: Send {
    fn model_id(&self) -> &str;

    /// The dialogue of any media file, mono at [`crate::audio::ANALYSIS_RATE`].
    fn separate(&mut self, media: &Path, monitor: &dyn Monitor) -> Result<Audio, PortError>;
}

pub trait MediaDecoder: Send + Sync {
    /// The main audio track of `media`, downmixed to mono and resampled.
    fn decode_mono(
        &self,
        media: &Path,
        sample_rate: u32,
        monitor: &dyn Monitor,
    ) -> Result<Audio, PortError>;

    /// Interleaved stereo in blocks, for tracks too long to hold in memory.
    fn decode_stereo(
        &self,
        media: &Path,
        sample_rate: u32,
        monitor: &dyn Monitor,
        on_block: &mut dyn FnMut(&[f32]) -> Result<(), PortError>,
    ) -> Result<(), PortError>;
}

/// The names of the network.
pub trait NameResolver: Send + Sync {
    /// Every address of a host now, or an error if nobody answers in a few seconds.
    fn addresses(&self, host: &str) -> io::Result<Vec<IpAddr>>;
}

/// Looks into media files without decoding them.
pub trait MediaInspector: Send + Sync {
    /// Fails when nobody could look. A file with nothing to play is [`MediaKind::None`].
    ///
    /// [`MediaKind::None`]: phone_library::MediaKind::None
    fn inspect(&self, media: &Path) -> Result<MediaFacts, PortError>;
}

/// One video to download.
#[derive(Clone, Copy, Debug)]
pub struct DownloadRequest<'a> {
    pub url: &'a str,
    pub audio_only: bool,
    /// Created when missing. A file it already holds for the same video is reused.
    pub directory: &'a Path,
    /// Whoever asks is not at this computer. The download keeps to these limits, only uses the
    /// extractors that are made for one site, and never connects to an address that is not
    /// public ([`crate::web`]). What it had received stays only if it failed for another reason.
    pub limits: Option<PhoneLimits>,
}

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("that is a playlist: paste the link of a single video")]
    Playlist,
    #[error("this is a live or upcoming stream: streams cannot be analyzed")]
    LiveStream,
    /// The site is not as the downloader knows it. A later version of the downloader may know it.
    #[error("the downloader does not understand this site as it is now")]
    SiteChanged(#[source] PortError),
    /// This and the ones that follow are only told of a download with limits.
    #[error("the link, or something it leads to, is at a private or local address")]
    RefusedAddress,
    #[error("the video is longer or larger than the limit")]
    TooLong,
    #[error("there is not enough free space for the video")]
    NoSpace,
    #[error("no extractor is made for that site")]
    UnsupportedSite(#[source] PortError),
    #[error("the video is private, was removed or needs an account")]
    VideoUnavailable(#[source] PortError),
    #[error("the site could not be reached")]
    Network(#[source] PortError),
    #[error(transparent)]
    Port(#[from] PortError),
}

pub trait MediaDownloader: Send + Sync {
    /// The downloaded file. Progress is reported only while the size is known.
    fn download(
        &self,
        request: &DownloadRequest<'_>,
        monitor: &dyn Monitor,
    ) -> Result<PathBuf, DownloadError>;
}
