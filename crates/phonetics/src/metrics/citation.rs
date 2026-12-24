//! What can happen in a word, read from its dictionary form as a document writes it (wˈɔtɚ).

use crate::symbol::{Symbol, is_combining};

const STRESS: [char; 2] = ['ˈ', 'ˌ'];
/// Two letters, one phone.
const DIGRAPHS: [&str; 7] = ["aɪ", "aʊ", "eɪ", "oʊ", "ɔɪ", "tʃ", "dʒ"];

/// A dictionary form split into phones.
#[derive(Debug)]
pub(super) struct Citation<'a> {
    phones: Vec<CitationPhone<'a>>,
}

#[derive(Clone, Copy, Debug)]
struct CitationPhone<'a> {
    symbol: Symbol<'a>,
    /// Vowels only: the mark is written right before them.
    stressed: bool,
}

impl<'a> Citation<'a> {
    pub(super) fn parse(ipa: &'a str) -> Self {
        let mut phones = Vec::new();
        let mut rest = ipa;
        let mut stressed = false;
        while let Some(first) = rest.chars().next() {
            if STRESS.contains(&first) {
                stressed = true;
                rest = &rest[first.len_utf8()..];
                continue;
            }
            let letters = DIGRAPHS
                .iter()
                .find(|digraph| rest.starts_with(**digraph))
                .map_or(first.len_utf8(), |digraph| digraph.len());
            let marks: usize = rest[letters..]
                .chars()
                .take_while(|&c| c == 'ː' || is_combining(c))
                .map(char::len_utf8)
                .sum();
            let (phone, after) = rest.split_at(letters + marks);
            let symbol = Symbol::parse(phone);
            let is_vowel = symbol.is_vowel();
            phones.push(CitationPhone {
                symbol,
                stressed: is_vowel && stressed,
            });
            stressed &= !is_vowel;
            rest = after;
        }
        Self { phones }
    }

    pub(super) fn syllables(&self) -> usize {
        self.phones
            .iter()
            .filter(|phone| phone.symbol.is_vowel() || phone.symbol.is_syllabic())
            .count()
    }

    pub(super) fn starts_with_vowel(&self) -> bool {
        self.is_vowel(0)
    }

    /// A final /t/ after a vowel (or after a vowel and r).
    pub(super) fn ends_in_t_after_vowel(&self) -> bool {
        self.phones
            .len()
            .checked_sub(1)
            .is_some_and(|last| self.is(last, "t") && self.after_vowel(last))
    }

    /// Can a /t/ or /d/ inside the word flap? After a vowel (or a vowel and r) and before an
    /// unstressed vowel: water, city, party; not atomic, attend or button.
    pub(super) fn may_flap(&self) -> bool {
        (0..self.phones.len()).any(|k| {
            (self.is(k, "t") || self.is(k, "d"))
                && self.is_vowel(k + 1)
                && !self.phones[k + 1].stressed
                && self.after_vowel(k)
                && !self.before_syllabic_n(k)
        })
    }

    /// Is there a /t/ before a syllabic n, after a vowel, r or n (button, certain, mountain)?
    /// There a glottal stop is safe to produce.
    pub(super) fn may_glottalize_before_n(&self) -> bool {
        (1..self.phones.len()).any(|k| {
            self.is(k, "t")
                && self.before_syllabic_n(k)
                && (self.is_vowel(k - 1) || self.is(k - 1, "ɹ") || self.is(k - 1, "n"))
        })
    }

    fn is(&self, k: usize, symbol: &str) -> bool {
        self.phones
            .get(k)
            .is_some_and(|phone| phone.symbol == Symbol::parse(symbol))
    }

    fn is_vowel(&self, k: usize) -> bool {
        self.phones
            .get(k)
            .is_some_and(|phone| phone.symbol.is_vowel())
    }

    fn after_vowel(&self, k: usize) -> bool {
        k >= 1 && (self.is_vowel(k - 1) || (k >= 2 && self.is(k - 1, "ɹ") && self.is_vowel(k - 2)))
    }

    /// An unstressed ə and an n follow, at the end or before a consonant.
    fn before_syllabic_n(&self, k: usize) -> bool {
        self.is(k + 1, "ə")
            && !self.phones[k + 1].stressed
            && self.is(k + 2, "n")
            && !self.is_vowel(k + 3)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn syllables_come_from_the_vowels() {
        for (ipa, syllables) in [
            ("tɹˈaɪɪŋ", 2),
            ("kˈæmɚə", 3),
            ("bˈʌtən", 2),
            ("ˈɔɪl", 1),
            ("ðə", 1),
            ("", 0),
        ] {
            assert_eq!(Citation::parse(ipa).syllables(), syllables, "{ipa}");
        }
    }

    #[test]
    fn contexts_come_from_the_sounds_around_the_t() {
        for (ipa, flap, glottal) in [
            ("wˈɔtɚ", true, false),
            ("pˈɑɹti", true, false),
            // Little: it flaps before a syllabic l.
            ("lˈɪtəl", true, false),
            // Atomic: the vowel after it is stressed.
            ("ətˈɑmɪk", false, false),
            // Twenty: after an n.
            ("twˈɛnti", false, false),
            ("bˈʌtən", false, true),
            ("mˈaʊntən", false, true),
        ] {
            let citation = Citation::parse(ipa);
            assert_eq!(citation.may_flap(), flap, "{ipa}");
            assert_eq!(citation.may_glottalize_before_n(), glottal, "{ipa}");
        }
    }

    #[test]
    fn a_final_t_needs_a_vowel_before_it() {
        assert!(Citation::parse("ɡˈɛt").ends_in_t_after_vowel());
        assert!(Citation::parse("hˈɑɹt").ends_in_t_after_vowel());
        assert!(!Citation::parse("lˈæst").ends_in_t_after_vowel());
        assert!(!Citation::parse("").ends_in_t_after_vowel());
        assert!(Citation::parse("ˈɪt").starts_with_vowel());
    }
}
