//! Loudness every few milliseconds, in dB above the threshold of hearing.

use std::f64::consts::PI;

use rayon::prelude::*;

use super::{AnalysisError, FrameGrid};
use crate::Sound;

/// Squared pressure of the threshold of hearing, in Pa².
const HEARING_THRESHOLD_PA2: f64 = 2.0e-5 * 2.0e-5;
/// What digital silence measures.
const SILENCE_DB: f64 = -300.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IntensityFrame {
    pub time: f64,
    pub db: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Intensity {
    pub frames: Vec<IntensityFrame>,
}

impl Intensity {
    /// Praat's "To Intensity...", mean pressure subtracted. The window lasts 6.4 periods of
    /// `minimum_pitch_hz`, enough to smooth the pulses of a voice that low.
    pub fn analyze(
        sound: &Sound<'_>,
        minimum_pitch_hz: f64,
        time_step: f64,
    ) -> Result<Self, AnalysisError> {
        let window_duration = 2.0 * (3.2 * (1.0 / minimum_pitch_hz));
        let half_duration = 0.5 * window_duration;
        let grid = FrameGrid::fit(sound, window_duration, time_step)?;
        let half = (half_duration / sound.period).floor() as usize;
        let window: Vec<f64> = (0..=2 * half)
            .map(|i| {
                let x = (i as f64 - half as f64) * sound.period / half_duration;
                bessel_i0((2.0 * PI * PI + 0.5) * (1.0 - x * x).max(0.0).sqrt())
            })
            .collect();

        let frames = (0..grid.len)
            .into_par_iter()
            .map(|frame| {
                let time = grid.time(frame);
                // Frame times often fall halfway between two samples, so the additions follow
                // Praat's order (its positions count from 1): rounding decides the sample.
                let position = (time - sound.first_sample) / sound.period + 1.0;
                let center = (position + 0.5).floor() as usize - 1;
                let first = center.saturating_sub(half);
                let last = (center + half).min(sound.samples.len() - 1);
                IntensityFrame {
                    time,
                    db: decibels(
                        &sound.samples[first..=last],
                        &window[first + half - center..],
                    ),
                }
            })
            .collect();
        Ok(Self { frames })
    }
}

/// Weighted mean square of the samples around their own mean, in dB.
fn decibels(samples: &[f32], window: &[f64]) -> f64 {
    let mean = lanes(samples, window, |x, _| x) / samples.len() as f64;
    let energy = lanes(samples, window, |x, w| (x - mean) * (x - mean) * w);
    let weight = lanes(samples, window, |_, w| w);
    let relative = energy / weight / HEARING_THRESHOLD_PA2;
    if relative < 1.0e-30 {
        SILENCE_DB
    } else {
        10.0 * relative.log10()
    }
}

/// Sum over samples and weights in eight interleaved sums, which the compiler can vectorize.
fn lanes(samples: &[f32], window: &[f64], term: impl Fn(f64, f64) -> f64) -> f64 {
    const LANES: usize = 8;
    let window = &window[..samples.len()];
    let (sample_blocks, sample_rest) = samples.as_chunks::<LANES>();
    let (window_blocks, window_rest) = window.as_chunks::<LANES>();
    let mut sums = [0.0; LANES];
    for (xs, ws) in sample_blocks.iter().zip(window_blocks) {
        for lane in 0..LANES {
            sums[lane] += term(f64::from(xs[lane]), ws[lane]);
        }
    }
    let rest: f64 = sample_rest
        .iter()
        .zip(window_rest)
        .map(|(x, w)| term(f64::from(*x), *w))
        .sum();
    sums.iter().sum::<f64>() + rest
}

/// Modified Bessel function of order 0 (Abramowitz & Stegun 9.8.1 and 9.8.2), for `x` ≥ 0.
fn bessel_i0(x: f64) -> f64 {
    let horner =
        |t: f64, coefficients: &[f64]| coefficients.iter().rev().fold(0.0, |s, c| s * t + c);
    if x < 3.75 {
        let t = (x / 3.75) * (x / 3.75);
        horner(
            t,
            &[
                1.0,
                3.515_622_9,
                3.089_942_4,
                1.206_749_2,
                0.265_973_2,
                0.036_076_8,
                0.004_581_3,
            ],
        )
    } else {
        let t = 3.75 / x;
        x.exp() / x.sqrt()
            * horner(
                t,
                &[
                    0.398_942_28,
                    0.013_285_92,
                    0.002_253_19,
                    -0.001_575_65,
                    0.009_162_81,
                    -0.020_577_06,
                    0.026_355_37,
                    -0.016_476_33,
                    0.003_923_77,
                ],
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sine_measures_its_mean_power() {
        // RMS 0.5/√2 Pa: 20·log10(0.35355 / 2e-5) = 84.95 dB.
        let samples: Vec<f32> = (0..16_000)
            .map(|i| (0.5 * (2.0 * PI * 200.0 * f64::from(i) / 16_000.0).sin()) as f32)
            .collect();
        let intensity = Intensity::analyze(&Sound::new(&samples, 16_000), 65.0, 0.01).unwrap();
        for frame in &intensity.frames {
            assert!((frame.db - 84.95).abs() < 0.01, "{frame:?}");
        }
    }

    #[test]
    fn a_constant_pressure_is_silence() {
        let samples = [0.25; 4000];
        let intensity = Intensity::analyze(&Sound::new(&samples, 16_000), 65.0, 0.01).unwrap();
        assert!(intensity.frames.iter().all(|f| f.db == SILENCE_DB));
    }

    #[test]
    fn a_sound_shorter_than_the_window_is_refused() {
        let samples = [0.0; 1500];
        let error = Intensity::analyze(&Sound::new(&samples, 16_000), 65.0, 0.01).unwrap_err();
        assert!(matches!(error, AnalysisError::TooShort { .. }));
    }
}
