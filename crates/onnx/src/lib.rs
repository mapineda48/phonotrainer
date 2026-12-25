//! Phone recognizer and dialogue separator on ONNX Runtime, behind the domain ports.
//!
//! - [`Wav2Vec2`] hears which sounds were actually pronounced.
//! - [`HtDemucs`] separates the dialogue from music and effects.
//!
//! The graphs of both networks are part of this crate. Their weights are the files their authors
//! published, which the application downloads: `README.md` says which.

mod phones;
mod runtime;
mod separation;
mod weights;

pub use phones::Wav2Vec2;
pub use runtime::GPU_PROVIDER_FILE;
pub use separation::HtDemucs;
