//! The files this crate reads. Fetching them is somebody else's job.

use std::path::{Path, PathBuf};

use pt_domain::{job::WhisperModel, ports::PortError};
use whisper_rs::DtwModelPreset;

/// Silero VAD, from `ggml-org/whisper-vad` on Hugging Face.
pub const VAD_MODEL_FILE: &str = "ggml-silero-v6.2.0.bin";

/// Name of a Whisper model in `ggerganov/whisper.cpp` on Hugging Face.
///
/// With weights of eight bits: half the size and faster on the CPU, without losing accuracy (the
/// README has the numbers).
pub const fn model_file(model: WhisperModel) -> &'static str {
    match model {
        WhisperModel::Tiny => "ggml-tiny-q8_0.bin",
        WhisperModel::Base => "ggml-base-q8_0.bin",
        WhisperModel::Small => "ggml-small-q8_0.bin",
        WhisperModel::Medium => "ggml-medium-q8_0.bin",
    }
}

/// Which attention heads of a model follow the sound: word times are read from them.
pub(crate) const fn alignment_heads(model: WhisperModel) -> DtwModelPreset {
    match model {
        WhisperModel::Tiny => DtwModelPreset::Tiny,
        WhisperModel::Base => DtwModelPreset::Base,
        WhisperModel::Small => DtwModelPreset::Small,
        WhisperModel::Medium => DtwModelPreset::Medium,
    }
}

pub(crate) fn find(directory: &Path, file: &str, what: &str) -> Result<PathBuf, PortError> {
    let path = directory.join(file);
    if path.is_file() {
        Ok(path)
    } else {
        Err(PortError::Unavailable {
            what: what.to_owned(),
            reason: format!("{} does not exist", path.display()),
        })
    }
}
