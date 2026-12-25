//! Up to a minute of a recording, segment by segment.

use pt_domain::ports::{Monitor, PortError};

use super::segment::{SEGMENT, Vocals};

/// Between the starts of two segments: a quarter of each one overlaps the next.
const STRIDE: usize = SEGMENT / 4 * 3;

/// How many segments a chunk takes.
pub(super) fn segments(samples: usize) -> usize {
    samples.div_ceil(STRIDE)
}

/// The voice of a chunk, with its two channels averaged. Calls `on_segment` after each one.
pub(super) fn separate(
    vocals: &mut dyn Vocals,
    [left, right]: [&[f32]; 2],
    monitor: &dyn Monitor,
    mut on_segment: impl FnMut(),
) -> Result<Vec<f32>, PortError> {
    let samples = left.len();
    let mut voice = vec![0.0; samples];
    let mut weights = vec![0.0; samples];
    let mut segment = vec![0.0; 2 * SEGMENT];
    for offset in (0..samples).step_by(STRIDE) {
        let length = SEGMENT.min(samples - offset);
        // The network always hears a whole segment. A shorter one goes in the middle, between the
        // audio around it, and between zeros where the chunk ends.
        let before = (SEGMENT - length) / 2;
        let (heard, _) = segment.as_chunks_mut::<SEGMENT>();
        for (padded, channel) in heard.iter_mut().zip([left, right]) {
            fill(padded, channel, offset, before);
        }
        vocals.extract(&mut segment, monitor)?;

        let (left, right) = segment.split_at(SEGMENT);
        let heard = left[before..].iter().zip(&right[before..]);
        let mixed = voice[offset..].iter_mut().zip(&mut weights[offset..]);
        for (i, ((voice, weight), (left, right))) in mixed.zip(heard).take(length).enumerate() {
            let gain = triangle(i);
            *voice += gain * (left + right) / 2.0;
            *weight += gain;
        }
        on_segment();
    }
    for (voice, weight) in voice.iter_mut().zip(&weights) {
        *voice /= weight;
    }
    Ok(voice)
}

/// Writes the samples of `channel` around `offset`, which falls `before` samples into `padded`.
fn fill(padded: &mut [f32], channel: &[f32], offset: usize, before: usize) {
    let missing = before.saturating_sub(offset);
    let available = &channel[offset + missing - before..];
    let count = available.len().min(padded.len() - missing);
    padded.fill(0.0);
    padded[missing..missing + count].copy_from_slice(&available[..count]);
}

/// The weight of each sample of a segment: the network does better far from the edges. A short
/// segment takes the beginning of the triangle, as in demucs, although its middle is elsewhere.
fn triangle(i: usize) -> f32 {
    (i + 1).min(SEGMENT - i) as f32 / (SEGMENT / 2) as f32
}

#[cfg(test)]
mod tests {
    use pt_domain::ports::Unmonitored;

    use super::*;

    /// Gives back what it hears, and remembers it.
    #[derive(Default)]
    struct Echo {
        heard: Vec<Vec<f32>>,
    }

    impl Vocals for Echo {
        fn extract(&mut self, segment: &mut [f32], _: &dyn Monitor) -> Result<(), PortError> {
            self.heard.push(segment[..SEGMENT].to_vec());
            Ok(())
        }
    }

    /// Every sample is different, and none is zero.
    fn ramp(samples: usize) -> Vec<f32> {
        (0..samples).map(|i| (i + 1) as f32).collect()
    }

    fn separate_a_ramp(samples: usize) -> Vec<Vec<f32>> {
        let ramp = ramp(samples);
        let opposite: Vec<f32> = ramp.iter().map(|s| 3.0 * s).collect();
        let mut echo = Echo::default();
        let mut reported = 0;
        let voice = separate(&mut echo, [&ramp, &opposite], &Unmonitored, || {
            reported += 1
        });
        for (i, (voice, sample)) in voice.unwrap().iter().zip(&ramp).enumerate() {
            let error = voice / (2.0 * sample) - 1.0;
            assert!(error.abs() < 1e-5, "sample {i} of {samples}");
        }
        assert_eq!(reported, segments(samples));
        assert_eq!(echo.heard.len(), segments(samples));
        echo.heard
    }

    #[test]
    fn the_segments_add_up_to_the_chunk() {
        assert_eq!(STRIDE, 257_985);
        for samples in [1, 2, STRIDE, STRIDE + 1, SEGMENT, SEGMENT + 1, 60 * 44_100] {
            separate_a_ramp(samples);
        }
    }

    #[test]
    fn a_short_chunk_sits_between_zeros() {
        let heard = &separate_a_ramp(1_001)[0];
        let before = (SEGMENT - 1_001) / 2;
        assert_eq!(heard[before - 1], 0.0);
        assert_eq!(heard[before], 1.0);
        assert_eq!(heard[before + 1_000], 1_001.0);
        assert_eq!(heard[before + 1_001], 0.0);
    }

    #[test]
    fn the_last_segment_has_the_audio_before_it_as_margin() {
        let samples = SEGMENT + 1_000;
        let heard = &separate_a_ramp(samples)[1];
        let before = (SEGMENT - (samples - STRIDE)) / 2;
        assert_eq!(heard[0], (STRIDE - before + 1) as f32);
        assert_eq!(heard[before], (STRIDE + 1) as f32);
        assert_eq!(heard[before + samples - STRIDE - 1], samples as f32);
        assert_eq!(heard[before + samples - STRIDE], 0.0);
    }

    #[test]
    fn a_failure_ends_the_chunk() {
        struct Broken;
        impl Vocals for Broken {
            fn extract(&mut self, _: &mut [f32], _: &dyn Monitor) -> Result<(), PortError> {
                Err(PortError::Cancelled)
            }
        }
        let result = separate(&mut Broken, [&[0.0; 9]; 2], &Unmonitored, || {
            panic!("nothing was separated")
        });
        assert!(matches!(result, Err(PortError::Cancelled)));
    }
}
