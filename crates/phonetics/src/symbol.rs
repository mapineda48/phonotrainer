//! Phones as a document writes them.

use pt_domain::Phone;

/// Stress and length marks, which say nothing about the quality of a phone.
const MARKS: [char; 3] = ['ˈ', 'ˌ', 'ː'];

/// A phone of the inventory, or whatever else a document made by an older version holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Symbol<'a> {
    Phone(Phone),
    Other(&'a str),
}

impl From<Phone> for Symbol<'_> {
    fn from(phone: Phone) -> Self {
        Self::Phone(phone)
    }
}

impl<'a> Symbol<'a> {
    pub(crate) fn parse(text: &'a str) -> Self {
        text.parse().map_or(Self::Other(text), Self::Phone)
    }

    pub(crate) fn is_vowel(self) -> bool {
        match self {
            Self::Phone(phone) => phone.is_vowel(),
            Self::Other(text) => text
                .trim_matches(MARKS)
                .starts_with(|first| "aeiouæɑɒʌɛɜɝɪʊɔəɐɚᵻyøœɶɯɤʉɨ".contains(first)),
        }
    }

    pub(crate) fn is_syllabic(self) -> bool {
        match self {
            Self::Phone(phone) => phone.is_syllabic(),
            Self::Other(text) => text.contains(['\u{329}', '\u{30d}']),
        }
    }

    pub(crate) fn is_schwa_like(self) -> bool {
        match self {
            Self::Phone(phone) => phone.is_schwa_like(),
            Self::Other(text) => {
                matches!(text.trim_matches(MARKS), "ə" | "ɐ" | "ᵻ" | "ɚ" | "ɘ" | "ɵ")
            }
        }
    }

    pub(crate) fn is_full_vowel(self) -> bool {
        self.is_vowel() && !self.is_schwa_like()
    }

    /// Is this nucleus a reduced one? Lengths and diacritics aside, so ə̥ and əl count; so does a
    /// syllabic consonant, a nucleus left without its vowel.
    pub(crate) fn is_reduced_nucleus(self) -> bool {
        self.is_syllabic() || self.base().is_some_and(|base| "əɐɚɘɵᵻɨ".contains(base))
    }

    /// Any [t], whatever its diacritics.
    pub(crate) fn is_t(self) -> bool {
        match self {
            Self::Phone(phone) => matches!(phone, Phone::T | Phone::UnreleasedT),
            Self::Other(text) => text
                .trim_matches(MARKS)
                .chars()
                .filter(|&c| !is_combining(c))
                .eq(['t']),
        }
    }

    /// The first character that is not a mark.
    fn base(self) -> Option<char> {
        let text = match self {
            Self::Phone(phone) => phone.symbol(),
            Self::Other(text) => text,
        };
        text.trim_matches(MARKS).chars().find(|&c| !is_combining(c))
    }
}

/// The combining marks IPA uses.
pub(crate) fn is_combining(c: char) -> bool {
    matches!(c, '\u{300}'..='\u{36f}' | '\u{1ab0}'..='\u{1aff}' | '\u{1dc0}'..='\u{1dff}')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbols_of_older_documents_are_still_classified() {
        assert_eq!(Symbol::parse("aɪ"), Symbol::Phone(Phone::Ai));
        assert_eq!(Symbol::parse("ɨ"), Symbol::Other("ɨ"));
        assert!(Symbol::parse("ɨ").is_vowel());
        assert!(Symbol::parse("ɨ").is_reduced_nucleus());
        assert!(Symbol::parse("ə\u{325}").is_reduced_nucleus());
        assert!(!Symbol::parse("əː").is_full_vowel());
        assert!(Symbol::parse("a").is_full_vowel());
        assert!(Symbol::parse("r\u{329}").is_syllabic());
        assert!(!Symbol::parse("ʁ").is_vowel());
        assert!(Symbol::parse("t\u{32a}").is_t());
        assert!(!Symbol::parse("tʰ").is_t());
        assert!(!Symbol::parse("").is_vowel());
    }
}
