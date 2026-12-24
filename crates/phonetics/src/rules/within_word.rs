//! Phenomena inside a word.

use std::collections::BTreeSet;

use pt_domain::{Phenomenon, Phone};

use super::{Word, is_t_or_d, nt_reduced};
use crate::{
    canonical::has_strong_citation,
    diff::first_element_cost,
    nuclei::{self, reduces_vowel},
};

/// How far a plain vowel may be from the start of a diphthong and still be that diphthong
/// flattened: a↔æ costs 0.17 and e↔ɪ 0.25, but a↔u 0.67 and o↔i 0.50.
const MAX_MONOPHTHONG_COST: f64 = 0.4;

pub(super) fn labels(word: &Word<'_>, hears_unreleased: bool) -> BTreeSet<Phenomenon> {
    let mut labels: BTreeSet<_> = (0..word.canonical.len())
        .filter_map(|k| match word.heard[k] {
            Some(heard) => changed_phone(word, k, heard, hears_unreleased),
            None => lost_phone(word, k, hears_unreleased),
        })
        .collect();
    if reduces_nt(word) {
        labels.insert(Phenomenon::NtReduction);
    }
    if loses_syllable(word) {
        labels.insert(Phenomenon::ElisionSyllable);
    }
    labels
}

/// The expected phone at `k` was heard as `heard`, which may be the same phone.
fn changed_phone(
    word: &Word<'_>,
    k: usize,
    heard: Phone,
    hears_unreleased: bool,
) -> Option<Phenomenon> {
    use Phone::{D, Dh, Flap, GlottalStop, NasalFlap, T, Th, UnreleasedD, UnreleasedT};

    let is_last = k + 1 == word.canonical.len();
    // An expected ɾ or ʔ is a /t/ or /d/ already changed, unless the dictionary has none: then it
    // is a sound of the word itself (uh-oh).
    let may_be_t_or_d = word.spoken.citation.is_none_or(|form| form.has_t_or_d);
    match (word.canonical[k], heard) {
        (Dh, D) | (Th, T) => Some(Phenomenon::ThStopping),
        (T | D, Flap | NasalFlap) => (!word.is_nt_stop(k)).then_some(Phenomenon::Flapping),
        (Flap | NasalFlap, Flap | NasalFlap) => may_be_t_or_d.then_some(Phenomenon::Flapping),
        // At the start of a word [ʔ] is the glottal onset of a neighboring vowel ("to [əʔ] eat"):
        // American English never glottalizes that /t/.
        (T | D, GlottalStop) => (k > 0).then_some(Phenomenon::Glottalization),
        (GlottalStop, GlottalStop) => {
            (k > 0 && may_be_t_or_d).then_some(Phenomenon::Glottalization)
        }
        // At the end of a word only: a closure before a nasal inside it (didn't [dɪd̚n̩t̚]) releases
        // through the nose.
        (T | D, UnreleasedT | UnreleasedD) => {
            (hears_unreleased && is_last).then_some(Phenomenon::TUnreleased)
        }
        (expected, heard) => changed_vowel(expected, heard, has_strong_citation(&word.clean)),
    }
}

fn changed_vowel(expected: Phone, heard: Phone, has_weak_form: bool) -> Option<Phenomenon> {
    if reduces_vowel(expected.into(), heard.into(), has_weak_form) {
        return Some(Phenomenon::VowelReduction);
    }
    // Not in a word with a weak form: a plain [e] for the article "a" is a clipped strong form,
    // not the regional /aɪ/ → [aː] this label teaches.
    let flattened = !has_weak_form
        && heard.is_full_vowel()
        && !heard.is_diphthong()
        && first_element_cost(expected, heard).is_some_and(|cost| cost <= MAX_MONOPHTHONG_COST);
    flattened.then_some(Phenomenon::Monophthongization)
}

/// Nothing was heard for the expected phone at `k`. Only a final /t/ or /d/ has a label of its own.
fn lost_phone(word: &Word<'_>, k: usize, hears_unreleased: bool) -> Option<Phenomenon> {
    let is_last = k + 1 == word.canonical.len();
    if !is_last || !is_t_or_d(word.canonical[k]) {
        return None;
    }
    let after_vowel = k > 0 && word.canonical[k - 1].is_vowel();
    Some(if after_vowel && !hears_unreleased {
        Phenomenon::TUnreleased
    } else {
        Phenomenon::TDeletion
    })
}

/// The /nt/ inside a word. The one at its end depends on the next word.
fn reduces_nt(word: &Word<'_>) -> bool {
    (1..word.canonical.len().saturating_sub(1)).any(|stop| {
        word.is_nt_stop(stop)
            && nt_reduced(word.heard[stop - 1], word.heard[stop])
            // Without the vowel after it ("contest?" [kɑːnt]), the alignment may as well have
            // paired this /t/ with the last one.
            && word.heard[stop + 1].is_some()
    })
}

/// A syllable less than the citation form, as long as there is something to show for it: an
/// expected vowel nobody said, or an aligned canonical that already lacks it.
fn loses_syllable(word: &Word<'_>) -> bool {
    let count = |phones: &[Phone]| nuclei::count(phones.iter().map(|&p| p.into())).total;
    let heard = count(&word.realized);
    let expected = count(&word.canonical);
    let reference = word.spoken.citation.map_or(expected, |form| form.syllables);
    let lost_vowel = || {
        word.canonical
            .iter()
            .zip(&word.heard)
            .any(|(expected, heard)| expected.is_vowel() && heard.is_none())
    };
    heard < reference && (expected < reference || lost_vowel())
}
