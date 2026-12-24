//! The prosody of a recording: F0 with a range adapted to each speaker turn, statistics and
//! final contour of a phrase, intonation units, prominence of each word, and rhythm.

mod contour;
mod prominence;
mod rhythm;
mod units;

use pt_domain::{
    analysis::F0Stats,
    num::{round_ms, round_to},
};
use rayon::prelude::*;

pub use contour::{contour_of_slope, fold_octave_errors};
pub use prominence::most_prominent;
pub use rhythm::{RhythmWord, rhythm, rhythm_summary};
pub use units::{split_units, unit_type};

use crate::{
    Sound, TimeSpan,
    numeric::{Sorted, interpolate, mean, semitones_between},
    praat::{AnalysisError, Intensity, IntensityFrame, Pitch, PitchFrame, PitchParams},
};

/// Seconds between the frames of every track.
pub const TIME_STEP: f64 = 0.01;

/// First pass: wide enough for a bass and for a cartoon child, whose voice spends much of its
/// time above the usual ceiling of 400 Hz.
pub const WIDE_RANGE: F0Range = F0Range {
    floor_hz: 50.0,
    ceiling_hz: 800.0,
};
/// Sets the window of the intensity: 6.4 periods, 98 ms.
const INTENSITY_MIN_PITCH_HZ: f64 = 65.0;

// Second pass, per turn: Hirst's rule from the Momel/INTSINT plugin of Praat (Hirst 2007), a
// floor of 0.75·q25 and a ceiling of 1.5·q75 of the first pass. Per turn and not per file: next
// to several high voices, the floor of a whole file lies above a low one and erases it.
const RANGE_FLOOR_FACTOR: f64 = 0.75;
const RANGE_CEILING_FACTOR: f64 = 1.5;
/// Voiced frames (0.3 s) before the quantiles of a turn are trusted.
const MIN_VOICED_FOR_RANGE: usize = 30;
/// Fewer voiced frames than this (0.1 s) say nothing about a pitch range.
pub(crate) const MIN_VOICED_FOR_RANGE_STATS: usize = 10;

/// Limits between which F0 is looked for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct F0Range {
    pub floor_hz: f64,
    pub ceiling_hz: f64,
}

/// The range adapted to one speaker turn, to a tenth of a hertz.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TurnRange {
    pub turn: TimeSpan,
    pub range: F0Range,
}

/// A word as the measures of this module need it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpokenWord<'a> {
    /// As transcribed, punctuation included.
    pub text: &'a str,
    pub start: f64,
    pub end: f64,
    /// How many phones the dictionary gives it.
    pub canonical_phones: usize,
}

/// The pitch and intensity of a recording, and what is read from them.
#[derive(Clone, Debug)]
pub struct Prosody {
    pitch: Vec<PitchFrame>,
    intensity: Vec<IntensityFrame>,
    ranges: Vec<TurnRange>,
}

impl Prosody {
    /// Measures the sound, adapting the F0 range to each of its speaker turns (the phrases of
    /// the transcript). What lies outside every turn keeps the wide range.
    pub fn analyze(sound: &Sound<'_>, turns: &[TimeSpan]) -> Result<Self, AnalysisError> {
        let (pitch, intensity) = rayon::join(
            || track(sound, WIDE_RANGE),
            || Intensity::analyze(sound, INTENSITY_MIN_PITCH_HZ, TIME_STEP),
        );
        let mut prosody = Self {
            pitch: pitch?,
            intensity: intensity?.frames,
            ranges: Vec::new(),
        };
        let retracked: Vec<_> = turns
            .par_iter()
            .map(|turn| retrack(sound, within(&prosody.pitch, *turn), *turn))
            .collect();
        for (turn, (range, frames)) in turns
            .iter()
            .zip(retracked)
            .filter_map(|(t, r)| Some((t, r?)))
        {
            let first = prosody.pitch.partition_point(|f| f.time < turn.start);
            prosody.pitch[first..first + frames.len()].copy_from_slice(&frames);
            prosody.ranges.push(TurnRange { turn: *turn, range });
        }
        Ok(prosody)
    }

    /// Measures a sound in which only one person speaks.
    pub fn analyze_one_turn(sound: &Sound<'_>) -> Result<Self, AnalysisError> {
        Self::analyze(sound, &[sound.span()])
    }

    /// Known tracks instead of a measured sound.
    #[cfg(test)]
    pub(crate) fn from_tracks(
        pitch: Vec<PitchFrame>,
        intensity: Vec<IntensityFrame>,
        ranges: Vec<TurnRange>,
    ) -> Self {
        Self {
            pitch,
            intensity,
            ranges,
        }
    }

    pub fn pitch(&self) -> &[PitchFrame] {
        &self.pitch
    }

    pub fn intensity(&self) -> &[IntensityFrame] {
        &self.intensity
    }

    /// The turns with a range of their own, in the order they were given.
    pub fn ranges(&self) -> &[TurnRange] {
        &self.ranges
    }

    /// The F0 range in force in the middle of a span.
    pub fn range_over(&self, span: TimeSpan) -> F0Range {
        let middle = (span.start + span.end) / 2.0;
        self.ranges
            .iter()
            .find(|r| r.turn.start <= middle && middle <= r.turn.end)
            .map_or(WIDE_RANGE, |r| r.range)
    }

    /// Time and F0 in hertz every 10 ms, unvoiced gaps interpolated. Empty without voicing.
    pub fn f0_track(&self, span: TimeSpan) -> Vec<(f64, f64)> {
        let frames = within(&self.pitch, span);
        let voiced: Vec<(f64, f64)> = frames
            .iter()
            .filter_map(|f| Some((f.time, f.f0?)))
            .collect();
        frames
            .iter()
            .filter_map(|f| {
                let hz = interpolate(&voiced, f.time)?;
                Some((round_ms(f.time), round_to(hz, 1)))
            })
            .collect()
    }

    pub fn stats(&self, span: TimeSpan) -> F0Stats {
        let range = self.range_over(span);
        let voiced = self.voiced_hz(span);
        let mut stats = F0Stats {
            mean: None,
            range: None,
            final_contour: contour_of_slope(None),
            range_st: None,
            final_slope_st: None,
            f0_floor: Some(range.floor_hz),
            f0_ceiling: Some(range.ceiling_hz),
        };
        if voiced.len() < 3 {
            return stats;
        }
        let slope = self.final_slope(span);
        stats.mean = mean(&voiced).map(|hz| round_to(hz, 1));
        stats.final_contour = contour_of_slope(slope);
        stats.final_slope_st = slope.map(|st| round_to(st, 1));
        if voiced.len() >= MIN_VOICED_FOR_RANGE_STATS {
            let voiced = Sorted::new(voiced);
            if let (Some(low), Some(high)) = (voiced.percentile(5.0), voiced.percentile(95.0)) {
                stats.range = Some(round_to(high - low, 1));
                stats.range_st = Some(round_to(semitones_between(low, high), 1));
            }
        }
        stats
    }

    fn voiced_hz(&self, span: TimeSpan) -> Vec<f64> {
        within(&self.pitch, span)
            .iter()
            .filter_map(|f| f.f0)
            .collect()
    }
}

fn track(sound: &Sound<'_>, range: F0Range) -> Result<Vec<PitchFrame>, AnalysisError> {
    let params = PitchParams {
        time_step: TIME_STEP,
        floor_hz: range.floor_hz,
        ceiling_hz: range.ceiling_hz,
    };
    Ok(Pitch::analyze(sound, &params)?.frames)
}

/// Tracks one turn again within its own range and gives its frames the new values. `None` when
/// the turn has too little voicing to know its range, or is too short to analyze.
fn retrack(
    sound: &Sound<'_>,
    first_pass: &[PitchFrame],
    turn: TimeSpan,
) -> Option<(F0Range, Vec<PitchFrame>)> {
    let voiced: Vec<f64> = fold_octave_errors(first_pass)
        .iter()
        .filter_map(|f| f.f0)
        .collect();
    if voiced.len() < MIN_VOICED_FOR_RANGE {
        return None;
    }
    let voiced = Sorted::new(voiced);
    let range = F0Range {
        floor_hz: (RANGE_FLOOR_FACTOR * voiced.percentile(25.0)?).max(WIDE_RANGE.floor_hz),
        ceiling_hz: (RANGE_CEILING_FACTOR * voiced.percentile(75.0)?).min(WIDE_RANGE.ceiling_hz),
    };
    if range.ceiling_hz <= range.floor_hz {
        return None;
    }
    // The analysis window needs three periods of context.
    let pad = 3.0 / range.floor_hz;
    let part = sound.part(turn.start - pad, turn.end + pad)?;
    let tracked = track(&part, range).ok()?;
    let (first, last) = (tracked.first()?.time, tracked.len() - 1);
    let frames = first_pass
        .iter()
        .map(|frame| {
            let nearest = ((frame.time - first) / TIME_STEP).round_ties_even();
            PitchFrame {
                time: frame.time,
                f0: tracked[(nearest.max(0.0) as usize).min(last)].f0,
            }
        })
        .collect();
    let rounded = F0Range {
        floor_hz: round_to(range.floor_hz, 1),
        ceiling_hz: round_to(range.ceiling_hz, 1),
    };
    Some((rounded, frames))
}

/// Something measured at one moment.
pub(crate) trait Timed {
    fn time(&self) -> f64;
}

impl Timed for PitchFrame {
    fn time(&self) -> f64 {
        self.time
    }
}

impl Timed for IntensityFrame {
    fn time(&self) -> f64 {
        self.time
    }
}

/// The frames of a span, both ends included.
pub(crate) fn within<T: Timed>(frames: &[T], span: TimeSpan) -> &[T] {
    let end = frames.partition_point(|f| f.time() <= span.end);
    let start = frames.partition_point(|f| f.time() < span.start).min(end);
    &frames[start..end]
}

#[cfg(test)]
mod tests;
