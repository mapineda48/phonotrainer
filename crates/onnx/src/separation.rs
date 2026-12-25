//! The dialogue of a recording, apart from music and effects: Hybrid Transformer Demucs.
//!
//! The network hears 7.8 s of stereo at 44.1 kHz at a time. A recording passes through three
//! layers, each of which only holds what it is working on:
//!
//! - [`track`]: the whole recording, brought to a common level and cut in chunks of a minute.
//! - [`chunk`]: a chunk, cut in overlapping segments.
//! - [`segment`]: a segment, with the spectrogram that the network takes and gives back.
//!
//! The cuts, the fades and the levels are those of demucs and of the previous application: with
//! others the result is also dialogue, but not the one the rules were tuned on.

mod chunk;
mod segment;
mod track;

use std::{
    fmt,
    path::{Path, PathBuf},
};

use pt_domain::{
    Audio,
    audio::ANALYSIS_RATE,
    ports::{DialogueSeparator, MediaDecoder, Monitor, PortError},
};

use self::{
    segment::Demucs,
    track::{Loudness, Track},
};

/// The rate the network was trained at.
const SAMPLE_RATE: u32 = 44_100;

/// It loads the network for each recording and lets it go afterwards: that takes a few seconds at
/// most, against minutes of work, and what runs next needs the memory.
pub struct HtDemucs {
    weights: PathBuf,
    gpu: Option<PathBuf>,
    media: Box<dyn MediaDecoder>,
}

impl fmt::Debug for HtDemucs {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HtDemucs")
            .field("weights", &self.weights)
            .field("gpu", &self.gpu)
            .finish_non_exhaustive()
    }
}

impl HtDemucs {
    /// `weights` is the `955717e8.safetensors` of the model.
    pub fn new(weights: impl Into<PathBuf>, media: Box<dyn MediaDecoder>) -> Self {
        Self {
            weights: weights.into(),
            gpu: None,
            media,
        }
    }

    /// Runs on the GPU, if there is one that can. `provider` is ONNX Runtime's library for it.
    #[must_use]
    pub fn with_gpu(mut self, provider: impl Into<PathBuf>) -> Self {
        self.gpu = Some(provider.into());
        self
    }
}

impl DialogueSeparator for HtDemucs {
    fn model_id(&self) -> &str {
        "htdemucs"
    }

    fn separate(&mut self, media: &Path, monitor: &dyn Monitor) -> Result<Audio, PortError> {
        // Before minutes of decoding, not after.
        Demucs::check(&self.weights)?;
        // The level of the whole recording comes before its first segment. Decoding it twice
        // takes seconds; holding it, gigabytes.
        let silent = OnlyCancellation(monitor);
        let mut loudness = Loudness::default();
        self.media
            .decode_stereo(media, SAMPLE_RATE, &silent, &mut |block| {
                loudness.add(block);
                Ok(())
            })?;
        let level = loudness.level().ok_or_else(|| {
            PortError::BadInput(format!("{} has no usable audio", media.display()))
        })?;

        let mut network = Demucs::load(&self.weights, self.gpu.as_deref(), monitor)?;
        let mut track = Track::new(&mut network, level, monitor)?;
        self.media
            .decode_stereo(media, SAMPLE_RATE, &silent, &mut |block| track.push(block))?;
        Ok(Audio {
            samples: track.finish()?,
            sample_rate: ANALYSIS_RATE,
        })
    }
}

/// Keeps the progress of the decoder out of that of the separation.
struct OnlyCancellation<'a>(&'a dyn Monitor);

impl Monitor for OnlyCancellation<'_> {
    fn progress(&self, _: f32) {}

    fn is_cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}
