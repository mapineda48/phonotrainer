//! What a person who listens says of an analysis.
//!
//! A sample of the words is played, the least certain ones first, and each gets a [`Verdict`].
//! They are kept in `review.json`, next to the document they are about.

mod file;
mod sample;
#[cfg(test)]
mod tests;

use std::path::PathBuf;

use pt_domain::{Phenomenon, analysis::Word, num::round_to};
use serde::{Deserialize, Serialize};

pub use file::{read, save};
pub use sample::sample;

use crate::store::StoreError;

/// Words in a sample unless told.
pub const DEFAULT_SAMPLE: u32 = 20;
pub const MAX_SAMPLE: u32 = 500;
pub const DEFAULT_SEED: i64 = 48;

/// Whether the analysis of a word is what is heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    Ok,
    Wrong,
    Unsure,
}

impl Verdict {
    pub const ALL: [Self; 3] = [Self::Ok, Self::Wrong, Self::Unsure];
}

/// Words to listen to, in the order they are said.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct ReviewSample {
    pub seed: i64,
    pub n: u32,
    pub items: Vec<SampleItem>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct SampleItem {
    pub segment: usize,
    pub word_idx: usize,
    pub word: Word,
    pub segment_text: String,
    pub segment_start: f64,
    pub segment_end: f64,
}

/// Verdicts to add to the review of an analysis, and the sample they were given on.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct ReviewRequest {
    pub seed: i64,
    pub n: u32,
    pub verdicts: Vec<GivenVerdict>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct GivenVerdict {
    pub segment: usize,
    pub word_idx: usize,
    pub verdict: Verdict,
    #[serde(default)]
    #[cfg_attr(feature = "typescript", ts(optional, as = "Option<String>"))]
    pub note: String,
}

/// The review of an analysis and the agreement it gives.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Review {
    #[serde(flatten)]
    pub agreement: Agreement,
    /// Verdicts on what the analysis no longer says, because it was made again. They stay in the
    /// file and are not counted.
    pub outdated: u32,
    /// Those that are counted, in the order the words are said.
    pub items: Vec<ReviewItem>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Agreement {
    /// The last sample verdicts were given on: with these two it is drawn again.
    pub seed: i64,
    pub n: u32,
    pub ok: u32,
    pub wrong: u32,
    pub unsure: u32,
    /// Words with a verdict.
    pub sampled: u32,
    /// The share of `ok`, without those the person was unsure about.
    pub accuracy: Option<f64>,
}

impl Agreement {
    fn of(items: &[ReviewItem], seed: i64, n: u32) -> Self {
        let count =
            |verdict| -> u32 { items.iter().map(|i| u32::from(i.verdict == verdict)).sum() };
        let [ok, wrong, unsure] = Verdict::ALL.map(count);
        let decided = ok + wrong;
        let accuracy = (decided > 0).then(|| round_to(f64::from(ok) / f64::from(decided), 3));
        Self {
            seed,
            n,
            ok,
            wrong,
            unsure,
            sampled: decided + unsure,
            accuracy,
        }
    }
}

/// A verdict and what the analysis said of the word when it was given.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct ReviewItem {
    pub segment: usize,
    pub word_idx: usize,
    pub word: String,
    pub t_start: f64,
    pub t_end: f64,
    pub phenomena: Vec<Phenomenon>,
    pub attracted_count: u32,
    pub low_confidence: bool,
    /// Not in the reviews of the previous application.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional))]
    pub realized_ipa: Option<String>,
    pub verdict: Verdict,
    pub note: String,
}

impl ReviewItem {
    fn new(given: &GivenVerdict, word: &Word) -> Self {
        Self {
            segment: given.segment,
            word_idx: given.word_idx,
            word: word.word.clone(),
            t_start: word.start,
            t_end: word.end,
            phenomena: word.phenomena.clone(),
            attracted_count: word.attracted_count,
            low_confidence: word.low_confidence,
            realized_ipa: Some(word.realized_ipa.clone()),
            verdict: given.verdict,
            note: given.note.clone(),
        }
    }

    /// Whether the analysis still says of this word what the verdict is about.
    fn is_about(&self, word: &Word) -> bool {
        let heard = self.realized_ipa.as_ref();
        self.word == word.word
            && (self.t_start, self.t_end) == (word.start, word.end)
            && self.phenomena == word.phenomena
            && self.attracted_count == word.attracted_count
            && self.low_confidence == word.low_confidence
            && heard.is_none_or(|heard| *heard == word.realized_ipa)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ReviewError {
    /// The document, or the file of the review.
    #[error(transparent)]
    Store(#[from] StoreError),
    /// Nothing is written over it: it may hold verdicts.
    #[error("{} is not a review", path.display())]
    NotAReview {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("the analysis has no word {word_idx} in its segment {segment}")]
    NoSuchWord { segment: usize, word_idx: usize },
}
