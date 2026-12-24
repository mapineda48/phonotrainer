//! From the decoder's tokens to phrases and words with their times.
//!
//! The rules are those of faster-whisper, which the dictionary, the numerals and the alignment
//! were tuned on: a word starts at a space or at a punctuation mark, and marks then join the word
//! they are written against ("well-known" is `well` and `-known`; "9.30." is `9` and `.30.`).

/// Seconds between two consecutive timestamp tokens.
pub(crate) const TIMESTAMP_STEP: f64 = 0.02;

/// Marks that join the word after them, and the word before them.
const OPENING: &str = "\"'“¿([{-";
const CLOSING: &str = "\"'.。,，!！?？:：”)]}、";
const PUNCTUATION: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";
const SENTENCE_ENDS: &str = ".。!！?？";
/// No typical word is longer, however slow the speech of a window measures.
const LONGEST_TYPICAL_WORD: f64 = 0.7;

/// What the decoder wrote, in order. Times are seconds from the start of the window.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Token {
    Time(f64),
    Text {
        /// A character may be split between tokens.
        bytes: Vec<u8>,
        probability: f64,
        /// When its sound ends, which is when that of the next token starts.
        end: f64,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Word {
    /// With the space before it, if the decoder wrote one.
    pub(crate) text: String,
    pub(crate) start: f64,
    pub(crate) end: f64,
    pub(crate) probability: f64,
}

impl Word {
    fn duration(&self) -> f64 {
        self.end - self.start
    }
}

/// What one window of audio gave.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Decoded {
    /// Never empty phrases.
    pub(crate) phrases: Vec<Vec<Word>>,
    /// Where the next window starts when this one ended in the middle of a phrase, which is then
    /// left out here. `None` when the whole window is done.
    pub(crate) resume: Option<f64>,
    /// How many tokens the phrases took. The rest belong to the phrase left out, or say nothing.
    pub(crate) read: usize,
}

/// `tokens` is the output for one window; `silent_since` says when the last word before the
/// window ended (negative, or zero at the start of the audio).
pub(crate) fn decode(tokens: &[Token], silent_since: f64) -> Decoded {
    let (spans, finished) = split_phrases(tokens);
    let tokens_read = spans.iter().map(|span| span.len()).sum();
    let mut phrases: Vec<TimedPhrase> = Vec::with_capacity(spans.len());
    let mut from = 0.0;
    for span in spans {
        let phrase = TimedPhrase::new(span, from);
        from = phrase.pieces.last().map_or(from, |piece| piece.end);
        phrases.push(phrase);
    }

    let typical = typical_duration(phrases.iter().flat_map(|phrase| &phrase.pieces));
    shorten_after_sentences(&mut phrases, 2.0 * typical);

    let mut silent_since = silent_since;
    let mut decoded = Decoded::default();
    for phrase in phrases {
        let (start, end) = (phrase.start, phrase.end);
        let mut words = join_marks(phrase.pieces);
        words.retain(|word| !word.text.trim().is_empty());
        shorten_at_edges(&mut words, start, end, silent_since, typical);
        if let Some(last) = words.last() {
            silent_since = last.end;
            decoded.read = tokens_read;
            decoded.phrases.push(words);
        }
    }
    if !finished {
        decoded.resume = decoded
            .phrases
            .last()
            .and_then(|words| words.last())
            .map(|word| word.end);
    }
    decoded
}

/// Cuts at each pair of timestamps. The flag is false when tokens are left after the last pair:
/// the window ended in the middle of a phrase, or the decoder wrote no pair at all.
fn split_phrases(tokens: &[Token]) -> (Vec<&[Token]>, bool) {
    let is_time = |index: usize| matches!(tokens.get(index), Some(Token::Time(_)));
    let closed = tokens.len() >= 2 && is_time(tokens.len() - 1) && !is_time(tokens.len() - 2);
    let mut cuts: Vec<usize> = (1..tokens.len())
        .filter(|&index| is_time(index) && is_time(index - 1))
        .collect();
    if cuts.is_empty() {
        return (vec![tokens], closed);
    }
    if closed {
        cuts.push(tokens.len());
    }
    let mut from = 0;
    let mut spans = Vec::with_capacity(cuts.len());
    for cut in cuts {
        spans.push(&tokens[from..cut]);
        from = cut;
    }
    (spans, closed)
}

/// A phrase before its punctuation marks join their words.
struct TimedPhrase {
    /// The decoder's own idea of its bounds, coarse but free of the pauses around it.
    start: Option<f64>,
    end: Option<f64>,
    pieces: Vec<Word>,
}

impl TimedPhrase {
    /// `from` is where the sound of the previous phrase ends.
    fn new(tokens: &[Token], from: f64) -> Self {
        let time = |token: Option<&Token>| match token {
            Some(&Token::Time(time)) => Some(time),
            _ => None,
        };
        Self {
            start: time(tokens.first()),
            end: time(tokens.last()).filter(|_| tokens.len() > 1),
            pieces: split_words(tokens, from),
        }
    }
}

/// Tokens that only mean something together.
struct Unit {
    text: String,
    tokens: usize,
    /// Of all its tokens.
    probability_sum: f64,
    end: f64,
}

/// Characters that whole tokens spell, whatever number of tokens each one takes.
fn split_characters(tokens: &[Token]) -> Vec<Unit> {
    let mut units: Vec<Unit> = Vec::new();
    let mut unread: Vec<u8> = Vec::new();
    let (mut count, mut probability_sum, mut last_end) = (0, 0.0, 0.0);
    for token in tokens {
        let Token::Text {
            bytes,
            probability,
            end,
        } = token
        else {
            continue;
        };
        unread.extend_from_slice(bytes);
        count += 1;
        probability_sum += probability;
        last_end = *end;
        if let Ok(text) = str::from_utf8(&unread) {
            units.push(Unit {
                text: text.to_owned(),
                tokens: count,
                probability_sum,
                end: last_end,
            });
            unread.clear();
            (count, probability_sum) = (0, 0.0);
        }
    }
    if count > 0 {
        units.push(Unit {
            text: String::from_utf8_lossy(&unread).into_owned(),
            tokens: count,
            probability_sum,
            end: last_end,
        });
    }
    units
}

/// Words and lone punctuation marks, each one starting where the one before it ends.
fn split_words(tokens: &[Token], from: f64) -> Vec<Word> {
    let mut units: Vec<Unit> = Vec::new();
    for unit in split_characters(tokens) {
        let starts_word = unit.text.starts_with(' ') || PUNCTUATION.contains(unit.text.trim());
        match units.last_mut() {
            Some(word) if !starts_word => {
                word.text.push_str(&unit.text);
                word.tokens += unit.tokens;
                word.probability_sum += unit.probability_sum;
                word.end = unit.end;
            }
            _ => units.push(unit),
        }
    }

    let mut start = from;
    units
        .into_iter()
        .map(|unit| {
            let end = unit.end.max(start);
            let word = Word {
                text: unit.text,
                start,
                end,
                probability: unit.probability_sum / unit.tokens as f64,
            };
            start = end;
            word
        })
        .collect()
}

/// Joins each mark to its word. The word keeps its own times: the sound "behind" a full stop is
/// the pause after it.
fn join_marks(pieces: Vec<Word>) -> Vec<Word> {
    let mut forward: Vec<Word> = Vec::with_capacity(pieces.len());
    for piece in pieces.into_iter().rev() {
        let opens = piece.text.starts_with(' ') && OPENING.contains(piece.text.trim());
        match forward.last_mut() {
            Some(next) if opens => next.text.insert_str(0, &piece.text),
            _ => forward.push(piece),
        }
    }

    let mut words: Vec<Word> = Vec::with_capacity(forward.len());
    for piece in forward.into_iter().rev() {
        match words.last_mut() {
            Some(word) if !word.text.ends_with(' ') && CLOSING.contains(piece.text.as_str()) => {
                word.text.push_str(&piece.text);
            }
            _ => words.push(piece),
        }
    }
    words
}

/// The median, which pauses hidden inside a few words do not move.
fn typical_duration<'a>(pieces: impl Iterator<Item = &'a Word>) -> f64 {
    let mut durations: Vec<f64> = pieces
        .map(Word::duration)
        .filter(|&duration| duration > 0.0)
        .collect();
    durations.sort_by(f64::total_cmp);
    let middle = durations.len() / 2;
    let median = match durations.as_slice() {
        [] => 0.0,
        all if all.len() % 2 == 1 => all[middle],
        all => f64::midpoint(all[middle - 1], all[middle]),
    };
    median.min(LONGEST_TYPICAL_WORD)
}

/// The first word of a sentence sometimes takes the pause before it: give the pause back.
fn shorten_after_sentences(phrases: &mut [TimedPhrase], longest: f64) {
    let mut after_sentence = false;
    for piece in phrases.iter_mut().flat_map(|phrase| &mut phrase.pieces) {
        let ends_sentence = SENTENCE_ENDS.contains(piece.text.as_str());
        if after_sentence && !ends_sentence && piece.duration() > longest {
            piece.start = piece.end - longest;
        }
        after_sentence = ends_sentence;
    }
}

/// The same for the words at both ends of a phrase, where the pauses between turns are. `start`
/// and `end` are the decoder's bounds of the phrase.
fn shorten_at_edges(
    words: &mut [Word],
    start: Option<f64>,
    end: Option<f64>,
    silent_since: f64,
    typical: f64,
) {
    let longest = 2.0 * typical;
    if let [first, rest @ ..] = words {
        let second = rest.first_mut();
        let both_long = second
            .as_ref()
            .is_some_and(|second| second.end - first.start > 2.0 * longest);
        if first.end - silent_since > 4.0 * typical && (first.duration() > longest || both_long) {
            if let Some(second) = second.filter(|second| second.duration() > longest) {
                let boundary = second.end - longest;
                first.end = boundary;
                second.start = boundary;
            }
            first.start = first.start.max(first.end - longest);
        }
        if let Some(start) = start.filter(|&s| s < first.end && s - 0.5 > first.start) {
            first.start = start.min(first.end - typical).max(first.start);
        }
    }
    if let Some(last) = words.last_mut()
        && let Some(end) = end.filter(|&e| e > last.start && e + 0.5 < last.end)
    {
        last.end = end.max(last.start + typical).min(last.end);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tokens of equal probability, each `(text, end)`; a text of `<0.50>` is a timestamp.
    fn tokens(written: &[(&str, f64)]) -> Vec<Token> {
        written
            .iter()
            .map(|&(text, end)| {
                let time = text.strip_prefix('<').and_then(|t| t.strip_suffix('>'));
                match time {
                    Some(time) => Token::Time(time.parse().unwrap()),
                    None => text_token(text.as_bytes(), 0.5, end),
                }
            })
            .collect()
    }

    fn text_token(bytes: &[u8], probability: f64, end: f64) -> Token {
        Token::Text {
            bytes: bytes.to_vec(),
            probability,
            end,
        }
    }

    fn texts(words: &[Word]) -> Vec<&str> {
        words.iter().map(|word| word.text.trim()).collect()
    }

    /// The words of one phrase whose tokens last 0.2 s each.
    fn words(written: &[&str]) -> Vec<Word> {
        let written: Vec<(&str, f64)> = written
            .iter()
            .enumerate()
            .map(|(index, text)| (*text, 0.2 * (index + 1) as f64))
            .collect();
        join_marks(split_words(&tokens(&written), 0.0))
    }

    #[test]
    fn words_are_the_ones_faster_whisper_gives() {
        for (written, expected) in [
            (
                &[" I", "'m", " gon", "na", " go", "."][..],
                &["I'm", "gonna", "go."][..],
            ),
            (&[" well", "-", "known"], &["well", "-known"]),
            (&[" 9", ".", "30", "."], &["9", ".30."]),
            (&[" 5", ",", "000", " people"], &["5", ",000", "people"]),
            (&[" 50", "%", " of"], &["50", "%", "of"]),
            (
                &[" said", ",", " \"", "Hello", ",\"", " she"],
                &["said,", "\"Hello,\"", "she"],
            ),
            (&[" (", "yes", ")", "."], &["(yes)."]),
            (&[" wait", "...", " what", "?", "!"], &["wait...", "what?!"]),
            (&["No", " space"], &["No", "space"]),
        ] {
            assert_eq!(texts(&words(written)), expected, "{written:?}");
        }
    }

    #[test]
    fn a_word_keeps_its_own_times_without_its_marks() {
        let words = words(&[" go", " home", ".", " Now"]);
        assert_eq!(texts(&words), ["go", "home.", "Now"]);
        assert!((words[1].start - 0.2).abs() < 1e-9 && (words[1].end - 0.4).abs() < 1e-9);
        // The pause behind the full stop belongs to nobody.
        assert!((words[2].start - 0.6).abs() < 1e-9);
    }

    #[test]
    fn a_character_split_between_tokens_is_read_whole() {
        // "é" is C3 A9, "™" is E2 84 A2.
        let tokens = [
            text_token(b" caf\xc3", 0.9, 0.2),
            text_token(b"\xa9", 0.5, 0.3),
            text_token(b" x\xe2", 1.0, 0.5),
            text_token(b"\x84", 1.0, 0.6),
            text_token(b"\xa2", 1.0, 0.7),
        ];
        let words = split_words(&tokens, 0.0);
        assert_eq!(texts(&words), ["café", "x™"]);
        assert!((words[0].probability - 0.7).abs() < 1e-9);
        assert_eq!(
            (words[0].end, words[1].start, words[1].end),
            (0.3, 0.3, 0.7)
        );
    }

    #[test]
    fn a_character_that_never_ends_does_not_lose_the_text() {
        let words = split_words(&[text_token(b" ok\xe2\x84", 0.4, 0.2)], 0.0);
        assert_eq!(texts(&words), ["ok\u{fffd}"]);
        assert!((words[0].probability - 0.4).abs() < 1e-9);
    }

    #[test]
    fn a_window_that_ends_in_silence_is_done() {
        let decoded = decode(
            &tokens(&[
                ("<0.00>", 0.0),
                (" Oh", 0.3),
                (" no", 0.6),
                (".", 0.8),
                ("<0.80>", 0.0),
                ("<1.00>", 0.0),
                (" Yes", 1.3),
                (".", 1.4),
                ("<1.40>", 0.0),
            ]),
            0.0,
        );
        assert_eq!(decoded.phrases.len(), 2);
        assert_eq!(texts(&decoded.phrases[0]), ["Oh", "no."]);
        assert_eq!(texts(&decoded.phrases[1]), ["Yes."]);
        assert_eq!((decoded.resume, decoded.read), (None, 9));
    }

    #[test]
    fn an_unfinished_phrase_is_left_for_the_next_window() {
        let decoded = decode(
            &tokens(&[
                ("<0.00>", 0.0),
                (" Oh", 0.3),
                (" no", 0.6),
                (".", 0.8),
                ("<0.80>", 0.0),
                ("<0.80>", 0.0),
                (" I", 1.0),
                (" thi", 1.2),
            ]),
            0.0,
        );
        assert_eq!(decoded.phrases.len(), 1);
        assert_eq!((decoded.resume, decoded.read), (Some(0.6), 5));
    }

    #[test]
    fn text_without_timestamps_is_one_phrase() {
        let decoded = decode(&tokens(&[(" Oh", 0.3), (" no", 0.6)]), 0.0);
        assert_eq!(decoded.phrases.len(), 1);
        assert_eq!(decoded.resume, Some(0.6));
    }

    #[test]
    fn no_text_gives_no_phrases() {
        for written in [
            &[][..],
            &[("<0.00>", 0.0)],
            &[("<0.00>", 0.0), ("<30.00>", 0.0)],
        ] {
            assert_eq!(decode(&tokens(written), 0.0), Decoded::default());
        }
        assert!(decode(&tokens(&[(" ", 0.5)]), 0.0).phrases.is_empty());
    }

    #[test]
    fn times_never_go_back() {
        let words = split_words(&tokens(&[(" a", 0.5), (" b", 0.3), (" c", 0.9)]), 0.1);
        assert!(words.iter().all(|word| word.start <= word.end));
        assert!(words.is_sorted_by(|a, b| a.end <= b.start));
    }

    #[test]
    fn the_first_word_gives_back_the_silence_before_it() {
        // The first token of a window starts with the window, here three seconds too early.
        let decoded = decode(
            &tokens(&[
                ("<3.00>", 0.0),
                (" Oh", 3.3),
                (" no", 3.6),
                (" not", 3.9),
                (" now", 4.2),
                (".", 4.4),
                ("<4.40>", 0.0),
            ]),
            0.0,
        );
        let first = &decoded.phrases[0][0];
        assert!(
            (first.start - 2.7).abs() < 1e-6 || first.start >= 2.7,
            "{first:?}"
        );
        assert!((first.end - 3.3).abs() < 1e-9);
    }

    #[test]
    fn a_word_after_a_full_stop_gives_back_the_pause() {
        let decoded = decode(
            &tokens(&[
                ("<0.00>", 0.0),
                (" Oh", 0.2),
                (" no", 0.4),
                (".", 0.5),
                (" It", 2.5),
                (" is", 2.7),
                (" me", 2.9),
                ("<3.00>", 0.0),
            ]),
            0.0,
        );
        let it = &decoded.phrases[0][2];
        assert_eq!(it.text, " It");
        assert!((it.start - 2.1).abs() < 1e-9, "{it:?}");
    }
}
