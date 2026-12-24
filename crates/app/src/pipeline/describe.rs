//! From the phones of a phrase to its entry in the document.

use pt_domain::{
    TimedPhone,
    analysis::{self, AlignedPhone, Segment},
    num::round_ms,
};
use pt_dsp::prosody::{self, Prosody, RhythmWord, most_prominent, rhythm};
use pt_phonetics::{
    align::Placement,
    diff::{assign_to_words, divergence},
    lexicon::word_class,
    rules::{self, Citation, Labels, Setting},
};

use super::phrase::{Acoustics, Phrase, Word};

/// Every phrase counts as the start of an utterance, and the recognizer tells a stop that is held
/// from one that is not there (its closures are labels of their own).
const SETTING: Setting = Setting {
    starts_utterance: true,
    hears_unreleased: true,
};

/// A word with the phones expected of it and the ones that were said.
struct SaidWord<'a> {
    word: &'a Word,
    canonical: &'a [TimedPhone],
    realized: Vec<TimedPhone>,
    window: (f64, f64),
}

/// `heard` holds the phrase's own phones only: see [`super::neighbors`].
pub(super) fn describe(phrase: &Phrase, heard: &Acoustics, prosody: &Prosody) -> Segment {
    let words = share_out(phrase, heard);
    let labels = label(&words);
    let spoken: Vec<_> = words.iter().map(SaidWord::for_prosody).collect();
    let prominence = prosody.prominence(&spoken);
    let rhythm = rhythm(words.iter().zip(&labels).map(|(word, labels)| RhythmWord {
        phones: &word.realized,
        low_confidence: labels.low_confidence,
    }));
    let span = phrase.span;
    let fallback = matches!(heard.alignment.placement, Placement::Uniform(_));
    Segment {
        start: span.start,
        end: span.end,
        text: phrase.text.clone(),
        f0_stats: prosody.stats(span),
        f0_track: prosody.f0_track(span),
        emphasis_word_idx: most_prominent(&prominence),
        prominence,
        word_classes: phrase
            .words
            .iter()
            .map(|word| word_class(&word.transcribed.word))
            .collect(),
        intonation_units: prosody.intonation_units(&spoken, Some(span.end)),
        rhythm,
        words: words
            .iter()
            .zip(&labels)
            .map(|(word, labels)| word.document(labels, fallback))
            .collect(),
    }
}

/// Gives every phone to the word in whose window it was said.
fn share_out<'a>(phrase: &'a Phrase, heard: &'a Acoustics) -> Vec<SaidWord<'a>> {
    let words = || phrase.words.iter().zip(&heard.alignment.words);
    let windows: Vec<(f64, f64)> = words()
        .map(|(word, canonical)| word_window(word, canonical))
        .collect();
    let realized = assign_to_words(&heard.phones, &windows);
    words()
        .zip(windows)
        .zip(realized)
        .map(|(((word, canonical), window), realized)| SaidWord {
            word,
            canonical,
            realized,
            window,
        })
        .collect()
}

/// When a word was said: from its first aligned phone to its last. One with nothing to pronounce
/// has only the times of the transcript.
fn word_window(word: &Word, canonical: &[TimedPhone]) -> (f64, f64) {
    match (canonical.first(), canonical.last()) {
        (Some(first), Some(last)) => (first.start, last.end),
        _ => (word.transcribed.start, word.transcribed.end),
    }
}

fn label(words: &[SaidWord<'_>]) -> Vec<Labels> {
    let words: Vec<_> = words
        .iter()
        .map(|said| rules::SpokenWord {
            text: &said.word.transcribed.word,
            start: said.window.0,
            end: said.window.1,
            canonical: said.canonical,
            realized: &said.realized,
            citation: Citation::of(&said.word.citation),
        })
        .collect();
    rules::detect(&words, SETTING)
}

impl SaidWord<'_> {
    fn for_prosody(&self) -> prosody::SpokenWord<'_> {
        prosody::SpokenWord {
            text: &self.word.transcribed.word,
            start: self.window.0,
            end: self.window.1,
            canonical_phones: self.canonical.len(),
        }
    }

    fn document(&self, labels: &Labels, alignment_fallback: bool) -> analysis::Word {
        let citation = &self.word.citation;
        let contraction = labels.contraction;
        analysis::Word {
            word: self.word.transcribed.word.clone(),
            start: round_ms(self.window.0),
            end: round_ms(self.window.1),
            canonical_ipa: ipa(self.canonical),
            canonical_aligned: aligned(self.canonical),
            realized_ipa: ipa(&self.realized),
            realized_aligned: aligned(&self.realized),
            // The recognizer's labels are phones of the inventory from the start, and none is
            // moved toward the canonical: there is no cleanup to show.
            realized_raw_ipa: String::new(),
            attracted_count: 0,
            diff_cost: divergence(&labels.ops, self.canonical, &self.realized),
            dict_ipa: citation.ipa(),
            oov: citation.out_of_vocabulary,
            canonical_text: self.word.spoken.clone(),
            no_canonical: self.canonical.is_empty(),
            phenomena: labels.phenomena.iter().copied().collect(),
            low_confidence: labels.low_confidence,
            boundary_link_next: labels.link.is_some(),
            boundary_link_type: labels.link,
            lexical_form: contraction.map(|c| c.form.to_owned()),
            lexical_expansion: contraction.map(|c| c.expansion.to_owned()),
            alignment_fallback,
            form: None,
            variant_labels: Vec::new(),
        }
    }
}

fn ipa(phones: &[TimedPhone]) -> String {
    phones.iter().map(|timed| timed.phone.symbol()).collect()
}

fn aligned(phones: &[TimedPhone]) -> Vec<AlignedPhone> {
    phones
        .iter()
        .map(|timed| AlignedPhone(timed.phone.symbol().to_owned(), timed.start, timed.end))
        .collect()
}
