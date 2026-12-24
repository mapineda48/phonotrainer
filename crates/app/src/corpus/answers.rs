//! What the corpus is asked and what it answers, as the interface reads it.

use indexmap::IndexMap;
use pt_domain::{Phenomenon, analysis::Metrics, job::JobId};
use pt_phonetics::{
    metrics::CorpusMetrics,
    reference::{Measure, Norm},
};
use serde::{Deserialize, Serialize};

/// The size of the corpus and what is most frequent in it. Every analysis counts, also those of
/// one same recording.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct CorpusStats {
    pub analyses: u32,
    /// Distinct file names.
    pub sources: u32,
    /// Distinct recordings: fewer than `analyses` when one was analyzed more than once.
    pub materials: u32,
    pub words: u32,
    pub segments: u32,
    /// Seconds.
    pub duration: f64,
    /// Most frequent first.
    pub phenomena: Vec<PhenomenonCount>,
    /// The words with the most labels.
    pub top_words: Vec<LabeledWord>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct PhenomenonCount {
    pub phenomenon: Phenomenon,
    pub count: u32,
    /// How many analyses it is in.
    pub analyses: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct LabeledWord {
    /// Lowercase and without punctuation.
    pub word: String,
    /// Labels, not words: one word may have several.
    pub count: u32,
}

/// How reduced the speech of the corpus is, next to what the literature reports.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct CorpusReduction {
    pub analyses: u32,
    /// Distinct recordings.
    pub materials: u32,
    /// Analyses the figures come from: the latest of each recording by each engine.
    pub measured: u32,
    /// Those left out because their document is gone.
    pub missing: u32,
    /// The default engine first. Engines are never added up.
    #[cfg_attr(
        feature = "typescript",
        ts(as = "std::collections::HashMap<String, CorpusMetrics>")
    )]
    pub by_engine: IndexMap<String, CorpusMetrics>,
    #[cfg_attr(
        feature = "typescript",
        ts(as = "std::collections::HashMap<Measure, Norm>")
    )]
    pub reference: IndexMap<Measure, Norm>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct CorpusAnalyses {
    /// The latest indexed first.
    pub items: Vec<CorpusAnalysis>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct CorpusAnalysis {
    /// The same as `job_id`. They were apart when an analysis could be indexed without a job.
    pub id: JobId,
    pub job_id: JobId,
    pub source: String,
    pub duration: f64,
    pub words: u32,
    pub segments: u32,
    pub attraction: bool,
    /// The same recording is in the corpus more than once.
    pub duplicate_source: bool,
    /// ISO 8601, UTC.
    pub indexed_at: String,
    pub phone_model: String,
    /// `None` until those of an earlier version are computed again: see [`super::Corpus::reduction`].
    pub metrics: Option<Metrics>,
}

/// Which occurrences to look for. Without a word, only words with a label are listed: most of the
/// others that diverge are failures of the alignment.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(default)]
pub struct OccurrenceQuery {
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub phenomenon: Option<Phenomenon>,
    /// Case, punctuation and apostrophes do not count. Empty is the same as none.
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub word: Option<String>,
    /// How many to list: 100 unless told, 1000 at most.
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub limit: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Occurrences {
    pub phenomenon: Option<Phenomenon>,
    pub word: Option<String>,
    /// How many there are, listed or not.
    pub total: u32,
    /// The most divergent first, and at the end those too short to be heard.
    pub items: Vec<Occurrence>,
}

/// A word of the corpus and where it is.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Occurrence {
    /// The same as `job_id`: see [`CorpusAnalysis::id`].
    pub analysis_id: JobId,
    pub job_id: JobId,
    pub analysis_source: String,
    pub analysis_attraction: bool,
    /// Linking and palatalization happen between a word and the next one.
    pub next_word: Option<String>,
    pub segment: usize,
    pub word_idx: usize,
    pub word: String,
    pub start: f64,
    pub end: f64,
    pub dict_ipa: String,
    pub canonical_ipa: String,
    pub realized_ipa: String,
    pub realized_raw_ipa: String,
    pub diff_cost: f64,
    pub attracted_count: u32,
    pub low_confidence: bool,
    pub oov: bool,
    pub lexical_form: Option<String>,
    pub phenomena: Vec<Phenomenon>,
    /// Almost always a failure of the alignment, and shorter than anyone can hear.
    pub too_short: bool,
}

/// How a word has been said, the most frequent first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct WordVariants {
    pub word: String,
    pub variants: Vec<WordVariant>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct WordVariant {
    pub realized_ipa: String,
    pub count: u32,
    /// How many analyses it is in.
    pub analyses: u32,
    pub dict_ipa: String,
}
