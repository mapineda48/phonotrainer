//! Closed-class words, and the few that have a weak form.
//!
//! Function words are the half of connected speech that English leaves unstressed and reduced by
//! default (Johnson 2004 counts about 56 % of the words of conversation). Prominence, the rules and
//! the metrics all read them from here.

use pt_domain::analysis::WordClass;

/// Left out on purpose: negative contractions, which keep their full vowel and their stress
/// ("can't" [kænt] is how a listener tells it from "can" [kən]); wh-words, which are stressed; and
/// adverbs and particles (just, up, like), an open class stressed in phrasal verbs ("give UP").
const FUNCTION_WORDS: &[&[&str]] = &[
    // Weak forms.
    &[
        "a", "an", "the", "and", "but", "or", "of", "to", "for", "from", "at", "as", "than",
        "that", "can", "could", "would", "should", "must", "have", "has", "had", "was", "were",
        "do", "does", "am", "are", "he", "him", "his", "her", "them", "us", "you", "your", "some",
        "there",
    ],
    // Determiners and quantifiers.
    &[
        "this", "these", "those", "my", "our", "their", "its", "any", "each", "every", "no", "all",
        "both", "such",
    ],
    // Pronouns.
    &[
        "it",
        "i",
        "me",
        "we",
        "she",
        "they",
        "ya",
        "'em",
        "em",
        "y'all",
        "myself",
        "yourself",
        "himself",
        "herself",
        "itself",
        "ourselves",
        "yourselves",
        "themselves",
    ],
    // Prepositions.
    &[
        "in", "on", "with", "by", "into", "onto", "upon", "about", "over", "under", "through",
        "till", "until", "since", "per", "via", "after", "before", "against", "between", "without",
        "within", "toward", "towards", "across", "among",
    ],
    // Auxiliaries, modals and the negation particle.
    &[
        "be", "is", "been", "being", "will", "shall", "may", "might", "did", "not",
    ],
    // Conjunctions.
    &[
        "if", "so", "nor", "because", "'cause", "cause", "cuz", "'cuz", "though", "while",
    ],
    // Pronoun and auxiliary.
    &[
        "i'm", "i've", "i'll", "i'd", "you're", "you've", "you'll", "you'd", "he's", "he'll",
        "he'd", "she's", "she'll", "she'd", "it's", "it'll", "it'd", "we're", "we've", "we'll",
        "we'd", "they're", "they've", "they'll", "they'd", "that's", "there's", "let's",
    ],
    // Modal and perfect "have".
    &["could've", "should've", "would've", "must've", "might've"],
    // Reduced semi-auxiliaries: the verb after them carries the stress.
    &[
        "gonna", "wanna", "gotta", "hafta", "hasta", "oughta", "kinda", "sorta", "outta", "lotta",
        "lotsa", "coulda", "shoulda", "woulda", "musta", "mighta", "imma", "tryna", "finna",
        "useta", "usta", "supposta", "sposta",
    ],
];

/// Function words cited in their strong form, which their weak form is measured against.
///
/// "the" is left out on purpose: it alternates between ðə and ði with the sound that follows, so a
/// strong /ðiː/ would make nearly every "the" a reduction.
const STRONG_CITATION: &[&str] = &[
    "a", "an", "and", "but", "or", "of", "to", "for", "from", "at", "as", "than", "that", "can",
    "could", "would", "should", "must", "have", "has", "had", "was", "were", "do", "does", "am",
    "are", "he", "him", "his", "her", "them", "us", "you", "your", "some", "there",
];

/// A transcribed word as the tables list it: lowercase letters and apostrophes only.
pub(crate) fn clean_word(word: &str) -> String {
    word.to_lowercase()
        .chars()
        .filter(|c| matches!(c, 'a'..='z' | '\''))
        .collect()
}

pub fn is_function_word(word: &str) -> bool {
    let word = clean_word(word);
    FUNCTION_WORDS
        .iter()
        .any(|group| group.contains(&word.as_str()))
}

pub fn word_class(word: &str) -> WordClass {
    if is_function_word(word) {
        WordClass::Function
    } else {
        WordClass::Content
    }
}

/// Is `clean`, a word as [`clean_word`] leaves it, cited in its strong form?
pub(crate) fn has_strong_citation(clean: &str) -> bool {
    STRONG_CITATION.contains(&clean)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_cleaned_of_case_and_punctuation() {
        assert_eq!(clean_word("“Don't,”"), "don't");
        assert_eq!(clean_word("9.30"), "");
    }

    #[test]
    fn negative_contractions_and_wh_words_are_content_words() {
        assert_eq!(word_class("can't"), WordClass::Content);
        assert_eq!(word_class("Why?"), WordClass::Content);
        assert_eq!(word_class("Themselves,"), WordClass::Function);
        for word in ["not", "all", "both"] {
            assert!(is_function_word(word));
        }
    }
}
