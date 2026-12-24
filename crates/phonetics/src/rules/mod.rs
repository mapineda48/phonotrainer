//! Connected-speech phenomena, read off the difference between what was expected and what was
//! said. Every deviation is read as something native speakers do, never as a mistake.

mod boundary;
mod contractions;
mod weak_forms;
mod within_word;

use std::collections::BTreeSet;

use indexmap::IndexMap;
use pt_domain::{
    LinkType, Phenomenon, Phone, TimedPhone,
    analysis::{Segment, Word as DocumentWord},
};

pub use contractions::Contraction;

use crate::{
    arpabet::ArpabetSymbol,
    canonical::{Pronunciation, clean_word},
    diff::{self, Op},
};

/// Below this share of the word's duration, what was heard is most likely a scrap of silence,
/// laughter or a neighbor.
const MIN_COVERAGE: f64 = 0.30;

/// What the rules read of a word.
#[derive(Clone, Copy, Debug)]
pub struct SpokenWord<'a> {
    /// As transcribed: its punctuation tells where a sentence ends.
    pub text: &'a str,
    pub start: f64,
    pub end: f64,
    /// Empty when there is nothing to compare against (a bare symbol): the word gets no labels.
    pub canonical: &'a [TimedPhone],
    pub realized: &'a [TimedPhone],
    /// `None` for a word out of the vocabulary: its dictionary form is a guess, not a reference.
    pub citation: Option<Citation>,
}

/// The dictionary form, as far as the rules need it. An aligned canonical may already hold the
/// process a rule looks for (espeak writes button as bʌʔn̩ and camera as kæmɹə), and only the
/// dictionary can tell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Citation {
    pub syllables: usize,
    pub has_t_or_d: bool,
}

impl Citation {
    /// `None` when the pronunciation is a guess, which is no reference to measure against.
    pub fn of(pronunciation: &Pronunciation) -> Option<Self> {
        if pronunciation.out_of_vocabulary {
            return None;
        }
        let phones = &pronunciation.phones;
        Some(Self {
            syllables: phones.iter().filter(|p| p.stress.is_some()).count(),
            has_t_or_d: phones
                .iter()
                .any(|p| matches!(p.symbol, ArpabetSymbol::T | ArpabetSymbol::D)),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setting {
    /// The first word starts an utterance, where an h never drops.
    pub starts_utterance: bool,
    /// The recognizer writes unreleased stops, so a /t/ it does not write really is gone. For one
    /// that does not, a /t/ missing after a vowel was most likely held.
    pub hears_unreleased: bool,
}

impl Default for Setting {
    fn default() -> Self {
        Self {
            starts_utterance: true,
            hears_unreleased: true,
        }
    }
}

/// What was found in a word and at its boundary with the next one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Labels {
    /// From the expected phones to the ones heard.
    pub ops: Vec<Op>,
    pub phenomena: BTreeSet<Phenomenon>,
    /// How the word runs into the next one.
    pub link: Option<LinkType>,
    pub contraction: Option<Contraction>,
    /// Too little was heard to compare.
    pub low_confidence: bool,
}

/// Label the words of a segment, in order.
pub fn detect(words: &[SpokenWord<'_>], setting: Setting) -> Vec<Labels> {
    let words: Vec<Word<'_>> = words.iter().map(|&word| Word::new(word)).collect();
    (0..words.len())
        .map(|i| label(&words, i, setting))
        .collect()
}

fn label(words: &[Word<'_>], i: usize, setting: Setting) -> Labels {
    let word = &words[i];
    let previous = i.checked_sub(1).map(|i| &words[i]);
    let next = words.get(i + 1);

    // A label read off the diff of a word barely heard would describe silence, not speech.
    let mut phenomena = if word.barely_heard {
        BTreeSet::from([Phenomenon::WordElision])
    } else {
        within_word::labels(word, setting.hears_unreleased)
    };

    // The next word may explain what the word alone could not, so the boundary has the last word:
    // a /t/ that looked deleted was said there.
    let boundary = next
        .map(|next| boundary::judge(word, next))
        .unwrap_or_default();
    phenomena.retain(|label| !boundary.retracted.contains(label));
    phenomena.extend(boundary.added);

    let starts_utterance = setting.starts_utterance && i == 0;
    if !starts_utterance && weak_forms::drops_h(word) {
        phenomena.insert(Phenomenon::HDropping);
    }
    if weak_forms::elides_consonant(previous, word, next) {
        phenomena.insert(Phenomenon::FunctionElision);
    }

    // After the boundary: a palatal heard there is what gives "gotcha" away.
    let palatalized = phenomena.contains(&Phenomenon::Palatalization);
    let contraction = contractions::find(&words[i..], palatalized);
    if contraction.is_some() {
        phenomena.insert(Phenomenon::ContractionLex);
    }

    let comparable = !word.canonical.is_empty();
    if !comparable {
        phenomena.clear();
    }
    Labels {
        ops: word.ops.clone(),
        phenomena,
        link: boundary.link.filter(|_| comparable),
        contraction,
        low_confidence: word.barely_heard,
    }
}

/// How often each phenomenon was labeled, in the order they first appear.
pub fn count_phenomena(segments: &[Segment]) -> IndexMap<Phenomenon, u32> {
    let mut counts = IndexMap::new();
    let words = segments.iter().flat_map(|segment| &segment.words);
    for &phenomenon in words.flat_map(|word: &DocumentWord| &word.phenomena) {
        *counts.entry(phenomenon).or_default() += 1;
    }
    counts
}

/// A word and its alignment, which every rule reads and none changes.
#[derive(Debug)]
struct Word<'a> {
    spoken: SpokenWord<'a>,
    /// The text as the word tables list it.
    clean: String,
    canonical: Vec<Phone>,
    realized: Vec<Phone>,
    ops: Vec<Op>,
    /// Parallel to `canonical`: the phone heard in its place, `None` when it was left out.
    heard: Vec<Option<Phone>>,
    barely_heard: bool,
}

impl<'a> Word<'a> {
    fn new(spoken: SpokenWord<'a>) -> Self {
        let phones = |timed: &[TimedPhone]| timed.iter().map(|timed| timed.phone).collect();
        let realized: Vec<Phone> = phones(spoken.realized);
        let ops = diff::align(spoken.canonical, spoken.realized);
        let heard = ops
            .iter()
            .filter(|op| op.canonical().is_some())
            .map(|op| op.realized().map(|r| realized[r]))
            .collect();
        Self {
            clean: clean_word(spoken.text),
            canonical: phones(spoken.canonical),
            realized,
            ops,
            heard,
            barely_heard: barely_heard(&spoken),
            spoken,
        }
    }

    fn first_expected(&self) -> Option<Phone> {
        self.canonical.first().copied()
    }

    fn last_expected(&self) -> Option<Phone> {
        self.canonical.last().copied()
    }

    /// The phone heard in place of the last expected one.
    fn heard_last(&self) -> Option<Phone> {
        self.heard.last().copied().flatten()
    }

    /// Is the expected phone at `k` the stop of an /nt/ or /nd/ at the end of the word or before a
    /// vowel? There it does not flap: see [`nt_reduced`].
    fn is_nt_stop(&self, k: usize) -> bool {
        k > 0
            && self.canonical[k - 1] == Phone::N
            && is_t_or_d(self.canonical[k])
            && self.canonical.get(k + 1).is_none_or(|next| next.is_vowel())
    }

    fn ends_in_nt(&self) -> bool {
        self.canonical
            .len()
            .checked_sub(1)
            .is_some_and(|last| self.is_nt_stop(last))
    }

    fn ends_sentence(&self) -> bool {
        self.spoken
            .text
            .trim_end()
            .trim_end_matches(['"', '\'', '”', '’', ')'])
            .ends_with(['.', '?', '!'])
    }
}

/// Measured from the first phone to the last: a recognizer gives peaks of 20 to 40 ms, so adding
/// up their durations would undercount.
fn barely_heard(word: &SpokenWord<'_>) -> bool {
    let (Some(first), Some(last)) = (word.realized.first(), word.realized.last()) else {
        return true;
    };
    let duration = word.end - word.start;
    duration > 0.0 && (last.end - first.start) / duration < MIN_COVERAGE
}

fn is_t_or_d(phone: Phone) -> bool {
    matches!(phone, Phone::T | Phone::D)
}

/// /nt/ or /nd/ before a vowel: did the stop go and leave the n (twenty twɛni), or did both fuse
/// into a nasal flap (winter wɪɾ̃ɚ)? A recognizer without [ɾ̃] writes it as [nɾ] or [ɾ]. This is
/// never flapping, which stays the oral flap after a vowel: one label per /t/.
fn nt_reduced(heard_n: Option<Phone>, heard_stop: Option<Phone>) -> bool {
    let nasal = matches!(heard_n, Some(Phone::N | Phone::NasalFlap));
    match heard_stop {
        None => nasal,
        Some(stop) => stop.is_flap() && (nasal || heard_n.is_none()),
    }
}

#[cfg(test)]
mod tests;
