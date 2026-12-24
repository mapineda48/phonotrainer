//! What it costs to say one phone instead of another.
//!
//! Panphon's distance alone gets the order of the pairs that matter wrong (t and ɾ come out
//! further apart than p and s, and t and ʔ further still), so the shifts native speakers make have
//! a fixed low cost and panphon covers everything else.

use pt_domain::Phone;

use super::panphon::{EIGHTHS, FIRST_ELEMENTS};
use crate::symbol::Symbol;

/// Leaving a phone out, or adding one.
pub const GAP_COST: f64 = 0.7;

/// Vowel against consonant, and the ceiling between consonants.
const MAX_COST: f64 = 1.5;
/// Vowels drift a lot in fast speech, so no pair of them is prohibitive.
const MAX_VOWEL_COST: f64 = 0.9;
const MIN_CONSONANT_COST: f64 = 0.15;
/// Phones apart only in a detail panphon has no feature for: a release, a syllabic mark.
const DETAIL_COST: f64 = 0.05;
/// Different phones between which panphon sees no difference, or knows nothing about.
const UNKNOWN_COST: f64 = 1.0;
/// Brings panphon's distances to the scale of the other costs.
const PANPHON_SCALE: f64 = 3.0;

/// Shifts attested in native connected speech, in either direction.
const NATIVE_SHIFTS: &[(Phone, Phone, f64)] = {
    use Phone::*;
    &[
        (T, Flap, 0.25),
        (D, Flap, 0.25),
        (Flap, NasalFlap, 0.15),
        (T, GlottalStop, 0.30),
        (D, GlottalStop, 0.35),
        (H, GlottalStop, 0.45),
        (Dh, D, 0.30),
        (Th, T, 0.30),
        (T, Ch, 0.40),
        (D, Jh, 0.40),
        (S, Sh, 0.30),
        (Z, Zh, 0.30),
        (N, Ng, 0.35),
        (N, M, 0.40),
        (N, NasalFlap, 0.25),
        (T, NasalFlap, 0.30),
        (D, NasalFlap, 0.30),
        (R, RhoticSchwa, 0.45),
        // Panphon sees ɜ and ə as the same segment and would leave this reduction at
        // UNKNOWN_COST.
        (RhoticEr, RhoticSchwa, 0.15),
        (RhoticEr, Schwa, 0.25),
        // The ways natives say "your" and "sure" (yor, yer).
        (OoR, AwLongR, 0.25),
        (OoR, OLongR, 0.25),
        (OoR, RhoticSchwa, 0.35),
        (OoR, Schwa, 0.40),
    ]
};

const INVENTORY: usize = Phone::ALL.len();
const SIZE: usize = INVENTORY + FIRST_ELEMENTS.len();

/// Indexed like [`EIGHTHS`]: the phones in the order of the enum, then [`FIRST_ELEMENTS`].
static COSTS: [[f64; SIZE]; SIZE] = table();

const fn table() -> [[f64; SIZE]; SIZE] {
    let mut costs = [[0.0; SIZE]; SIZE];
    let mut a = 0;
    while a < SIZE {
        let mut b = 0;
        while b < a {
            let cost = cost(a, b);
            costs[a][b] = cost;
            costs[b][a] = cost;
            b += 1;
        }
        a += 1;
    }
    costs
}

const fn cost(a: usize, b: usize) -> f64 {
    // The pair as it is comes first: folding would lose (ɹ, ɚ) or (ʊɹ, ɚ).
    if let Some(cost) = native_shift(a, b) {
        return cost;
    }
    let (folded_a, folded_b) = (fold(a), fold(b));
    if folded_a == folded_b {
        return DETAIL_COST;
    }
    if let Some(cost) = native_shift(folded_a, folded_b) {
        return cost;
    }
    let vowels = is_vowel(a);
    if vowels != is_vowel(b) {
        return MAX_COST;
    }
    if EIGHTHS[a][b] == 0 {
        return UNKNOWN_COST;
    }
    let cost = EIGHTHS[a][b] as f64 / 8.0 / PANPHON_SCALE;
    if vowels {
        cost.min(MAX_VOWEL_COST)
    } else {
        cost.max(MIN_CONSONANT_COST).min(MAX_COST)
    }
}

const fn native_shift(a: usize, b: usize) -> Option<f64> {
    let mut i = 0;
    while i < NATIVE_SHIFTS.len() {
        let (x, y, cost) = NATIVE_SHIFTS[i];
        let (x, y) = (x as usize, y as usize);
        if (a == x && b == y) || (a == y && b == x) {
            return Some(cost);
        }
        i += 1;
    }
    None
}

const fn is_vowel(index: usize) -> bool {
    index >= INVENTORY || Phone::ALL[index].is_vowel()
}

/// The phone that stands for `index` where panphon cannot tell them apart.
const fn fold(index: usize) -> usize {
    if index >= INVENTORY {
        return index;
    }
    let phone = Phone::ALL[index];
    let folded = match phone {
        Phone::RhoticSchwa | Phone::NearOpenSchwa => Phone::Schwa,
        Phone::RhoticEr => Phone::Er,
        Phone::HighSchwa => Phone::Ih,
        Phone::AiRhoticSchwa => Phone::AiSchwa,
        Phone::OLongR => Phone::AwLongR,
        Phone::SyllabicM => Phone::M,
        Phone::SyllabicN => Phone::N,
        Phone::SyllabicL => Phone::L,
        Phone::SyllabicNg => Phone::Ng,
        _ => match phone.released() {
            Some(released) => released,
            None => phone,
        },
    };
    folded as usize
}

/// Cost of hearing one of the two phones where the other was expected. Symmetric.
pub fn phone_cost(a: Phone, b: Phone) -> f64 {
    COSTS[a as usize][b as usize]
}

/// Cost between the vowel a diphthong starts with and `phone`; `None` when `diphthong` is not one.
pub(crate) fn first_element_cost(diphthong: Phone, phone: Phone) -> Option<f64> {
    let first = match diphthong {
        Phone::Ai | Phone::Au => first_element("a")?,
        Phone::Ei => first_element("e")?,
        Phone::Ou => first_element("o")?,
        Phone::Oi => Phone::Aw as usize,
        _ => return None,
    };
    Some(COSTS[first][phone as usize])
}

fn first_element(symbol: &str) -> Option<usize> {
    let position = FIRST_ELEMENTS.iter().position(|&known| known == symbol)?;
    Some(INVENTORY + position)
}

/// [`phone_cost`] for the symbols of a document. Panphon was not asked about most symbols outside
/// the inventory: those cost [`UNKNOWN_COST`].
pub(crate) fn symbol_cost(a: Symbol<'_>, b: Symbol<'_>) -> f64 {
    if a == b {
        return 0.0;
    }
    match (index(a), index(b)) {
        (Some(a), Some(b)) => COSTS[a][b],
        _ if a.is_vowel() != b.is_vowel() => MAX_COST,
        _ => UNKNOWN_COST,
    }
}

fn index(symbol: Symbol<'_>) -> Option<usize> {
    match symbol {
        Symbol::Phone(phone) => Some(phone as usize),
        Symbol::Other(text) => first_element(text),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_costs_keep_the_order_the_rules_need() {
        use Phone::*;
        // Native shifts, well below leaving a phone out.
        for (canonical, realized) in [(Uh, Schwa), (Dh, D), (Th, T), (T, Flap), (T, GlottalStop)] {
            assert!(phone_cost(canonical, realized) < GAP_COST);
        }
        assert!(phone_cost(P, S) > phone_cost(T, Flap));
        // Far apart: better a deletion and an insertion.
        assert!(phone_cost(K, M) > 2.0 * GAP_COST - 0.01);
        assert!(phone_cost(Ae, K) > GAP_COST);
    }

    #[test]
    fn a_shift_holds_for_the_unreleased_stop_too() {
        assert_eq!(phone_cost(Phone::T, Phone::UnreleasedT), DETAIL_COST);
        assert_eq!(
            phone_cost(Phone::UnreleasedT, Phone::GlottalStop),
            phone_cost(Phone::T, Phone::GlottalStop)
        );
    }

    #[test]
    fn panphon_sees_folded_phones_as_one() {
        for a in 0..INVENTORY {
            assert_eq!(EIGHTHS[a], EIGHTHS[fold(a)], "{}", Phone::ALL[a]);
        }
    }

    #[test]
    fn symbols_outside_the_inventory_still_have_a_cost() {
        let flat_a = Symbol::Other("a");
        assert_eq!(symbol_cost(flat_a, flat_a), 0.0);
        assert!(symbol_cost(flat_a, Symbol::Phone(Phone::Ae)) < 0.4);
        assert_eq!(symbol_cost(Symbol::Other("ɨ"), Phone::Ih.into()), 1.0);
        assert_eq!(symbol_cost(Symbol::Other("ɨ"), Phone::K.into()), 1.5);
    }
}
