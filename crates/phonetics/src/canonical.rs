//! The citation form of a word: how the dictionary says it, alone and with care.
//!
//! It is the reference every rule measures the recording against. The recognizer's aligner
//! forces this very form onto the audio (see [`crate::align`]).

use std::borrow::Cow;

use crate::{
    BadAsset,
    arpabet::{ArpabetPhone, Stress},
    dictionary::{Dictionary, Entry},
    g2p::SpellingModel,
};

/// Function words whose weak form is measured against the *strong* one.
///
/// The dictionary lists the weak form first for some of them (a `AH0`, and `AH0 N D`, were
/// `W ER0`): as the citation form that would make [ə] the norm for "a" and hide the very
/// reduction the weak forms teach. "the" is left out on purpose: [ðə] and [ði] alternate with
/// the next sound, so a strong [ði] as the reference would flag nearly every "the".
const STRONG_CITATION: &[&str] = &[
    "a", "am", "an", "and", "are", "as", "at", "but", "can", "could", "do", "does", "for", "from",
    "had", "has", "have", "he", "her", "him", "his", "must", "of", "or", "should", "some", "than",
    "that", "them", "there", "to", "us", "was", "were", "would", "you", "your",
];

/// Whether the citation form of `word` (as [`clean_word`] leaves it) is its strong form.
pub fn has_strong_citation(word: &str) -> bool {
    STRONG_CITATION.binary_search(&word).is_ok()
}

/// A transcribed word as a lookup key: lowercase, letters and apostrophes only.
pub fn clean_word(word: &str) -> String {
    let mut word = word.to_lowercase();
    word.retain(is_key_character);
    word
}

fn is_key_character(c: char) -> bool {
    c.is_ascii_lowercase() || c == '\''
}

/// The text the citation form of a transcribed word is built from: how a numeral is said
/// (`spoken`, from [`crate::numerals`]) or, for any other word, the word itself. Hyphens open
/// into spaces so that "ninety-nine" is looked up as two words.
pub fn canonical_source<'a>(word: &'a str, spoken: Option<&str>) -> Cow<'a, str> {
    match spoken {
        Some(spoken) => Cow::Owned(spoken.replace('-', " ")),
        None => Cow::Borrowed(word),
    }
}

/// The citation form of one word, or of the several words a numeral is said with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pronunciation {
    /// Empty when there is nothing to pronounce ("#").
    pub phones: Vec<ArpabetPhone>,
    /// Some word is not in the dictionary, so its phones are a guess and not a reference; or
    /// there is no word at all.
    pub out_of_vocabulary: bool,
}

impl Pronunciation {
    /// IPA with stress marks, for display: [bˈɛtɚ] shows that the flap lives in the unstressed
    /// syllable.
    pub fn ipa(&self) -> String {
        self.phones
            .iter()
            .flat_map(|phone| {
                [
                    phone.stress.map_or("", Stress::mark),
                    phone.phone().symbol(),
                ]
            })
            .collect()
    }
}

/// The dictionary and, for the words it lacks, the spelling model.
#[derive(Debug)]
pub struct Pronouncer {
    dictionary: Dictionary,
    spelling: SpellingModel,
}

impl Pronouncer {
    pub fn new(dictionary: Dictionary, spelling: SpellingModel) -> Self {
        Self {
            dictionary,
            spelling,
        }
    }

    /// With the data built into the program. Reading the weights takes a few milliseconds: keep
    /// the result.
    pub fn embedded() -> Result<Self, BadAsset> {
        Ok(Self::new(
            Dictionary::embedded()?,
            SpellingModel::embedded()?,
        ))
    }

    /// The citation form of a [`canonical_source`]. A dictionary word takes microseconds, one
    /// that has to be guessed a millisecond or two.
    pub fn pronounce(&self, source: &str) -> Pronunciation {
        // Only the reading of a numeral holds spaces. Anything else is one word, whatever is
        // written inside it.
        let text = if source.contains(char::is_whitespace) {
            source.to_lowercase()
        } else {
            clean_word(source)
        };
        let mut words = text
            .split(|c| !is_key_character(c))
            .filter(|word| word.contains(|c| c != '\''))
            .peekable();
        let mut said = Pronunciation {
            phones: Vec::new(),
            out_of_vocabulary: words.peek().is_none(),
        };
        for word in words {
            if let Some(entry) = self.dictionary.get(word) {
                citation(word, entry, &mut said.phones);
            } else {
                said.phones
                    .extend(self.spelling.guess(word, &self.dictionary));
                said.out_of_vocabulary = true;
            }
        }
        said
    }
}

/// The first pronunciation; for the words of [`STRONG_CITATION`], the first with a stressed vowel
/// (a → `EY1`, and → `AE1 N D`, were → `W ER1`).
fn citation(word: &str, entry: Entry, phones: &mut Vec<ArpabetPhone>) {
    if has_strong_citation(word) {
        let strong = entry.pronunciations().find(|pronunciation| {
            pronunciation
                .clone()
                .any(|phone| phone.stress == Some(Stress::Primary))
        });
        if let Some(strong) = strong {
            phones.extend(strong);
            return;
        }
    }
    phones.extend(entry.pronunciations().next().into_iter().flatten());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(source: &str) -> (String, String, bool) {
        let said = Pronouncer::embedded().unwrap().pronounce(source);
        let arpabet: Vec<_> = said.phones.iter().map(ToString::to_string).collect();
        (arpabet.join(" "), said.ipa(), said.out_of_vocabulary)
    }

    #[test]
    fn strong_citation_words_are_sorted() {
        assert!(STRONG_CITATION.is_sorted());
    }

    #[test]
    fn a_word_is_looked_up_without_its_punctuation_or_case() {
        assert_eq!(
            say("“Better,"),
            ("B EH1 T ER0".into(), "bˈɛtɚ".into(), false)
        );
        assert_eq!(clean_word("Don't!"), "don't");
        assert_eq!(clean_word("9.30"), "");
    }

    #[test]
    fn a_weak_form_word_cites_its_strong_form() {
        assert_eq!(say("a").0, "EY1");
        assert_eq!(say("And").0, "AE1 N D");
        assert_eq!(say("were").0, "W ER1");
        // the exception, which alternates with the next sound
        assert_eq!(say("the").0, "DH AH0");
    }

    #[test]
    fn a_word_the_dictionary_lacks_is_a_guess() {
        let (arpabet, _, guessed) = say("doggone'st");
        assert!(guessed && !arpabet.is_empty());
    }

    #[test]
    fn the_citation_form_of_a_numeral_joins_its_words() {
        let source = canonical_source("9.30", Some("nine thirty"));
        assert_eq!(
            say(&source),
            ("N AY1 N TH ER1 D IY0".into(), "nˈaɪnθˈɝdi".into(), false)
        );
        // two dictionary words, not one guess
        assert!(!say(&canonical_source("99", Some("ninety-nine"))).2);
        assert_eq!(canonical_source("better", None), "better");
    }

    #[test]
    fn with_nothing_to_say_there_is_no_citation_form() {
        for source in ["9", "#", "", " ' "] {
            assert_eq!(
                say(source),
                (String::new(), String::new(), true),
                "{source:?}"
            );
        }
    }
}
