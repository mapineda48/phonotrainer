//! From words in the joined audio to the segments of the transcript.

use pt_domain::{
    num::{round_ms, round_to},
    transcript::{TranscriptSegment, TranscriptWord},
};

use crate::{speech::Timeline, words::Word};

/// Places every phrase in the recording. A phrase that runs over a long silence, which the
/// decoder did not hear, becomes two.
pub(crate) fn segments(phrases: Vec<Vec<Word>>, timeline: &Timeline) -> Vec<TranscriptSegment> {
    let mut segments = Vec::with_capacity(phrases.len());
    let mut piece = 0;
    for phrase in phrases {
        let mut open: Vec<Word> = Vec::with_capacity(phrase.len());
        for (found, word) in place(phrase, timeline, piece) {
            if found != piece {
                piece = found;
                segments.extend(segment(std::mem::take(&mut open)));
            }
            open.push(word);
        }
        segments.extend(segment(open));
    }
    segments
}

/// The words with their times in the recording, and the stretch of speech each belongs to, which
/// is never before `earliest`.
fn place(phrase: Vec<Word>, timeline: &Timeline, earliest: usize) -> Vec<(usize, Word)> {
    let mut piece = earliest;
    let mut words = Vec::with_capacity(phrase.len());
    for word in phrase {
        if let Some(placed) = timeline.place(word.start, word.end, piece) {
            piece = placed.piece;
            let (start, end) = (placed.start, placed.end);
            words.push((piece, Word { start, end, ..word }));
        }
    }
    // The first word of a phrase tends to get the end of the one before, and stays there alone
    // when a long silence separates them. Without a mark after it, it was said with the second.
    if let [(first_piece, first), (second_piece, second), ..] = words.as_mut_slice()
        && first_piece != second_piece
        && first.text.ends_with(char::is_alphanumeric)
    {
        let duration = first.end - first.start;
        first.start = (second.start - duration).max(timeline.start_of(*second_piece));
        first.end = second.start;
        *first_piece = *second_piece;
    }
    words
}

/// A segment lasts from its first word to its last one. `None` when there are no words.
fn segment(words: Vec<Word>) -> Option<TranscriptSegment> {
    let start = round_ms(words.first()?.start);
    let end = round_ms(words.last()?.end);
    let text: String = words.iter().map(|word| word.text.as_str()).collect();
    Some(TranscriptSegment {
        start,
        end,
        text: text.trim().to_owned(),
        words: words
            .into_iter()
            .map(|word| TranscriptWord {
                word: word.text.trim().to_owned(),
                start: round_ms(word.start),
                end: round_ms(word.end),
                probability: round_to(word.probability, 3),
            })
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::VAD_WINDOW;

    fn word(text: &str, start: f64, end: f64) -> Word {
        Word {
            text: text.into(),
            start,
            end,
            probability: 0.987_65,
        }
    }

    /// Speech in the seconds 0 to 2 and 12 to 14, about: joined, the second part starts at 2.8 s.
    fn timeline() -> Timeline {
        let windows = |seconds: f64| (seconds * 16_000.0) as usize / VAD_WINDOW;
        let mut probabilities = vec![0.9; windows(2.0)];
        probabilities.resize(windows(12.0), 0.0);
        probabilities.resize(windows(14.0), 0.9);
        Timeline::new(&probabilities, probabilities.len() * VAD_WINDOW)
    }

    #[test]
    fn a_phrase_over_a_long_silence_becomes_two() {
        let phrase = vec![
            word(" Good", 0.2, 0.8),
            word(" night,", 0.8, 1.6),
            word(" and", 2.8, 3.2),
            word(" good", 3.2, 3.6),
            word(" luck.", 3.6, 4.4),
        ];
        let segments = segments(vec![phrase], &timeline());
        let texts: Vec<&str> = segments.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["Good night,", "and good luck."]);
        assert!(segments[0].end < 2.0 && segments[1].start > 11.5);
        for segment in &segments {
            assert_eq!(segment.start, segment.words[0].start);
            assert_eq!(segment.end, segment.words.last().unwrap().end);
        }
    }

    #[test]
    fn a_first_word_is_not_left_alone_before_a_long_silence() {
        let before = vec![word(" Good", 0.2, 0.8), word(" night.", 0.8, 1.8)];
        let after = vec![word(" But", 1.8, 2.1), word(" he", 3.0, 3.2)];
        let found = segments(vec![before.clone(), after], &timeline());
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].text, "But he");
        let words = &found[1].words;
        assert!(words[0].start > 11.5 && words[0].end - words[0].start > 0.25);
        assert_eq!(words[0].end, words[1].start);

        let answer = vec![word(" Yes.", 1.8, 2.1), word(" He", 3.0, 3.2)];
        let found = segments(vec![before, answer], &timeline());
        let texts: Vec<&str> = found.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["Good night.", "Yes.", "He"]);
    }

    #[test]
    fn words_are_trimmed_and_rounded() {
        let segments = segments(vec![vec![word(" gonna", 0.123_456, 0.5)]], &timeline());
        let word = &segments[0].words[0];
        assert_eq!(word.word, "gonna");
        assert_eq!((word.start, word.probability), (0.123, 0.988));
    }

    #[test]
    fn no_words_no_segments() {
        assert!(segments(vec![], &timeline()).is_empty());
        assert!(segments(vec![vec![]], &timeline()).is_empty());
    }
}
