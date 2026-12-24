//! Rhythm from the spacing of syllable nuclei.
//!
//! Approximate by construction: the recognizer gives phone peaks 20 to 40 ms wide, not
//! durations, so the usual measures of vowels and consonants (%V, ΔC, nPVI-V) cannot be taken.
//! What the peaks do place in time is each nucleus, and the interval from one to the next stands
//! in for a syllable. Its variability (nPVI, Varco) rises when stressed syllables stretch and
//! reduced ones shrink, but its values cannot be compared with published nPVI-V figures.

use pt_domain::{TimedPhone, analysis::Rhythm, num::round_to};

use crate::numeric::{compensated_sum, mean, population_std};

/// A longer interval between nuclei is a pause, not a syllable.
const MAX_INTERVAL_S: f64 = 0.5;
const METHOD: &str = "inter-nucleus intervals (CTC peaks)";

/// A word as the rhythm needs it.
#[derive(Clone, Copy, Debug)]
pub struct RhythmWord<'a> {
    /// The phones that were heard.
    pub phones: &'a [TimedPhone],
    /// Its phones are not to be trusted, so the rhythm starts again after it.
    pub low_confidence: bool,
}

/// `None` with fewer than two consecutive intervals.
pub fn rhythm<'a>(words: impl IntoIterator<Item = RhythmWord<'a>>) -> Option<Rhythm> {
    // Times of the nuclei, broken at pauses and unreliable words.
    let mut stretches: Vec<Vec<f64>> = vec![Vec::new()];
    for word in words {
        if word.low_confidence {
            stretches.push(Vec::new());
            continue;
        }
        for phone in word.phones {
            if !(phone.phone.is_vowel() || phone.phone.is_syllabic()) {
                continue;
            }
            let time = phone.midpoint();
            match stretches.last_mut() {
                Some(stretch) if stretch.last().is_none_or(|t| time - t <= MAX_INTERVAL_S) => {
                    stretch.push(time);
                }
                _ => stretches.push(vec![time]),
            }
        }
    }

    let mut intervals = Vec::new();
    let mut pair_terms = Vec::new();
    for stretch in &stretches {
        let own: Vec<f64> = stretch.windows(2).map(|t| t[1] - t[0]).collect();
        pair_terms.extend(
            own.windows(2)
                .map(|d| (d[1] - d[0]).abs() / ((d[1] + d[0]) / 2.0)),
        );
        intervals.extend(own);
    }
    let npvi = mean(&pair_terms)?;
    let mean_s = mean(&intervals)?;
    let sd_s = population_std(&intervals)?;
    Some(Rhythm {
        npvi: round_to(100.0 * npvi, 1),
        varco: (mean_s > 0.0).then(|| round_to(100.0 * sd_s / mean_s, 1)),
        n_intervals: intervals.len() as u32,
        n_pairs: pair_terms.len() as u32,
        mean_ms: round_to(1000.0 * mean_s, 1),
        sd_ms: round_to(1000.0 * sd_s, 1),
        approximate: true,
        method: METHOD.to_owned(),
    })
}

/// The rhythm of several phrases as one: nPVI weighted by its pairs, and Varco from the pooled
/// mean and variance of the intervals. `None` without phrases.
pub fn rhythm_summary<'a>(phrases: impl IntoIterator<Item = &'a Rhythm>) -> Option<Rhythm> {
    let phrases: Vec<&Rhythm> = phrases.into_iter().collect();
    if phrases.is_empty() {
        return None;
    }
    let n_pairs: u32 = phrases.iter().map(|r| r.n_pairs).sum();
    let n_intervals: u32 = phrases.iter().map(|r| r.n_intervals).sum();
    let over_intervals = |value: fn(&Rhythm) -> f64| {
        let weighted = phrases.iter().map(|r| value(r) * f64::from(r.n_intervals));
        compensated_sum(weighted) / f64::from(n_intervals)
    };
    let mean = over_intervals(|r| r.mean_ms);
    let mean_square = over_intervals(|r| r.sd_ms * r.sd_ms + r.mean_ms * r.mean_ms);
    let sd = (mean_square - mean * mean).max(0.0).sqrt();
    let npvi = compensated_sum(phrases.iter().map(|r| r.npvi * f64::from(r.n_pairs)));
    Some(Rhythm {
        npvi: round_to(npvi / f64::from(n_pairs), 1),
        varco: (mean > 0.0).then(|| round_to(100.0 * sd / mean, 1)),
        n_intervals,
        n_pairs,
        mean_ms: round_to(mean, 1),
        sd_ms: round_to(sd, 1),
        approximate: true,
        method: METHOD.to_owned(),
    })
}
