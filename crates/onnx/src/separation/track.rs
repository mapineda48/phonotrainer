//! A whole recording, of any length, in bounded memory.

use pt_domain::{
    audio::ANALYSIS_RATE,
    ports::{Monitor, PortError},
};
use pt_dsp::resample::Resampler;

use super::{SAMPLE_RATE, chunk, segment::Vocals};

const CHUNK: usize = 60 * SAMPLE_RATE as usize;
/// What a chunk shares with the next one, where the first fades out and the second fades in.
const CROSSFADE: usize = SAMPLE_RATE as usize;

/// Mean and spread of a recording: the network expects neither to depend on it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Level {
    mean: f64,
    deviation: f64,
    /// Samples per channel.
    samples: usize,
}

/// Measures the [`Level`] of interleaved stereo, over the average of its channels.
#[derive(Debug, Default)]
pub(super) struct Loudness {
    sum: f64,
    squares: f64,
    samples: usize,
}

impl Loudness {
    pub(super) fn add(&mut self, interleaved: &[f32]) {
        for [left, right] in interleaved.as_chunks().0 {
            let sample = (f64::from(*left) + f64::from(*right)) / 2.0;
            self.sum += sample;
            self.squares += sample * sample;
            self.samples += 1;
        }
    }

    /// `None` when there are no samples, or some are not numbers.
    pub(super) fn level(&self) -> Option<Level> {
        let count = self.samples as f64;
        let mean = self.sum / count;
        let variance = self.squares / count - mean * mean;
        variance.is_finite().then(|| Level {
            mean,
            // Not zero, so that silence can be divided by it.
            deviation: variance.max(0.0).sqrt() + 1e-8,
            samples: self.samples,
        })
    }
}

/// The recording goes in as it is decoded, and its dialogue piles up at [`ANALYSIS_RATE`].
pub(super) struct Track<'a> {
    vocals: &'a mut dyn Vocals,
    monitor: &'a dyn Monitor,
    level: Level,
    /// The chunk being filled, at the level the network expects.
    left: Vec<f32>,
    right: Vec<f32>,
    /// The end of the last chunk, faded out, which waits for the beginning of the next.
    fading: Vec<f32>,
    resampler: Resampler,
    dialogue: Vec<f32>,
    segments: Progress,
}

#[derive(Clone, Copy, Debug)]
struct Progress {
    done: usize,
    total: usize,
}

impl<'a> Track<'a> {
    pub(super) fn new(
        vocals: &'a mut dyn Vocals,
        level: Level,
        monitor: &'a dyn Monitor,
    ) -> Result<Self, PortError> {
        let dialogue = level.samples as u64 * u64::from(ANALYSIS_RATE);
        let resampler = Resampler::new(SAMPLE_RATE, ANALYSIS_RATE)
            .map_err(|e| PortError::failed("the dialogue cannot be resampled", e))?;
        Ok(Self {
            vocals,
            monitor,
            level,
            left: Vec::with_capacity(CHUNK.min(level.samples)),
            right: Vec::with_capacity(CHUNK.min(level.samples)),
            fading: Vec::new(),
            resampler,
            // Hundreds of megabytes for a film: growing it would hold them twice.
            dialogue: Vec::with_capacity(dialogue.div_ceil(u64::from(SAMPLE_RATE)) as usize),
            segments: Progress {
                done: 0,
                total: total_segments(level.samples),
            },
        })
    }

    pub(super) fn push(&mut self, interleaved: &[f32]) -> Result<(), PortError> {
        let (mean, deviation) = (self.level.mean as f32, self.level.deviation as f32);
        for [left, right] in interleaved.as_chunks().0 {
            // The last chunk does not fade out, so a full one waits to know that it is not.
            if self.left.len() == CHUNK {
                self.separate_chunk(false)?;
            }
            self.left.push((left - mean) / deviation);
            self.right.push((right - mean) / deviation);
        }
        Ok(())
    }

    /// The dialogue of everything that went in.
    pub(super) fn finish(mut self) -> Result<Vec<f32>, PortError> {
        self.separate_chunk(true)?;
        self.resampler.finish(&mut self.dialogue);
        Ok(self.dialogue)
    }

    fn separate_chunk(&mut self, last: bool) -> Result<(), PortError> {
        let Progress { done, total } = &mut self.segments;
        let mut voice =
            chunk::separate(self.vocals, [&self.left, &self.right], self.monitor, || {
                *done += 1;
                // The two passes of the decoder may differ in a sample.
                self.monitor
                    .progress((*done as f32 / (*total).max(1) as f32).min(1.0));
            })?;
        let (mean, deviation) = (self.level.mean as f32, self.level.deviation as f32);
        for sample in &mut voice {
            *sample = *sample * deviation + mean;
        }
        for (i, (sample, fading)) in voice.iter_mut().zip(&self.fading).enumerate() {
            *sample = *sample * fade_in(i) + fading;
        }
        self.fading.clear();
        if !last {
            let faded = voice.drain(CHUNK - CROSSFADE..).enumerate();
            self.fading
                .extend(faded.map(|(i, sample)| sample * fade_in(CROSSFADE - 1 - i)));
            self.left.drain(..CHUNK - CROSSFADE);
            self.right.drain(..CHUNK - CROSSFADE);
        }
        self.resampler.push(&voice, &mut self.dialogue);
        Ok(())
    }
}

/// A line from 0 to 1 that touches both.
fn fade_in(i: usize) -> f32 {
    i as f32 / (CROSSFADE - 1) as f32
}

fn total_segments(samples: usize) -> usize {
    let mut left = samples;
    let mut segments = 0;
    while left > CHUNK {
        segments += chunk::segments(CHUNK);
        left -= CHUNK - CROSSFADE;
    }
    segments + chunk::segments(left)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use pt_dsp::resample::resample;

    use super::*;

    /// Takes all it hears for voice.
    struct Echo;

    impl Vocals for Echo {
        fn extract(&mut self, _: &mut [f32], _: &dyn Monitor) -> Result<(), PortError> {
            Ok(())
        }
    }

    /// A network whose result depends on the level it hears.
    struct Constant(f32);

    impl Vocals for Constant {
        fn extract(&mut self, segment: &mut [f32], _: &dyn Monitor) -> Result<(), PortError> {
            segment.fill(self.0);
            Ok(())
        }
    }

    #[derive(Default)]
    struct Reports(Mutex<Vec<f32>>);

    impl Monitor for Reports {
        fn progress(&self, fraction: f32) {
            self.0.lock().unwrap().push(fraction);
        }

        fn is_cancelled(&self) -> bool {
            false
        }
    }

    fn stereo(samples: usize) -> Vec<f32> {
        let wave = |i: usize, speed: f64| ((i as f64 * speed).sin() * 0.4 + 0.05) as f32;
        (0..samples)
            .flat_map(|i| [wave(i, 0.02), wave(i, 0.03)])
            .collect()
    }

    fn separate(vocals: &mut dyn Vocals, mix: &[f32], monitor: &dyn Monitor) -> Vec<f32> {
        let mut loudness = Loudness::default();
        loudness.add(mix);
        let level = loudness.level().unwrap();
        let mut track = Track::new(vocals, level, monitor).unwrap();
        for block in mix.chunks(16_384) {
            track.push(block).unwrap();
            assert!(track.left.capacity() <= CHUNK);
        }
        track.finish().unwrap()
    }

    #[test]
    fn a_recording_that_is_all_voice_comes_back_whole() {
        // One chunk, exactly one, one sample more, and several.
        for samples in [1, 10_000, CHUNK, CHUNK + 1, 3 * CHUNK - 1_234] {
            let mix = stereo(samples);
            let mono: Vec<f32> = mix.chunks(2).map(|lr| (lr[0] + lr[1]) / 2.0).collect();
            let expected = resample(&mono, SAMPLE_RATE, ANALYSIS_RATE).unwrap();
            let reports = Reports::default();
            let dialogue = separate(&mut Echo, &mix, &reports);
            assert_eq!(dialogue.len(), expected.len());
            for (i, (ours, theirs)) in dialogue.iter().zip(&expected).enumerate() {
                assert!((ours - theirs).abs() < 1e-5, "sample {i} of {samples}");
            }
            let reports = reports.0.into_inner().unwrap();
            assert_eq!(reports.len(), total_segments(samples));
            assert!(reports.is_sorted());
            assert_eq!(reports.last(), Some(&1.0));
        }
    }

    #[test]
    fn the_voice_returns_to_the_level_of_the_recording() {
        // Two deviations over the mean, everywhere.
        let mix: Vec<f32> = [0.5, 0.5, -0.1, -0.1].repeat(10_000);
        let dialogue = separate(&mut Constant(2.0), &mix, &Reports::default());
        assert!((dialogue[3_000] - (0.2 + 2.0 * 0.3)).abs() < 1e-3);
    }

    #[test]
    fn silence_is_no_reason_to_divide_by_zero() {
        let dialogue = separate(&mut Echo, &[0.0; 2_000], &Reports::default());
        assert!(dialogue.iter().all(|&sample| sample == 0.0));
    }

    #[test]
    fn nothing_and_nonsense_have_no_level() {
        let mut loudness = Loudness::default();
        assert_eq!(loudness.level(), None);
        loudness.add(&[0.1, f32::NAN]);
        assert_eq!(loudness.level(), None);
    }
}
