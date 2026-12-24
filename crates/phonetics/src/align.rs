//! The citation form of a segment's words, placed in time on what the recognizer heard.
//!
//! The words are forced, in the recognizer's own labels, onto the emissions the phones were
//! decoded from. Canonical and realized phones therefore share an alphabet and one acoustic pass.

use pt_domain::{Emissions, TimedPhone};

pub use crate::ctc::Infeasible;
use crate::{
    arpabet::ArpabetPhone,
    ctc::{self, Span},
    timit::{Vocabulary, WrongVocabulary},
};

/// A word to align. A numeral is one word even when it is said with several.
#[derive(Clone, Copy, Debug)]
pub struct WordToAlign<'a> {
    /// Its citation form ([`crate::canonical::Pronunciation::phones`]); may be empty.
    pub phones: &'a [ArpabetPhone],
    /// Where the transcriber heard it, in seconds of the recording. Only the uniform placement
    /// reads it.
    pub start: f64,
    pub end: f64,
}

/// How the phones got their times.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// From the audio.
    Forced,
    /// The citation forms do not fit in the audio, so the labels of each word share the word's
    /// own window in equal parts, with a score of 0.
    Uniform(Infeasible),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Alignment {
    /// The same for the whole segment.
    pub placement: Placement,
    /// Parallel to the words; empty for a word with nothing to pronounce.
    pub words: Vec<Vec<TimedPhone>>,
}

/// Align the words of one segment with its emissions. `offset` is where the emissions start in
/// the recording, in seconds.
pub fn align_words(
    vocabulary: &Vocabulary,
    emissions: &Emissions,
    words: &[WordToAlign<'_>],
    offset: f64,
) -> Result<Alignment, WrongVocabulary> {
    vocabulary.check(emissions)?;
    let spelled: Vec<Vec<usize>> = words.iter().map(|w| vocabulary.spell(w.phones)).collect();
    let blank = vocabulary.blank_or_silence(emissions);
    Ok(match ctc::force(emissions, &blank, &spelled.concat()) {
        Ok(spans) => {
            let step = emissions.frame_duration();
            let mut rest = spans.as_slice();
            let words = spelled.iter().map(|columns| {
                let (word, tail) = rest.split_at(columns.len());
                rest = tail;
                vocabulary.phones(word, offset, step)
            });
            Alignment {
                words: words.collect(),
                placement: Placement::Forced,
            }
        }
        Err(reason) => Alignment {
            words: std::iter::zip(words, &spelled)
                .map(|(word, columns)| spread(vocabulary, word, columns))
                .collect(),
            placement: Placement::Uniform(reason),
        },
    })
}

/// One equal slice of the word's window per label.
fn spread(vocabulary: &Vocabulary, word: &WordToAlign<'_>, columns: &[usize]) -> Vec<TimedPhone> {
    let slice = |(k, &column): (usize, &usize)| Span {
        column,
        start: k,
        end: k + 1,
        score: 0.0,
    };
    let spans: Vec<Span> = columns.iter().enumerate().map(slice).collect();
    let step = (word.end - word.start) / columns.len() as f64;
    vocabulary.phones(&spans, word.start, step)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timit::tests::{arpabet, emissions, symbols, vocabulary};

    fn align(frames: &str, words: &[(&str, f64, f64)]) -> Alignment {
        let spelled: Vec<_> = words.iter().map(|(phones, ..)| arpabet(phones)).collect();
        let words: Vec<_> = std::iter::zip(words, &spelled)
            .map(|(&(_, start, end), phones)| WordToAlign { phones, start, end })
            .collect();
        align_words(&vocabulary(), &emissions(frames), &words, 0.0).unwrap()
    }

    /// The /ð/ of "that" starts where it is said, not on the silence before it, and the /t/ spans
    /// its closure and its burst.
    #[test]
    fn the_citation_form_is_placed_on_the_audio() {
        let that = ("DH AE1 T", 0.0, 0.16);
        let aligned = align("h# h# dh ae ae tcl tcl t", &[that]);
        assert_eq!(aligned.placement, Placement::Forced);
        let phones = &aligned.words[0];
        assert_eq!(symbols(phones), ["ð", "æ", "t"]);
        assert_eq!(phones[0].start, 0.04);
        assert_eq!((phones[2].start, phones[2].end), (0.1, 0.16));
    }

    #[test]
    fn a_numeral_is_aligned_as_one_word() {
        let nine = ("N AY1 N", 0.0, 0.16);
        let aligned = align("h# n n ay ay n n h#", &[nine]);
        assert_eq!(symbols(&aligned.words[0]), ["n", "aɪ", "n"]);
    }

    #[test]
    fn words_that_do_not_fit_are_spread_over_their_windows() {
        let aligned = align("dh", &[("DH AE1 T", 1.0, 1.4), ("", 1.4, 1.5)]);
        let reason = Infeasible::TooShort {
            frames: 1,
            needed: 4,
        };
        assert_eq!(aligned.placement, Placement::Uniform(reason));
        let phones = &aligned.words[0];
        assert_eq!(symbols(phones), ["ð", "æ", "t"]);
        assert_eq!((phones[0].start, phones[2].end), (1.0, 1.4));
        assert!(phones.iter().all(|phone| phone.score == 0.0));
        assert!(aligned.words[1].is_empty());
    }

    #[test]
    fn a_word_with_nothing_to_say_takes_no_audio() {
        let aligned = align("n ay n", &[("", 0.0, 0.1), ("N AY1 N", 0.0, 0.1)]);
        assert_eq!(aligned.placement, Placement::Forced);
        assert!(aligned.words[0].is_empty());
        assert_eq!(aligned.words[1].len(), 3);
        assert_eq!(align("n", &[("", 0.0, 0.1)]).placement, Placement::Forced);
    }
}
