//! The texts that explain the labels and the figures. The web interface and the Android client show
//! them as they are and keep no copies, so they live here only.

mod lexical;
mod measures;
mod phenomena;

use std::cmp::Reverse;

use indexmap::IndexMap;
use pt_domain::{Family, LinkType, Phenomenon, Phone, analysis::UnitType};
use serde::Serialize;

pub use lexical::{lexical_advice, lexical_forms};
pub use measures::{Measure, Norm};
pub use phenomena::{READING_ORDER, advice, description, label};

/// Learn it to hear it, or to say it too? What native speakers do is not always what a learner
/// should produce.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Advice {
    pub practice: Practice,
    pub register: Register,
    pub why: &'static str,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Practice {
    /// Safe and worth imitating.
    Produce,
    /// Learn to recognize it, do not imitate it.
    Understand,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Register {
    /// Every speaker, nearly every register.
    Universal,
    /// Common, but in relaxed or fast speech.
    Casual,
    /// Regional or social (AAVE, Southern, British).
    Marked,
}

impl Practice {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Produce => "produce",
            Self::Understand => "recognize only",
        }
    }
}

impl Register {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Universal => "universal",
            Self::Casual => "casual",
            Self::Marked => "marked",
        }
    }
}

pub const fn family_label(family: Family) -> &'static str {
    match family {
        Family::Reduction => "Reduction",
        Family::Td => "t/d processes",
        Family::Assimilation => "Assimilation",
        Family::Boundary => "Word boundary",
    }
}

pub const fn link_label(link: LinkType) -> &'static str {
    match link {
        LinkType::Consonant => "consonant",
        LinkType::R => "linking r",
        LinkType::GlideW => "w glide",
        LinkType::GlideJ => "j glide",
    }
}

pub const fn unit_label(unit: UnitType) -> &'static str {
    match unit {
        UnitType::Statement => "statement",
        UnitType::YesNoQuestion => "yes/no question",
        UnitType::WhQuestion => "wh-question",
        UnitType::Exclamation => "exclamation",
        UnitType::Incomplete => "unfinished",
    }
}

/// The part of `GET /api/reference` that comes from the rules and the metrics.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Taxonomy {
    pub families: Vec<FamilyEntry>,
    pub family_of: IndexMap<Phenomenon, Family>,
    pub labels: IndexMap<Phenomenon, &'static str>,
    pub descriptions: IndexMap<Phenomenon, &'static str>,
    pub practice: IndexMap<Phenomenon, Advice>,
    /// Per reduced form (gonna).
    pub lexical_practice: IndexMap<&'static str, Advice>,
    pub link_types: [LinkType; 4],
    /// IPA symbols of more than one character, longest first: without them a client would split
    /// "aɪ" in two.
    pub ipa_tokens: Vec<&'static str>,
    pub metrics_reference: IndexMap<Measure, Norm>,
    pub metric_labels: IndexMap<Measure, &'static str>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FamilyEntry {
    pub key: Family,
    pub label: &'static str,
    pub members: Vec<Phenomenon>,
    pub member_labels: Vec<&'static str>,
}

pub fn taxonomy() -> Taxonomy {
    let families = [
        Family::Reduction,
        Family::Td,
        Family::Assimilation,
        Family::Boundary,
    ];
    let families: Vec<_> = families.into_iter().map(family_entry).collect();
    let family_of = families
        .iter()
        .flat_map(|family| family.members.iter().map(|&member| (member, family.key)))
        .collect();
    let mut ipa_tokens: Vec<_> = Phone::ALL
        .iter()
        .map(|phone| phone.symbol())
        .filter(|symbol| symbol.chars().count() > 1)
        .collect();
    ipa_tokens.sort_by_key(|symbol| (Reverse(symbol.chars().count()), *symbol));
    Taxonomy {
        families,
        family_of,
        labels: by_phenomenon(label),
        descriptions: by_phenomenon(description),
        practice: by_phenomenon(advice),
        lexical_practice: lexical_forms().collect(),
        link_types: [
            LinkType::Consonant,
            LinkType::R,
            LinkType::GlideW,
            LinkType::GlideJ,
        ],
        ipa_tokens,
        metrics_reference: Measure::ALL
            .into_iter()
            .filter_map(|measure| Some((measure, measure.norm()?)))
            .collect(),
        metric_labels: Measure::ALL
            .map(|measure| (measure, measure.label()))
            .into(),
    }
}

fn family_entry(family: Family) -> FamilyEntry {
    let members: Vec<_> = READING_ORDER
        .into_iter()
        .filter(|phenomenon| phenomenon.family() == Some(family))
        .collect();
    FamilyEntry {
        key: family,
        label: family_label(family),
        member_labels: members.iter().map(|&member| label(member)).collect(),
        members,
    }
}

fn by_phenomenon<T>(text: impl Fn(Phenomenon) -> T) -> IndexMap<Phenomenon, T> {
    READING_ORDER
        .into_iter()
        .map(|phenomenon| (phenomenon, text(phenomenon)))
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::Value;

    use super::*;

    /// What the previous application served, as the Android client ships it for offline use.
    const SNAPSHOT: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../android/core/content/src/main/assets/reference/reference.json"
    );

    #[test]
    fn the_texts_are_the_ones_the_clients_ship() {
        let snapshot: Value =
            serde_json::from_str(&std::fs::read_to_string(SNAPSHOT).unwrap()).unwrap();
        let taxonomy = serde_json::to_value(taxonomy()).unwrap();
        for (key, value) in taxonomy.as_object().unwrap() {
            // As text, because the order of the entries counts too.
            assert_eq!(value.to_string(), snapshot[key].to_string(), "{key}");
        }
    }

    #[test]
    fn every_phenomenon_is_explained_once() {
        let mut listed = READING_ORDER;
        listed.sort_unstable();
        assert_eq!(listed, Phenomenon::ALL);
    }

    #[test]
    fn a_norm_is_a_range() {
        for measure in Measure::ALL {
            if let Some(Norm { low, high, .. }) = measure.norm() {
                assert!(high.is_none_or(|high| high >= low), "{measure:?}");
            }
        }
    }
}
