//! Pitch, intensity, resampling and prosody: pure functions over samples.
//!
//! - [`praat`]: Praat's pitch and intensity analyses.
//! - [`prosody`]: the prosody of a recording, turn by turn and word by word.
//! - [`learner`]: a learner's take measured like the clip, and the two compared in words.
//! - [`resample`]: sample rate conversion, in blocks.
//! - [`stft`]: short-time Fourier transform, frame by frame.

pub mod learner;
mod numeric;
pub mod praat;
pub mod prosody;
#[cfg(test)]
mod recorded_calls;
pub mod resample;
mod sound;
pub mod stft;
#[cfg(test)]
mod test_signals;

pub use sound::{Sound, TimeSpan};
