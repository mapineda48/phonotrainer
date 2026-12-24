//! Which words stand out in a phrase.

use pt_domain::num::round_to;

use super::{Prosody, SpokenWord, within};
use crate::{
    TimeSpan,
    numeric::{Sorted, semitones_between},
};

/// The three cues of prominence, one value per word.
pub(super) struct Cues {
    /// Semitones above the low F0 of the phrase.
    pub(super) height_st: Vec<f64>,
    /// Decibels above the quiet floor of the phrase.
    pub(super) loudness_db: Vec<f64>,
    /// Seconds per phone: prominent words are lengthened.
    pub(super) lengthening_s: Vec<f64>,
}

impl Prosody {
    pub(super) fn prominence_cues(&self, words: &[SpokenWord<'_>]) -> Option<Cues> {
        let phrase = TimeSpan::new(words.first()?.start, words.last()?.end);
        let hz_percentile = |span: TimeSpan, percent: f64| {
            let voiced = self.voiced_hz(span);
            (voiced.len() >= 2).then(|| Sorted::new(voiced).percentile(percent))?
        };
        let decibels = |span: TimeSpan| within(&self.intensity, span).iter().map(|f| f.db);

        // Both references come from the whole phrase, pauses included, so that even its lowest
        // word scores above zero.
        let low_hz = hz_percentile(phrase, 5.0);
        let quiet_db = Sorted::new(decibels(phrase).collect()).percentile(10.0);
        let span = |word: &SpokenWord<'_>| TimeSpan::new(word.start, word.end);
        Some(Cues {
            height_st: words
                .iter()
                .map(|word| {
                    // Not the maximum: a frame an octave off would decide it.
                    let high_hz = hz_percentile(span(word), 90.0);
                    low_hz
                        .zip(high_hz)
                        .map_or(0.0, |(low, high)| semitones_between(low, high).max(0.0))
                })
                .collect(),
            loudness_db: words
                .iter()
                .map(|word| {
                    let loudest = decibels(span(word)).reduce(f64::max);
                    quiet_db
                        .zip(loudest)
                        .map_or(0.0, |(quiet, loudest)| (loudest - quiet).max(0.0))
                })
                .collect(),
            lengthening_s: words
                .iter()
                .map(|word| (word.end - word.start).max(0.0) / word.canonical_phones.max(1) as f64)
                .collect(),
        })
    }

    /// How much each word of a phrase stands out, 0 to 1, where 1 is the most prominent: the
    /// product of its pitch height, loudness and lengthening relative to the phrase.
    pub fn prominence(&self, words: &[SpokenWord<'_>]) -> Vec<f64> {
        let Some(cues) = self.prominence_cues(words) else {
            return Vec::new();
        };
        let highest = |values: &[f64]| values.iter().copied().fold(0.0, f64::max);
        let mut scores = vec![1.0; words.len()];
        for cue in [cues.height_st, cues.loudness_db, cues.lengthening_s] {
            let top = highest(&cue);
            // A cue that is flat over the phrase says nothing.
            if top > 0.0 {
                for (score, value) in scores.iter_mut().zip(cue) {
                    *score *= value / top;
                }
            }
        }
        let top = highest(&scores);
        if top <= 0.0 {
            return vec![0.0; words.len()];
        }
        scores.iter().map(|s| round_to(s / top, 3)).collect()
    }
}

/// Index of the highest prominence, the first of equals. `None` when no word stands out.
pub fn most_prominent(prominence: &[f64]) -> Option<usize> {
    let mut best = None;
    let mut top = 0.0;
    for (index, value) in prominence.iter().enumerate() {
        if *value > top {
            top = *value;
            best = Some(index);
        }
    }
    best
}
