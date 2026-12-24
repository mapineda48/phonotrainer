//! The connected-speech phenomena an analysis can label.

use std::{cmp::Ordering, fmt};

use serde::{Deserialize, Serialize};

/// Generation of the labeling rules, recorded in every analysis. Raise it when a rule changes
/// what it labels: figures made by different generations are not comparable.
pub const RULES_VERSION: u32 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Phenomenon {
    ContractionLex,
    ElisionSyllable,
    Flapping,
    FunctionElision,
    Glottalization,
    HDropping,
    Linking,
    Monophthongization,
    NtReduction,
    Palatalization,
    PlaceAssimilation,
    TDeletion,
    TUnreleased,
    ThStopping,
    VowelReduction,
    WordElision,
}

/// The four groups the interface colors.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum Family {
    Reduction,
    Td,
    Assimilation,
    Boundary,
}

impl Phenomenon {
    pub const ALL: &'static [Phenomenon] = &[
        Self::ContractionLex,
        Self::ElisionSyllable,
        Self::Flapping,
        Self::FunctionElision,
        Self::Glottalization,
        Self::HDropping,
        Self::Linking,
        Self::Monophthongization,
        Self::NtReduction,
        Self::Palatalization,
        Self::PlaceAssimilation,
        Self::TDeletion,
        Self::TUnreleased,
        Self::ThStopping,
        Self::VowelReduction,
        Self::WordElision,
    ];

    /// The label written in `analysis.json`.
    pub const fn key(self) -> &'static str {
        match self {
            Self::ContractionLex => "contraction_lex",
            Self::ElisionSyllable => "elision_syllable",
            Self::Flapping => "flapping",
            Self::FunctionElision => "function_elision",
            Self::Glottalization => "glottalization",
            Self::HDropping => "h_dropping",
            Self::Linking => "linking",
            Self::Monophthongization => "monophthongization",
            Self::NtReduction => "nt_reduction",
            Self::Palatalization => "palatalization",
            Self::PlaceAssimilation => "place_assimilation",
            Self::TDeletion => "t_deletion",
            Self::TUnreleased => "t_unreleased",
            Self::ThStopping => "th_stopping",
            Self::VowelReduction => "vowel_reduction",
            Self::WordElision => "word_elision",
        }
    }

    /// `None` for a lexical contraction and an elided word, which carry no family color.
    pub const fn family(self) -> Option<Family> {
        Some(match self {
            Self::VowelReduction
            | Self::Monophthongization
            | Self::ElisionSyllable
            | Self::FunctionElision => Family::Reduction,
            Self::Flapping
            | Self::TDeletion
            | Self::TUnreleased
            | Self::Glottalization
            | Self::NtReduction => Family::Td,
            Self::ThStopping | Self::Palatalization | Self::PlaceAssimilation => {
                Family::Assimilation
            }
            Self::Linking | Self::HDropping => Family::Boundary,
            Self::ContractionLex | Self::WordElision => return None,
        })
    }
}

/// Labels are listed in the order of their keys, so a sorted set writes them as documents do.
impl Ord for Phenomenon {
    fn cmp(&self, other: &Self) -> Ordering {
        self.key().cmp(other.key())
    }
}

impl PartialOrd for Phenomenon {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Phenomenon {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.key())
    }
}

/// How a word links onto the next one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum LinkType {
    Consonant,
    R,
    GlideW,
    GlideJ,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_key_is_what_serde_writes() {
        for &phenomenon in Phenomenon::ALL {
            let json = serde_json::to_string(&phenomenon).unwrap();
            assert_eq!(json, format!("\"{}\"", phenomenon.key()));
        }
    }

    #[test]
    fn phenomena_sort_by_key() {
        assert!(Phenomenon::ALL.is_sorted_by_key(|p| p.key()));
        assert!(Phenomenon::ALL.is_sorted());
    }
}
