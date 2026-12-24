//! Silero VAD, run by whisper.cpp.

use std::{ops::Range, path::Path};

use pt_domain::{
    audio::ANALYSIS_RATE,
    ports::{Monitor, PortError},
};
use whisper_rs::{WhisperVadContext, WhisperVadContextParams};

use crate::speech::VAD_WINDOW;

/// Windows listened to at a time, about half a minute: whisper.cpp cannot stop halfway, so this
/// bounds how long a cancellation takes to be seen.
const BLOCK: usize = 30 * ANALYSIS_RATE as usize / VAD_WINDOW;
/// The network remembers what it heard, and whisper.cpp clears that memory on each call. Every
/// block starts with this many windows of the previous one (two seconds), heard only to refill it.
const WARM_UP: usize = 2 * ANALYSIS_RATE as usize / VAD_WINDOW;

#[derive(Debug)]
pub(crate) struct VoiceDetector {
    context: WhisperVadContext,
}

impl VoiceDetector {
    pub(crate) fn load(model: &Path) -> Result<Self, PortError> {
        let failed = "could not load the voice activity model";
        let path = model
            .to_str()
            .ok_or_else(|| PortError::failed(failed, "its path is not valid Unicode"))?;
        let mut parameters = WhisperVadContextParams::new();
        // Each window is too little work to share: more threads only wait for each other.
        parameters.set_n_threads(1);
        let context =
            WhisperVadContext::new(path, parameters).map_err(|e| PortError::failed(failed, e))?;
        Ok(Self { context })
    }

    /// The probability of speech in each [`VAD_WINDOW`] of `samples`.
    pub(crate) fn probabilities(
        &mut self,
        samples: &[f32],
        monitor: &dyn Monitor,
    ) -> Result<Vec<f32>, PortError> {
        let mut probabilities = Vec::with_capacity(samples.len().div_ceil(VAD_WINDOW));
        for (warm_up, block) in blocks(samples.len()) {
            monitor.checkpoint()?;
            let Some(heard) = samples.get(block) else {
                break;
            };
            self.context
                .detect_speech(heard)
                .map_err(|e| PortError::failed("voice activity detection failed", e))?;
            probabilities.extend(self.context.probabilities().iter().skip(warm_up));
        }
        Ok(probabilities)
    }
}

/// The ranges of samples to listen to, each with the number of windows at its start that only
/// warm the network up.
fn blocks(samples: usize) -> impl Iterator<Item = (usize, Range<usize>)> {
    (0..samples.div_ceil(VAD_WINDOW))
        .step_by(BLOCK)
        .map(move |window| {
            let warm_up = window.min(WARM_UP);
            let end = ((window + BLOCK) * VAD_WINDOW).min(samples);
            (warm_up, (window - warm_up) * VAD_WINDOW..end)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_give_one_probability_per_window() {
        for windows in [0, 1, BLOCK - 1, BLOCK, BLOCK + 1, 3 * BLOCK + 7] {
            // The last window is rarely whole.
            let samples = (windows * VAD_WINDOW).saturating_sub(100);
            let given: usize = blocks(samples)
                .map(|(warm_up, range)| range.len().div_ceil(VAD_WINDOW) - warm_up)
                .sum();
            assert_eq!(given, windows);
            assert!(blocks(samples).all(|(_, range)| range.end <= samples));
        }
    }
}
