//! Speech to text with whisper.cpp, behind [`pt_domain::ports::SpeechToText`].
//!
//! [`WhisperCpp`] finds the speech with Silero VAD, gives it to Whisper in windows of half a
//! minute and returns phrases and words with their times in the recording. Word times come from
//! the attention of the decoder to the audio, aligned with dynamic time warping.

mod compute;
mod decoder;
mod engine;
mod models;
mod phrases;
mod speech;
mod vad;
mod words;

pub use compute::{Compute, Gpu, gpus};
pub use engine::WhisperCpp;
pub use models::{VAD_MODEL_FILE, model_file};

/// whisper.cpp writes to the standard error. This turns it into `tracing` events, once.
fn silence_native_logs() {
    whisper_rs::install_logging_hooks();
}
