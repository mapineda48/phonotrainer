//! The analysis document: `analysis.json`.
//!
//! Its shape is a contract. The web interface, the Android client and every analysis made by
//! earlier versions share it, so fields are only ever added, and a field that older documents
//! lack has a default. Phones are text here because older documents hold symbols outside
//! [`crate::phone::Phone`]; code that computes on them parses them first.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

use crate::phenomenon::{LinkType, Phenomenon};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Analysis {
    pub meta: Meta,
    pub segments: Vec<Segment>,
    pub summary: Summary,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Meta {
    /// File name of the media, never its path.
    pub source: String,
    pub duration: f64,
    pub language: String,
    pub phonotrainer_version: String,
    /// `None` in the oldest documents, whose labels came from the first rules.
    #[serde(default)]
    pub rules_version: Option<u32>,
    /// `None` in the oldest documents, all made with the espeak engine.
    #[serde(default)]
    pub phone_engine: Option<String>,
    pub models: Models,
    /// Documents older than the field were made with it.
    #[serde(default = "yes")]
    pub attraction: bool,
    #[serde(default)]
    pub dialogue_separation: Option<DialogueSeparation>,
    #[serde(default)]
    pub form_scoring: Option<FormScoring>,
    #[serde(default)]
    pub phone_cleanup: PhoneCleanup,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Models {
    pub asr: String,
    pub phones: String,
    pub alignment: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct DialogueSeparation {
    pub applied: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    /// File name of the dialogue track, next to the document.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seconds: Option<f64>,
    /// Why the analysis fell back to the original mix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Thresholds of the strong/weak form scoring (espeak engine only).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct FormScoring {
    pub weak_margin: f64,
    pub h_drop_margin: f64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct PhoneCleanup {
    pub normalized_phones: u32,
    pub attracted_phones: u32,
}

/// A phrase, as the transcriber cut it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Segment {
    pub start: f64,
    pub end: f64,
    pub text: String,
    pub f0_stats: F0Stats,
    /// Time in seconds and F0 in hertz every 10 ms, unvoiced gaps interpolated.
    pub f0_track: Vec<(f64, f64)>,
    pub emphasis_word_idx: Option<usize>,
    /// Parallel to `words`, 0 to 1.
    #[serde(default)]
    pub prominence: Vec<f64>,
    /// Parallel to `words`.
    #[serde(default)]
    pub word_classes: Vec<WordClass>,
    #[serde(default)]
    pub intonation_units: Vec<IntonationUnit>,
    #[serde(default)]
    pub rhythm: Option<Rhythm>,
    pub words: Vec<Word>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum WordClass {
    Content,
    Function,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Contour {
    Rising,
    Falling,
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct F0Stats {
    pub mean: Option<f64>,
    pub range: Option<f64>,
    pub final_contour: Contour,
    /// Semitones, comparable between voices.
    #[serde(default)]
    pub range_st: Option<f64>,
    /// Semitones per second.
    #[serde(default)]
    pub final_slope_st: Option<f64>,
    #[serde(default)]
    pub f0_floor: Option<f64>,
    #[serde(default)]
    pub f0_ceiling: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum UnitType {
    Statement,
    YesNoQuestion,
    WhQuestion,
    Exclamation,
    /// The segment ends mid-sentence, so no contour is expected of it.
    Incomplete,
}

/// A sentence-sized stretch of a segment.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct IntonationUnit {
    pub start: f64,
    pub end: f64,
    /// First and last word index within the segment, inclusive.
    pub words: (usize, usize),
    pub text: String,
    #[serde(rename = "type")]
    pub kind: UnitType,
    pub final_contour: Contour,
    pub final_slope_st: Option<f64>,
    pub expected_contour: Option<Contour>,
    pub matches_expected: Option<bool>,
    pub uptalk: bool,
}

/// Rhythm from the spacing of syllable nuclei. Approximate by construction: the recognizer
/// gives phone peaks, not durations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Rhythm {
    pub npvi: f64,
    pub varco: Option<f64>,
    pub n_intervals: u32,
    pub n_pairs: u32,
    pub mean_ms: f64,
    pub sd_ms: f64,
    pub approximate: bool,
    pub method: String,
}

/// A phone in time, written as `[symbol, start, end]`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct AlignedPhone(pub String, pub f64, pub f64);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Word {
    pub word: String,
    pub start: f64,
    pub end: f64,
    pub canonical_ipa: String,
    pub canonical_aligned: Vec<AlignedPhone>,
    pub realized_ipa: String,
    pub realized_aligned: Vec<AlignedPhone>,
    /// What the recognizer wrote before cleanup; empty when nothing changed.
    #[serde(default)]
    pub realized_raw_ipa: String,
    #[serde(default)]
    pub attracted_count: u32,
    pub diff_cost: f64,
    pub dict_ipa: String,
    #[serde(default)]
    pub oov: bool,
    /// How a numeral was said (9.30 → nine thirty).
    #[serde(default)]
    pub canonical_text: Option<String>,
    /// Nothing to compare against: no labels, and out of every metric.
    #[serde(default)]
    pub no_canonical: bool,
    pub phenomena: Vec<Phenomenon>,
    #[serde(default)]
    pub low_confidence: bool,
    #[serde(default)]
    pub boundary_link_next: bool,
    #[serde(default)]
    pub boundary_link_type: Option<LinkType>,
    /// The reduced form that was spoken (wanna) and the full form behind it (want to).
    #[serde(default)]
    pub lexical_form: Option<String>,
    #[serde(default)]
    pub lexical_expansion: Option<String>,
    #[serde(default)]
    pub alignment_fallback: bool,
    /// Strong/weak scoring, which only the espeak engine did.
    #[serde(default)]
    pub form: Option<WordForm>,
    /// Those of `phenomena` that come from the scoring and not from the phones heard.
    #[serde(default)]
    pub variant_labels: Vec<Phenomenon>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct WordForm {
    pub ipa: String,
    pub strong_ipa: String,
    pub weak: bool,
    pub weak_margin: Option<f64>,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub scores: IndexMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h_dropped: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h_drop_margin: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Summary {
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub phenomena_counts: IndexMap<Phenomenon, u32>,
    #[serde(default)]
    pub metrics: Option<Metrics>,
}

/// `count` out of `of`; `pct` is `None` when there was nothing to count.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Ratio {
    pub count: u32,
    pub of: u32,
    pub pct: Option<f64>,
}

/// How reduced the speech is.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Metrics {
    pub version: u32,
    pub engine: Option<String>,
    #[serde(default)]
    pub rules: Option<u32>,
    pub words: WordCounts,
    pub deviate: Ratio,
    pub segment_loss: Ratio,
    pub syllable_loss: Ratio,
    pub schwa_share: Ratio,
    pub function_words: Ratio,
    pub weak_forms: WeakForms,
    pub flapping: Ratio,
    pub glottal_before_syllabic_n: Ratio,
    pub glottal_prevocalic: Ratio,
    pub final_t_prevocalic: FinalTOutcomes,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub labels: IndexMap<Phenomenon, u32>,
    #[cfg_attr(feature = "typescript", ts(type = "Record<string, number>"))]
    pub labels_per_100_words: IndexMap<Phenomenon, f64>,
    #[serde(default)]
    pub rhythm: Option<Rhythm>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct WordCounts {
    pub total: u32,
    pub analyzed: u32,
    pub low_confidence: u32,
    #[serde(default)]
    pub no_canonical: u32,
    pub low_confidence_pct: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct WeakForms {
    pub greedy: Ratio,
    pub variant: Option<VariantRatio>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct VariantRatio {
    pub weak: u32,
    pub strong: u32,
    pub uncertain: u32,
    pub count: u32,
    pub of: u32,
    pub pct: Option<f64>,
}

/// What became of a word-final /t/ before a vowel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct FinalTOutcomes {
    pub released: u32,
    pub flap: u32,
    pub glottal: u32,
    pub unreleased: u32,
    pub other: u32,
    pub of: u32,
}

const fn yes() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_document_older_than_its_fields_is_read_as_it_was_made() {
        let json = r#"{"source": "a.mp4", "duration": 1.5, "language": "en",
            "phonotrainer_version": "0.1.0", "models": {"asr": "", "phones": "", "alignment": ""}}"#;
        let meta: Meta = serde_json::from_str(json).unwrap();
        assert!(meta.attraction);
        assert_eq!(meta.phone_engine, None);
    }
}
