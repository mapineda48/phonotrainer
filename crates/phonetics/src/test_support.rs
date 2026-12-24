//! Synthetic phones for the tests.

use pt_domain::TimedPhone;

/// Seconds each phone of [`phones`] lasts.
pub(crate) const PHONE: f64 = 0.06;

/// `"d ə z"` as consecutive phones from the start of the recording.
pub(crate) fn phones(spaced: &str) -> Vec<TimedPhone> {
    phones_at(spaced, 0.0, PHONE)
}

pub(crate) fn phones_at(spaced: &str, start: f64, duration: f64) -> Vec<TimedPhone> {
    spaced
        .split_whitespace()
        .enumerate()
        .map(|(k, symbol)| TimedPhone {
            phone: symbol.parse().unwrap(),
            start: start + k as f64 * duration,
            end: start + (k + 1) as f64 * duration,
            score: 1.0,
        })
        .collect()
}
