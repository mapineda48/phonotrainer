//! Phenomena between a word and the next one.

use pt_domain::{LinkType, Phenomenon, Phone};

use super::{Word, is_t_or_d, nt_reduced};

/// Seconds between a word and the next vowel for them to be linked.
const MAX_LINK_GAP: f64 = 0.10;

/// What the next word adds to the labels of a word, and what it proves wrong.
#[derive(Debug, Default)]
pub(super) struct Boundary {
    pub(super) link: Option<LinkType>,
    pub(super) added: Vec<Phenomenon>,
    pub(super) retracted: Vec<Phenomenon>,
}

pub(super) fn judge(word: &Word<'_>, next: &Word<'_>) -> Boundary {
    let mut found = Boundary::default();
    if palatalizes(word, next) {
        found.added.push(Phenomenon::Palatalization);
    }
    // Everything else reads the word's own alignment, which is mostly silence in a word barely
    // heard. A palatal heard at the boundary is evidence on its own (don't [dʒ] you).
    if word.barely_heard {
        return found;
    }

    found.link = link(word, next);
    if found.link.is_some() {
        found.added.push(Phenomenon::Linking);
    }

    let Some(onset) = next.first_expected().filter(|_| !word.ends_sentence()) else {
        return found;
    };
    if assimilates_place(word, onset) {
        found.added.push(Phenomenon::PlaceAssimilation);
    }
    let moved = moved_final_stop(word, next);
    if moved.is_some() {
        found
            .retracted
            .extend([Phenomenon::TDeletion, Phenomenon::TUnreleased]);
    }
    let flapped = moved.is_some_and(Phone::is_flap);
    if word.ends_in_nt() {
        // Before a vowel the lost /t/ is this and not a cluster reduction (want it → wɑɾ̃ɪt). A [t]
        // heard in the next word (wɑn‿tɪt) was said: that /nt/ did not reduce.
        let heard_n = word.heard[word.heard.len() - 2];
        if onset.is_vowel()
            && (moved.is_none() || flapped)
            && nt_reduced(heard_n, word.heard_last())
        {
            found.added.push(Phenomenon::NtReduction);
            found.retracted.push(Phenomenon::TDeletion);
        }
    } else if flapped {
        found.added.push(Phenomenon::Flapping);
    }
    found
}

/// t, d, s or z and the j of the next word merge into a palatal (got you → gotcha).
fn palatalizes(word: &Word<'_>, next: &Word<'_>) -> bool {
    matches!(
        word.last_expected(),
        Some(Phone::T | Phone::D | Phone::S | Phone::Z)
    ) && next.first_expected() == Some(Phone::J)
        && [word.realized.last(), next.realized.first()]
            .into_iter()
            .flatten()
            .any(|phone| matches!(phone, Phone::Ch | Phone::Jh | Phone::Sh | Phone::Zh))
}

/// A final alveolar takes the place of the onset after it (ten bucks → tɛm, in case → ɪŋ). It has
/// to change itself: in get [ɡɛt̚ m] + my [aɪ] the m is the next word's.
fn assimilates_place(word: &Word<'_>, onset: Phone) -> bool {
    let (Some(expected), Some(heard)) = (word.last_expected(), word.heard_last()) else {
        return false;
    };
    match onset {
        Phone::P | Phone::B | Phone::M => matches!(
            (expected, heard),
            (Phone::N, Phone::M)
                | (Phone::T, Phone::P | Phone::UnreleasedP)
                | (Phone::D, Phone::B | Phone::UnreleasedB)
        ),
        Phone::K | Phone::G => matches!(
            (expected, heard),
            (Phone::N, Phone::Ng)
                | (Phone::T, Phone::K | Phone::UnreleasedK)
                | (Phone::D, Phone::G | Phone::UnreleasedG)
        ),
        _ => false,
    }
}

/// The phone that realizes the word's final /t/ or /d/ at the start of the next one.
///
/// Phones are shared out by their midpoints, so a /t/ said with the next vowel (get it → ge‿tit,
/// geɾit) lands in the next word and looks deleted here. Before a consonant it would be the next
/// word's own onset (get to [ɡɛ] [tə]). A glottal stop may be this /t/ or the attack of the vowel:
/// it is enough not to call the /t/ deleted.
fn moved_final_stop(word: &Word<'_>, next: &Word<'_>) -> Option<Phone> {
    let stop = word.last_expected().filter(|&stop| is_t_or_d(stop))?;
    if word.heard_last().is_some() || next.barely_heard || !next.first_expected()?.is_vowel() {
        return None;
    }
    let first = *next.realized.first()?;
    (first == stop || first.is_flap() || first == Phone::GlottalStop).then_some(first)
}

/// How the word links onto the next one: with a consonant resyllabified onto its vowel (pick it up
/// → pi-ki-dup), with the r of a rhotic ending (far away → fa-ra-way), or with the glide its own
/// vowel ends in (go on → go‿won, he is → he‿yis).
fn link(word: &Word<'_>, next: &Word<'_>) -> Option<LinkType> {
    if word.ends_sentence() {
        return None;
    }
    let last = word.spoken.realized.last()?;
    let next_start = next
        .spoken
        .realized
        .first()
        .map_or(next.spoken.start, |phone| phone.start);
    if next_start - last.end > MAX_LINK_GAP {
        return None;
    }
    // Without phones of its own, the next word is taken to start as expected.
    let heard_onset = next.realized.first().copied();
    let onset = heard_onset.or(next.first_expected())?;
    if onset.is_vowel() {
        link_onto_vowel(word, last.phone, next.first_expected()?)
    } else {
        link_through_onset(word, last.phone, heard_onset?, next.first_expected()?)
    }
}

/// The next word starts with a vowel.
fn link_onto_vowel(word: &Word<'_>, last: Phone, expected_onset: Phone) -> Option<LinkType> {
    // The onsets function words drop leave a vowel to link to (tell him → te‿lim). Any other
    // onset that is missing was shared out to this word: didn't [dɪnn̩ɹ] + realize [ilaɪz].
    if !(expected_onset.is_vowel() || matches!(expected_onset, Phone::H | Phone::Dh)) {
        return None;
    }
    if is_rhotic(last) {
        // Some flaps are written [ɹ] (got it [ɡɑːɹ ɪt]): only a word that ends in r links with one.
        let ends_in_r = word.last_expected().is_some_and(is_rhotic);
        return Some(if ends_in_r {
            LinkType::R
        } else {
            LinkType::Consonant
        });
    }
    // A stop held before the vowel, or a glottal one, keeps the words apart.
    if last == Phone::GlottalStop || last.released().is_some() {
        return None;
    }
    if let Some(glide) = glide(last).filter(|_| ends_in_vowel(word)) {
        let vowel = word.realized.iter().rev().nth(1).copied();
        return glide_link(word, vowel, glide);
    }
    if last.is_consonant() {
        return Some(LinkType::Consonant);
    }
    // After ə, ɑ or æ there is no glide to link with: a hiatus.
    offered_glide(last).filter(|_| ends_in_vowel(word))
}

/// The next word should start with a vowel, but the recognizer heard the link itself as its onset:
/// go [ɡoʊ] + on [wɑn], an [æ] + apple [næpl].
fn link_through_onset(
    word: &Word<'_>,
    last: Phone,
    onset: Phone,
    expected_onset: Phone,
) -> Option<LinkType> {
    if !expected_onset.is_vowel() {
        return None;
    }
    if let Some(glide) = glide(onset).filter(|_| last.is_vowel() && ends_in_vowel(word)) {
        return glide_link(word, Some(last), glide);
    }
    let expected_last = word.last_expected()?;
    if onset == Phone::R && is_rhotic(expected_last) {
        return Some(LinkType::R);
    }
    let own_consonant = onset == expected_last && onset != Phone::GlottalStop;
    let own_flap = onset.is_flap() && is_t_or_d(expected_last);
    (own_consonant || own_flap).then_some(LinkType::Consonant)
}

/// A w or j that was heard is the link only after a vowel that ends in it: after fɔːɹ, a w is
/// noise. "the" is the exception, since it turns into [ði] before a vowel.
fn glide_link(word: &Word<'_>, vowel: Option<Phone>, glide: LinkType) -> Option<LinkType> {
    let natural = vowel.is_none_or(|vowel| offered_glide(vowel) == Some(glide));
    (natural || (glide == LinkType::GlideJ && word.clean == "the")).then_some(glide)
}

fn glide(phone: Phone) -> Option<LinkType> {
    match phone {
        Phone::W => Some(LinkType::GlideW),
        Phone::J => Some(LinkType::GlideJ),
        _ => None,
    }
}

/// The glide a vowel ends in.
fn offered_glide(vowel: Phone) -> Option<LinkType> {
    match vowel {
        Phone::U | Phone::ULong | Phone::Oo | Phone::Ou | Phone::Au => Some(LinkType::GlideW),
        Phone::I | Phone::ILong | Phone::Ih | Phone::Ei | Phone::Ai | Phone::Oi => {
            Some(LinkType::GlideJ)
        }
        _ => None,
    }
}

/// Only a vowel the word really ends in offers a glide: fill [fɪ] has lost its l.
fn ends_in_vowel(word: &Word<'_>) -> bool {
    word.last_expected()
        .is_some_and(|phone| phone.is_vowel() && !is_rhotic(phone))
}

fn is_rhotic(phone: Phone) -> bool {
    use Phone::*;
    matches!(
        phone,
        R | RhoticSchwa | RhoticEr | AhLongR | AwLongR | OLongR | EhR | IhR | OoR | AiRhoticSchwa
    )
}
