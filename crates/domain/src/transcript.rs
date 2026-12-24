//! What the transcriber heard, word by word.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub language: String,
    pub language_probability: f64,
    /// Length of the recording in seconds.
    pub duration: f64,
    pub segments: Vec<TranscriptSegment>,
}

/// A phrase, as the transcriber cut it. Never empty of words.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub words: Vec<TranscriptWord>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TranscriptWord {
    /// Exactly as transcribed: case, punctuation and reduced spellings ("gonna") are kept.
    pub word: String,
    pub start: f64,
    pub end: f64,
    pub probability: f64,
}
