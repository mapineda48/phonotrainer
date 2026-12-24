//! Synthetic voices and rooms for the tests.

use std::f64::consts::TAU;

/// A glide from one frequency to another, with harmonics so that the pitch is clear.
pub(crate) fn tone(from_hz: f64, to_hz: f64, seconds: f64, rate: u32) -> Vec<f32> {
    let n = (seconds * f64::from(rate)) as usize;
    let mut phase = 0.0;
    (0..n)
        .map(|i| {
            let hz = from_hz + (to_hz - from_hz) * i as f64 / (n - 1) as f64;
            phase += TAU * hz / f64::from(rate);
            (0.4 * phase.sin() + 0.2 * (2.0 * phase).sin() + 0.1 * (3.0 * phase).sin()) as f32
        })
        .collect()
}

/// White noise, always the same: digital silence is not what a microphone delivers.
pub(crate) fn noise(level: f32, seconds: f64, rate: u32) -> Vec<f32> {
    let mut state = 48_u32;
    (0..(seconds * f64::from(rate)) as usize)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            level * ((state >> 16) as f32 / 32_768.0 - 1.0)
        })
        .collect()
}

/// A quiet room, at about −60 dB.
pub(crate) fn hush(seconds: f64, rate: u32) -> Vec<f32> {
    noise(0.0017, seconds, rate)
}

/// `n` frequencies that move linearly in semitones.
pub(crate) fn line(from_hz: f64, to_hz: f64, n: usize) -> Vec<Option<f64>> {
    (0..n)
        .map(|i| Some(from_hz * (to_hz / from_hz).powf(i as f64 / (n - 1) as f64)))
        .collect()
}
