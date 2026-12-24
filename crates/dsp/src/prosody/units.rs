//! Intonation units: sentence-sized stretches, and the contour their type calls for.

use pt_domain::{
    analysis::{Contour, IntonationUnit, UnitType},
    num::{round_ms, round_to},
};

use super::{Prosody, SpokenWord, contour_of_slope};
use crate::TimeSpan;

/// The span of an aligned word ends at the peak of its last phone, before the voicing where the
/// final rise or fall happens. This much more is read, short of the next word and of the phrase.
const TAIL_PAD_S: f64 = 0.10;
/// Rising statements shorter than this ("Okay.", "Of course.") are backchannels, not uptalk.
const UPTALK_MIN_WORDS: usize = 3;

const WH_WORDS: [&str; 11] = [
    "what", "when", "where", "who", "whom", "whose", "which", "why", "how", "whaddya", "whatcha",
];
/// Discourse markers that may open a question without deciding its type ("So, why not?").
const OPENERS: [&str; 19] = [
    "oh", "well", "so", "and", "but", "okay", "ok", "hey", "uh", "um", "now", "yeah", "look",
    "dude", "man", "alright", "right", "then", "or",
];
const ABBREVIATIONS: [&str; 9] = [
    "mr.", "mrs.", "ms.", "dr.", "st.", "jr.", "sr.", "vs.", "etc.",
];

/// How a word closes a sentence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Terminal {
    Period,
    Question,
    Exclamation,
    Ellipsis,
}

fn without_closing_quotes(word: &str) -> &str {
    word.trim_end_matches(['"', '\'', ')', ']', '”', '’', '»'])
}

fn terminal(word: &str) -> Option<Terminal> {
    let word = without_closing_quotes(word);
    if word.ends_with("...") || word.ends_with('…') {
        Some(Terminal::Ellipsis)
    } else if word.ends_with('?') || word.ends_with("?!") {
        Some(Terminal::Question)
    } else if word.ends_with('!') {
        Some(Terminal::Exclamation)
    } else {
        let stem = word.strip_suffix('.')?;
        let abbreviation =
            stem.contains('.') || ABBREVIATIONS.contains(&word.to_lowercase().as_str());
        (!abbreviation).then_some(Terminal::Period)
    }
}

/// First and last word of every unit, in order.
pub fn split_units<'a>(words: impl IntoIterator<Item = &'a str>) -> Vec<(usize, usize)> {
    let mut units = Vec::new();
    let mut start = 0;
    let mut count = 0;
    for (index, word) in words.into_iter().enumerate() {
        count = index + 1;
        if terminal(word).is_some() {
            units.push((start, index));
            start = count;
        }
    }
    if start < count {
        units.push((start, count - 1));
    }
    units
}

/// What kind of sentence the words of a unit make, from their punctuation and question words.
pub fn unit_type(words: &[&str]) -> UnitType {
    match words.last().and_then(|word| terminal(word)) {
        None | Some(Terminal::Ellipsis) => return UnitType::Incomplete,
        Some(Terminal::Period) => return UnitType::Statement,
        Some(Terminal::Exclamation) => return UnitType::Exclamation,
        Some(Terminal::Question) => {}
    }
    for (index, word) in words.iter().enumerate() {
        let letters: String = word
            .to_lowercase()
            .chars()
            .filter(|c| c.is_ascii_lowercase() || *c == '\'')
            .collect();
        // Someone addressed first ("Randy, what?") does not decide the type either.
        let addressed = index + 1 < words.len() && without_closing_quotes(word).ends_with(',');
        if letters.is_empty() || addressed || OPENERS.contains(&letters.as_str()) {
            continue;
        }
        let stem = letters.split('\'').next().unwrap_or_default();
        return if WH_WORDS.contains(&stem) {
            UnitType::WhQuestion
        } else {
            UnitType::YesNoQuestion
        };
    }
    UnitType::YesNoQuestion
}

fn expected_contour(kind: UnitType) -> Option<Contour> {
    match kind {
        UnitType::Statement | UnitType::WhQuestion => Some(Contour::Falling),
        UnitType::YesNoQuestion => Some(Contour::Rising),
        UnitType::Exclamation | UnitType::Incomplete => None,
    }
}

impl Prosody {
    /// Splits the words of a phrase into units at their punctuation and reads the final contour
    /// of each against the one its type calls for. Nothing is read past `phrase_end`, where the
    /// next speaker may start.
    pub fn intonation_units(
        &self,
        words: &[SpokenWord<'_>],
        phrase_end: Option<f64>,
    ) -> Vec<IntonationUnit> {
        split_units(words.iter().map(|w| w.text))
            .into_iter()
            .map(|(first, last)| {
                let unit = &words[first..=last];
                let texts: Vec<&str> = unit.iter().map(|w| w.text).collect();
                let (start, end) = (words[first].start, words[last].end);
                let mut stop = end + TAIL_PAD_S;
                if let Some(next) = words.get(last + 1) {
                    stop = stop.min(next.start);
                }
                if let Some(phrase_end) = phrase_end.filter(|e| *e > start) {
                    stop = stop.min(phrase_end);
                }
                let slope = self.final_slope(TimeSpan::new(start, stop));
                let contour = contour_of_slope(slope);
                let kind = unit_type(&texts);
                let expected = expected_contour(kind);
                IntonationUnit {
                    start: round_ms(start),
                    end: round_ms(end),
                    words: (first, last),
                    text: texts.join(" "),
                    kind,
                    final_contour: contour,
                    final_slope_st: slope.map(|st| round_to(st, 1)),
                    expected_contour: expected,
                    matches_expected: expected.map(|e| e == contour),
                    uptalk: kind == UnitType::Statement
                        && contour == Contour::Rising
                        && unit.len() >= UPTALK_MIN_WORDS,
                }
            })
            .collect()
    }
}
