//! What each metric measures, and the figure the literature reports for it.

use serde::Serialize;

/// The figures of [`pt_domain::analysis::Metrics`] a learner reads, under the same names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Measure {
    Deviate,
    SegmentLoss,
    SyllableLoss,
    SchwaShare,
    FunctionWords,
    WeakForms,
    Flapping,
    GlottalBeforeSyllabicN,
    GlottalPrevocalic,
}

/// A rate measured over spontaneous American English. A scripted or animated clip is not expected
/// to match it: the point is to put its number next to the norm of conversation.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Norm {
    pub low: f64,
    /// `None`: anything above `low`. The same as `low`: a single value.
    pub high: Option<f64>,
    pub display: &'static str,
    /// Short form of the source, for tables.
    pub cite: &'static str,
    pub source: &'static str,
    pub note: &'static str,
}

impl Measure {
    /// In reading order: the scale of reduction first, then what can only happen in a given
    /// context.
    pub const ALL: [Self; 9] = [
        Self::Deviate,
        Self::SegmentLoss,
        Self::SyllableLoss,
        Self::SchwaShare,
        Self::FunctionWords,
        Self::WeakForms,
        Self::Flapping,
        Self::GlottalBeforeSyllabicN,
        Self::GlottalPrevocalic,
    ];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Deviate => "words that differ from the citation form",
            Self::SegmentLoss => "words that lose a whole segment",
            Self::SyllableLoss => "words that lose a syllable",
            Self::SchwaShare => "reduced vowels (schwa) among all vowels",
            Self::FunctionWords => "function words among all words",
            Self::WeakForms => "function words in their weak form",
            Self::Flapping => "t/d flapped where flapping can happen",
            Self::GlottalBeforeSyllabicN => "glottal t before a syllabic n (button)",
            Self::GlottalPrevocalic => "final t before a vowel as a glottal stop",
        }
    }

    /// `None` where the literature gives no figure.
    pub const fn norm(self) -> Option<Norm> {
        Some(match self {
            Self::Deviate => Norm {
                low: 60.0,
                high: None,
                display: "> 60 %",
                cite: "Johnson 2004",
                source: "Johnson 2004, Massive reduction in conversational American English \
                    (ViC/Buckeye, ~88,000 words)",
                note: "words that depart from their citation form in at least one segment",
            },
            Self::SegmentLoss => Norm {
                low: 25.0,
                high: Some(25.0),
                display: "≈ 25 %",
                cite: "Johnson 2004",
                source: "Johnson 2004 (ViC/Buckeye)",
                note: "words that lose at least one whole segment",
            },
            Self::SyllableLoss => Norm {
                low: 5.9,
                high: Some(5.9),
                display: "≈ 5.9 %",
                cite: "Johnson 2004",
                source: "Johnson 2004 (ViC/Buckeye)",
                note: "words that lose at least one syllable: about one word in 20",
            },
            Self::SchwaShare => Norm {
                low: 20.0,
                high: Some(25.0),
                display: "20–25 %",
                cite: "pedagogical estimates",
                source: "pedagogical estimates quoted in the report (practiceme.app: ~1 in 5 vowels; \
                    learnenglishsounds.com: ~25 % of syllables in connected speech)",
                note: "schwa is the most frequent vowel of spoken English",
            },
            Self::FunctionWords => Norm {
                low: 56.0,
                high: Some(56.0),
                display: "≈ 56 %",
                cite: "Johnson 2004",
                source: "Johnson 2004 (ViC: ~49,000 function vs ~38,500 content words)",
                note: "about half of what is heard is a function word, reduced by default",
            },
            Self::Flapping => Norm {
                low: 74.8,
                high: Some(81.6),
                display: "74.8–81.6 %",
                cite: "Patterson & Connine 2001",
                source: "Patterson & Connine 2001, Phonetica 58:254–275 (Switchboard: Northern 74.8 \
                    %, North Midland 81.6 %); 99 % in read speech (Zue & Laferriere 1979)",
                note: "flapped /t, d/ in the flapping context (after a vowel or /r/, before an \
                  unstressed vowel)",
            },
            Self::GlottalPrevocalic => Norm {
                low: 24.0,
                high: Some(24.0),
                display: "≈ 24 %",
                cite: "Eddington & Channer 2010",
                source: "Eddington & Channer 2010, American Speech 85.3:338–351 (Santa Barbara \
                    Corpus: 262 of 1,101 word-final prevocalic /t/)",
                note: "word-final /t/ before a vowel realized as a glottal stop; higher in young \
                  Western speakers",
            },
            Self::WeakForms | Self::GlottalBeforeSyllabicN => return None,
        })
    }
}
