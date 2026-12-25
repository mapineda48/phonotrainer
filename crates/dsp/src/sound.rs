//! Samples placed in time.

use pt_domain::Audio;
use serde::{Deserialize, Serialize};

/// A stretch of a recording, in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct TimeSpan {
    pub start: f64,
    pub end: f64,
}

impl TimeSpan {
    pub const fn new(start: f64, end: f64) -> Self {
        Self { start, end }
    }

    pub fn duration(self) -> f64 {
        self.end - self.start
    }
}

/// Borrowed mono samples on the clock of the recording they come from.
///
/// It keeps the time of its first sample apart from its start, as Praat does: an excerpt starts
/// wherever it was cut, not where a sample happens to begin.
#[derive(Clone, Copy, Debug)]
pub struct Sound<'a> {
    pub(crate) samples: &'a [f32],
    /// Seconds between samples.
    pub(crate) period: f64,
    /// Time of the center of the first sample.
    pub(crate) first_sample: f64,
    span: TimeSpan,
}

impl<'a> Sound<'a> {
    pub fn new(samples: &'a [f32], sample_rate: u32) -> Self {
        Self::starting_at(samples, sample_rate, 0.0)
    }

    /// Samples whose first one begins at `start` seconds of the recording.
    pub fn starting_at(samples: &'a [f32], sample_rate: u32, start: f64) -> Self {
        let rate = f64::from(sample_rate);
        Self {
            samples,
            period: 1.0 / rate,
            first_sample: start + 0.5 / rate,
            span: TimeSpan::new(start, start + samples.len() as f64 / rate),
        }
    }

    pub fn span(&self) -> TimeSpan {
        self.span
    }

    /// The part between two times, on the same clock. `None` when no sample falls inside.
    pub fn part(&self, from: f64, to: f64) -> Option<Sound<'a>> {
        let from = from.max(self.span.start);
        let to = to.min(self.span.end);
        let first = ((from - self.first_sample) / self.period).ceil().max(0.0) as usize;
        let last = ((to - self.first_sample) / self.period).floor();
        if last < 0.0 {
            return None;
        }
        let end = (last as usize + 1).min(self.samples.len());
        if first >= end {
            return None;
        }
        Some(Self {
            samples: &self.samples[first..end],
            period: self.period,
            first_sample: self.first_sample + first as f64 * self.period,
            span: TimeSpan::new(from, to),
        })
    }
}

impl<'a> From<&'a Audio> for Sound<'a> {
    fn from(audio: &'a Audio) -> Self {
        Self::new(&audio.samples, audio.sample_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_keeps_the_clock_of_the_recording() {
        let samples: Vec<f32> = (0..100).map(|i| i as f32).collect();
        let sound = Sound::starting_at(&samples, 100, 2.0);
        // Sample centers lie at 2.005, 2.015, …
        let part = sound.part(2.1, 2.2).unwrap();
        assert_eq!(part.samples, &samples[10..20]);
        assert!((part.first_sample - 2.105).abs() < 1e-12);
        assert_eq!(part.span(), TimeSpan::new(2.1, 2.2));
    }

    #[test]
    fn a_part_is_clipped_to_the_sound() {
        let samples = [0.0; 100];
        let sound = Sound::new(&samples, 100);
        assert_eq!(sound.part(-1.0, 9.0).unwrap().samples.len(), 100);
        assert!(sound.part(1.5, 2.0).is_none());
        assert!(sound.part(-2.0, -1.0).is_none());
        assert!(sound.part(0.501, 0.502).is_none());
    }
}
