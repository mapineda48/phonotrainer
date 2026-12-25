//! The vocabulary the interfaces show as it is, so that none of them keeps a copy: the phenomena
//! and the figures, what can be asked of an analysis, and the limits of a review and of a take.

use pt_domain::job::{AnalysisOptions, WhisperModel};
use pt_dsp::learner::{MAX_SPAN_S, MAX_TAKE_S, MIN_TAKE_S};
use pt_phonetics::reference::{Taxonomy, taxonomy};
use serde::Serialize;

use crate::review::{DEFAULT_SAMPLE, DEFAULT_SEED, MAX_SAMPLE, Verdict};

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Reference {
    #[serde(flatten)]
    pub taxonomy: Taxonomy,
    /// What a person can say about a word they review.
    pub verdicts: [Verdict; 3],
    pub options: Choices,
    pub review: ReviewLimits,
    pub recording: RecordingLimits,
}

/// What can be chosen for an analysis.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Choices {
    pub whisper_models: [WhisperModel; 4],
    pub phone_engine_notes: EngineNotes,
    pub defaults: AnalysisOptions,
}

/// What each phone engine is. There is nothing to choose: new analyses are made with `timit61`,
/// and `espeak` explains the ones made by earlier versions. The license is not decoration: the
/// training data of the engine is not free for every use.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct EngineNotes {
    pub timit61: &'static str,
    pub espeak: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ReviewLimits {
    pub default_n: u32,
    pub default_seed: i64,
    pub max_n: u32,
}

/// Record yourself. The interface stops recording at `max_seconds`.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct RecordingLimits {
    pub max_seconds: f64,
    pub min_seconds: f64,
    pub max_span_seconds: f64,
}

pub fn reference() -> Reference {
    Reference {
        taxonomy: taxonomy(),
        verdicts: Verdict::ALL,
        options: Choices {
            whisper_models: WhisperModel::ALL,
            phone_engine_notes: EngineNotes {
                timit61: "Narrow phonetic recognizer (TIMIT-61): hears flaps, glottal stops, \
                          unreleased stops and weak forms. Weights Apache-2.0; trained on TIMIT \
                          (LDC), whose data is licensed for non-commercial research.",
                espeak: "The engine of earlier versions (wav2vec2 trained on espeak-ng \
                         transcriptions). It tends to hear the dictionary form instead of what \
                         was said.",
            },
            defaults: AnalysisOptions::default(),
        },
        review: ReviewLimits {
            default_n: DEFAULT_SAMPLE,
            default_seed: DEFAULT_SEED,
            max_n: MAX_SAMPLE,
        },
        recording: RecordingLimits {
            max_seconds: MAX_TAKE_S,
            min_seconds: MIN_TAKE_S,
            max_span_seconds: MAX_SPAN_S,
        },
    }
}
