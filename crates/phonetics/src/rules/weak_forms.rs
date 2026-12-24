//! What function words lose besides their vowel.

use pt_domain::Phone;

use super::Word;

/// Words whose h drops when they are unstressed.
const H_DROPPING: &[&str] = &["he", "him", "her", "his", "have", "has", "had"];

/// The consonant each weak form can lose, other than its h and a final t or d: of → ə, them → əm,
/// would → əd.
fn elidable(word: &str) -> Option<Phone> {
    Some(match word {
        "of" | "have" | "could've" | "should've" | "would've" | "must've" | "might've" => Phone::V,
        "them" => Phone::Dh,
        "would" => Phone::W,
        _ => return None,
    })
}

/// The caller knows whether the word starts an utterance, where an h stays.
pub(super) fn drops_h(word: &Word<'_>) -> bool {
    if word.barely_heard || !H_DROPPING.contains(&word.clean.as_str()) {
        return false;
    }
    let h = word.canonical.iter().position(|&phone| phone == Phone::H);
    // [ʔ] in its place is the glottal attack of the vowel once the h is gone (his [ʔɪz]).
    h.is_some_and(|h| matches!(word.heard[h], None | Some(Phone::GlottalStop)))
}

pub(super) fn elides_consonant(
    previous: Option<&Word<'_>>,
    word: &Word<'_>,
    next: Option<&Word<'_>>,
) -> bool {
    let Some(consonant) = elidable(&word.clean) else {
        return false;
    };
    if word.barely_heard {
        return false;
    }
    // Heard at the edge of a neighbor, the consonant only changed syllable (of it → ə vɪt).
    let moved_back = previous.is_some_and(|word| word.realized.last() == Some(&consonant));
    let moved_on = next.is_some_and(|word| word.realized.first() == Some(&consonant));
    let last = word.canonical.len().saturating_sub(1);
    (0..word.canonical.len()).any(|k| {
        word.canonical[k] == consonant
            && word.heard[k].is_none()
            && !(k == 0 && moved_back)
            && !(k == last && moved_on)
    })
}
