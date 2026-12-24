//! What makes two words, or two recordings, the same.

use std::fmt::Write;

use pt_domain::Analysis;

/// Few on purpose: a clip cut from the start of a video must share them with the video, and two
/// recordings do not begin with the same words at the same moments.
const MATERIAL_WORDS: usize = 4;

/// A word as it is looked up: "That,", "that" and "THAT" are one, and so are "don't" and "dont".
pub(super) fn word_key(word: &str) -> String {
    let mut key = word.to_lowercase();
    key.retain(|c| c.is_alphanumeric() || c == '_');
    key
}

/// What recording an analysis is of, whatever its file is called: its first words and when they
/// are said. `None` when there are too few to tell.
pub(super) fn material(analysis: &Analysis) -> Option<String> {
    let mut words = analysis.segments.iter().flat_map(|segment| &segment.words);
    let mut material = String::new();
    for _ in 0..MATERIAL_WORDS {
        let word = words.next()?;
        // Writing to a string does not fail.
        let _ = write!(material, "{}@{:.1} ", word_key(&word.word), word.start);
    }
    Some(material)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn case_punctuation_and_apostrophes_do_not_count() {
        assert_eq!(word_key("Does,"), "does");
        assert_eq!(word_key("DON'T"), word_key("dont"));
        assert_eq!(word_key("don’t"), "dont");
        assert_eq!(word_key("9.30"), "930");
        assert_eq!(word_key("Café!"), "café");
        assert_eq!(word_key("…"), "");
    }
}
