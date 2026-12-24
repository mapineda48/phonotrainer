//! Syllable nuclei: how many there are, and which ones are reduced.

use pt_domain::Phone;

use crate::symbol::Symbol;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Nuclei {
    pub(crate) total: usize,
    /// Those with a reduced vowel, or with none.
    pub(crate) reduced: usize,
}

/// The syllable nuclei of a sequence of phones.
///
/// Some symbols of the espeak engine hold two syllables (sci-ence saɪəns, fi-re faɪɚ, i-de-a
/// aɪdiə), a full one and a reduced one. iə holds only one before ɹ (theory θiəɹi).
pub(crate) fn count<'a>(phones: impl IntoIterator<Item = Symbol<'a>>) -> Nuclei {
    let phones: Vec<_> = phones.into_iter().collect();
    let mut nuclei = Nuclei::default();
    for (k, &phone) in phones.iter().enumerate() {
        let (total, reduced) = match phone {
            Symbol::Phone(Phone::ISchwa) if phones.get(k + 1) == Some(&Phone::R.into()) => (1, 0),
            Symbol::Phone(Phone::AiSchwa | Phone::AiRhoticSchwa | Phone::ISchwa) => (2, 1),
            _ if phone.is_vowel() || phone.is_syllabic() => {
                (1, usize::from(phone.is_reduced_nucleus()))
            }
            _ if is_syllabic_in_context(&phones, k) => (1, 1),
            _ => continue,
        };
        nuclei.total += total;
        nuclei.reduced += reduced;
    }
    nuclei
}

/// n, l or m after an obstruent and before a consonant or the end of the word: a syllabic
/// consonant in all but its symbol (didn't dɪdnt, people piːpl).
fn is_syllabic_in_context(phones: &[Symbol<'_>], k: usize) -> bool {
    if !matches!(phones[k], Symbol::Phone(Phone::N | Phone::L | Phone::M)) || k == 0 {
        return false;
    }
    if phones.get(k + 1).is_some_and(|next| next.is_vowel()) {
        return false;
    }
    let previous = phones[k - 1];
    let is_sonorant = matches!(
        previous,
        Symbol::Phone(Phone::N | Phone::L | Phone::M | Phone::Ng | Phone::R | Phone::W | Phone::J)
    );
    !previous.is_vowel() && !is_sonorant && !previous.is_syllabic()
}

/// Is `heard` the reduced version of the full vowel `expected`? The one criterion the rules and
/// the metrics share.
///
/// A schwa is, except [ᵻ] for a high front vowel: "is" [ᵻz] has the same vowel, not a weak form.
/// So is [ɪ] for a vowel that is neither high front nor a diphthong, and for the diphthong too in
/// a word with a weak form: [ɪ] is the weak form of the article "a".
pub(crate) fn reduces_vowel(
    expected: Symbol<'_>,
    heard: Symbol<'_>,
    word_has_weak_form: bool,
) -> bool {
    if !expected.is_full_vowel() {
        return false;
    }
    let (high_front, diphthong) = match expected {
        Symbol::Phone(phone) => (
            matches!(phone, Phone::I | Phone::ILong | Phone::Ih),
            phone.is_diphthong(),
        ),
        Symbol::Other(_) => (false, false),
    };
    match heard {
        Symbol::Phone(Phone::HighSchwa) => !high_front,
        Symbol::Phone(Phone::Ih) => !high_front && (!diphthong || word_has_weak_form),
        _ => heard.is_schwa_like(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nuclei(spaced: &str) -> (usize, usize) {
        let nuclei = count(spaced.split_whitespace().map(Symbol::parse));
        (nuclei.total, nuclei.reduced)
    }

    #[test]
    fn syllables_are_counted_whatever_the_alphabet() {
        for (phones, expected) in [
            ("ə æ", (2, 1)),
            ("ɨ ə\u{325} iː", (3, 2)),
            ("b ʌ ʔ n̩", (2, 1)),
            ("ŋ\u{30d} m̩", (2, 2)),
            ("p iː p əl", (2, 1)),
            ("s aɪə n s", (2, 1)),
            ("d ɪ d n t", (2, 1)),
            ("f æ m l i", (2, 0)),
            ("aɪ d iə", (3, 1)),
            ("θ iə ɹ i", (2, 0)),
            ("f aɪɚ", (2, 1)),
            // Carnival with a lost vowel: that n is part of an onset cluster.
            ("k ɑːɹ n v əl", (2, 1)),
        ] {
            assert_eq!(nuclei(phones), expected, "{phones}");
        }
    }

    #[test]
    fn a_reduced_high_vowel_is_no_weak_form_of_a_high_vowel() {
        let reduces = |expected: Phone, heard: Phone, weak| {
            reduces_vowel(expected.into(), heard.into(), weak)
        };
        assert!(!reduces(Phone::Ih, Phone::HighSchwa, true));
        assert!(reduces(Phone::U, Phone::HighSchwa, true));
        assert!(reduces(Phone::Ih, Phone::Schwa, false));
        assert!(reduces(Phone::Ei, Phone::Ih, true));
        assert!(!reduces(Phone::Ei, Phone::Ih, false));
        assert!(!reduces(Phone::Schwa, Phone::Schwa, true));
    }
}
