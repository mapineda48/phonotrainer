//! What was said against what was expected: phones shared out among the words of a segment, then a
//! Needleman-Wunsch alignment within each word.

mod cost;
mod panphon;

use pt_domain::{TimedPhone, num::round_to};

pub use cost::{GAP_COST, phone_cost};
pub(crate) use cost::{first_element_cost, symbol_cost};

use crate::{sum::sum, symbol::Symbol};

/// A phone further than this from every word belongs to none.
const MAX_ORPHAN_GAP: f64 = 0.12;

/// One step from the expected phones to the ones that were said, as positions in both lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Op {
    Match { canonical: usize, realized: usize },
    Substitute { canonical: usize, realized: usize },
    Insert { realized: usize },
    Delete { canonical: usize },
}

impl Op {
    /// Position of the expected phone; `None` for an insertion.
    pub fn canonical(self) -> Option<usize> {
        match self {
            Self::Match { canonical, .. }
            | Self::Substitute { canonical, .. }
            | Self::Delete { canonical } => Some(canonical),
            Self::Insert { .. } => None,
        }
    }

    /// Position of the phone that was said; `None` for a deletion.
    pub fn realized(self) -> Option<usize> {
        match self {
            Self::Match { realized, .. }
            | Self::Substitute { realized, .. }
            | Self::Insert { realized } => Some(realized),
            Self::Delete { .. } => None,
        }
    }

    /// Rounded to three decimals, as the document's divergence adds it up.
    pub fn cost(self, canonical: &[TimedPhone], realized: &[TimedPhone]) -> f64 {
        match self {
            Self::Match { .. } => 0.0,
            Self::Substitute {
                canonical: c,
                realized: r,
            } => round_to(phone_cost(canonical[c].phone, realized[r].phone), 3),
            Self::Insert { .. } | Self::Delete { .. } => GAP_COST,
        }
    }
}

/// Align the phones of one word. Operations come in temporal order, and every phone of either
/// list is in exactly one of them.
pub fn align(canonical: &[TimedPhone], realized: &[TimedPhone]) -> Vec<Op> {
    align_by(canonical.len(), realized.len(), |c, r| {
        phone_cost(canonical[c].phone, realized[r].phone)
    })
}

/// [`align`] for the phones of a document.
pub(crate) fn align_symbols(canonical: &[Symbol<'_>], realized: &[Symbol<'_>]) -> Vec<Op> {
    align_by(canonical.len(), realized.len(), |c, r| {
        symbol_cost(canonical[c], realized[r])
    })
}

/// How far a word is from its citation form, per expected phone: the document's `diff_cost`.
pub fn divergence(ops: &[Op], canonical: &[TimedPhone], realized: &[TimedPhone]) -> f64 {
    let total = sum(ops.iter().map(|op| op.cost(canonical, realized)));
    round_to(total / canonical.len().max(1) as f64, 3)
}

/// `cost(c, r)` is zero for equal phones only.
fn align_by(canonical: usize, realized: usize, cost: impl Fn(usize, usize) -> f64) -> Vec<Op> {
    // best[r][c]: cost of aligning the first r realized phones with the first c canonical ones.
    let mut best = vec![vec![0.0_f64; canonical + 1]; realized + 1];
    for (r, row) in best.iter_mut().enumerate() {
        row[0] = r as f64 * GAP_COST;
    }
    for (c, cell) in best[0].iter_mut().enumerate() {
        *cell = c as f64 * GAP_COST;
    }
    for r in 1..=realized {
        for c in 1..=canonical {
            best[r][c] = (best[r - 1][c - 1] + cost(c - 1, r - 1))
                .min(best[r][c - 1] + GAP_COST)
                .min(best[r - 1][c] + GAP_COST);
        }
    }

    let mut ops = Vec::with_capacity(canonical.max(realized));
    let (mut c, mut r) = (canonical, realized);
    while c > 0 || r > 0 {
        // Between equal costs: a substitution, then a deletion, then an insertion.
        let pair_cost = (c > 0 && r > 0).then(|| cost(c - 1, r - 1));
        if let Some(cost) = pair_cost
            && best[r][c] == best[r - 1][c - 1] + cost
        {
            c -= 1;
            r -= 1;
            let (canonical, realized) = (c, r);
            ops.push(if cost == 0.0 {
                Op::Match {
                    canonical,
                    realized,
                }
            } else {
                Op::Substitute {
                    canonical,
                    realized,
                }
            });
        } else if r == 0 || (c > 0 && best[r][c] == best[r][c - 1] + GAP_COST) {
            c -= 1;
            ops.push(Op::Delete { canonical: c });
        } else {
            r -= 1;
            ops.push(Op::Insert { realized: r });
        }
    }
    ops.reverse();
    ops
}

/// Share the phones of a segment out among its words, given as `(start, end)`.
///
/// A phone belongs to the first word that holds its midpoint. One that falls between words goes to
/// the closest, unless even that is too far: then it is noise and belongs to none.
pub fn assign_to_words(phones: &[TimedPhone], words: &[(f64, f64)]) -> Vec<Vec<TimedPhone>> {
    let mut assigned = vec![Vec::new(); words.len()];
    for phone in phones {
        let mid = phone.midpoint();
        let word = words
            .iter()
            .position(|&(start, end)| start <= mid && mid <= end)
            .or_else(|| closest(mid, words));
        if let Some(word) = word {
            assigned[word].push(*phone);
        }
    }
    assigned
}

fn closest(time: f64, words: &[(f64, f64)]) -> Option<usize> {
    let distances = words
        .iter()
        .map(|&(start, end)| (start - time).max(time - end).max(0.0));
    let (word, distance) = distances
        .enumerate()
        .min_by(|(_, a), (_, b)| a.total_cmp(b))?;
    (distance <= MAX_ORPHAN_GAP).then_some(word)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::phones;

    fn ops(canonical: &str, realized: &str) -> Vec<Op> {
        align(&phones(canonical), &phones(realized))
    }

    fn matched(position: usize) -> Op {
        Op::Match {
            canonical: position,
            realized: position,
        }
    }

    fn substituted(position: usize) -> Op {
        Op::Substitute {
            canonical: position,
            realized: position,
        }
    }

    #[test]
    fn identical_phones_only_match() {
        assert_eq!(ops("d ʌ z", "d ʌ z"), [matched(0), matched(1), matched(2)]);
    }

    #[test]
    fn a_reduced_vowel_is_a_substitution() {
        assert_eq!(
            ops("d ʌ z", "d ə z"),
            [matched(0), substituted(1), matched(2)]
        );
    }

    #[test]
    fn an_elided_final_t_is_a_deletion() {
        assert_eq!(
            ops("ð æ t", "ð æ"),
            [matched(0), matched(1), Op::Delete { canonical: 2 }]
        );
    }

    #[test]
    fn an_extra_phone_is_an_insertion() {
        assert_eq!(
            ops("ð ə", "ð ə ʔ"),
            [matched(0), matched(1), Op::Insert { realized: 2 }]
        );
    }

    #[test]
    fn flaps_and_glottal_stops_take_the_place_of_the_t() {
        assert_eq!(ops("w ɔ t ɚ", "w ɔ ɾ ɚ")[2], substituted(2));
        assert_eq!(ops("b ʌ t n̩", "b ʌ ʔ n̩")[2], substituted(2));
    }

    #[test]
    fn either_side_may_be_empty() {
        assert_eq!(ops("", ""), []);
        assert_eq!(ops("t", ""), [Op::Delete { canonical: 0 }]);
        assert_eq!(ops("", "ə"), [Op::Insert { realized: 0 }]);
    }

    #[test]
    fn divergence_is_per_expected_phone() {
        let (canonical, realized) = (phones("ð æ t"), phones("d æ"));
        let ops = align(&canonical, &realized);
        assert_eq!(divergence(&ops, &canonical, &realized), 0.333);
        assert_eq!(
            divergence(&[Op::Insert { realized: 0 }], &[], &realized),
            0.7
        );
    }

    #[test]
    fn phones_go_to_the_word_that_holds_them_or_to_the_closest() {
        let words = [(0.0, 0.30), (0.35, 0.60)];
        let phone = |start: f64, end: f64| TimedPhone {
            start,
            end,
            ..phones("s")[0]
        };
        let inside = [phone(0.02, 0.10), phone(0.10, 0.18), phone(0.36, 0.46)];
        let in_the_gap = phone(0.31, 0.33);
        let far_away = phone(0.80, 0.82);

        let heard = [&inside[..], &[in_the_gap, far_away]].concat();
        let assigned = assign_to_words(&heard, &words);
        assert_eq!(assigned[0], [inside[0], inside[1], in_the_gap]);
        assert_eq!(assigned[1], [inside[2]]);
        assert!(assign_to_words(&heard, &[]).is_empty());
    }
}
