//! Sample rate conversion with a windowed sinc.
//!
//! The filter is the default one of torchaudio (`sinc_interp_hann`, six zero crossings, rolloff
//! 0.99): the dialogue that the phone recognizer hears must not depend on who resampled it.

use std::f64::consts::PI;

/// Zero crossings of the sinc on each side of its center.
const ZERO_CROSSINGS: f64 = 6.0;
/// Where the filter cuts, relative to the lower of the two Nyquist frequencies.
const ROLLOFF: f64 = 0.99;

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("cannot resample from {from} Hz to {to} Hz")]
pub struct UnusableRates {
    pub from: u32,
    pub to: u32,
}

/// Converts a recording given in blocks. It holds a few hundred samples, whatever its length.
#[derive(Clone, Debug)]
pub struct Resampler {
    /// The rates without their common divisor: every `from` samples in give `to` samples out,
    /// each with a filter of its own.
    from: usize,
    to: usize,
    filters: Vec<Filter>,
    /// Zeros around the recording, for the filters that reach outside it.
    margin: usize,
    /// The samples that a coming output still needs, from the one that opens the cycle of the
    /// next output. The margin counts as part of the recording.
    pending: Vec<f32>,
    received: usize,
    produced: usize,
}

#[derive(Clone, Debug)]
struct Filter {
    /// Where the first tap falls, from the start of the cycle.
    offset: usize,
    taps: Vec<f64>,
}

impl Resampler {
    pub fn new(from: u32, to: u32) -> Result<Self, UnusableRates> {
        if from == 0 || to == 0 {
            return Err(UnusableRates { from, to });
        }
        let divisor = greatest_common_divisor(from, to);
        let (from, to) = ((from / divisor) as usize, (to / divisor) as usize);
        let (margin, filters) = if from == to {
            let identity = Filter {
                offset: 0,
                taps: vec![1.0],
            };
            (0, vec![identity])
        } else {
            filters(from, to)
        };
        Ok(Self {
            from,
            to,
            filters,
            margin,
            pending: vec![0.0; margin],
            received: 0,
            produced: 0,
        })
    }

    /// Appends to `output` what the recording up to here allows.
    pub fn push(&mut self, samples: &[f32], output: &mut Vec<f32>) {
        self.received += samples.len();
        self.pending.extend_from_slice(samples);
        self.produce(usize::MAX, output);
    }

    /// Appends the end of the recording to `output`.
    pub fn finish(mut self, output: &mut Vec<f32>) {
        let total = (self.received * self.to).div_ceil(self.from);
        let zeros = self.margin + self.from;
        self.pending.resize(self.pending.len() + zeros, 0.0);
        self.produce(total, output);
    }

    fn produce(&mut self, total: usize, output: &mut Vec<f32>) {
        let mut cycle = 0;
        while self.produced < total {
            let filter = &self.filters[self.produced % self.to];
            let start = cycle + filter.offset;
            let Some(under) = self.pending.get(start..start + filter.taps.len()) else {
                break;
            };
            let sum: f64 = under
                .iter()
                .zip(&filter.taps)
                .map(|(&sample, tap)| f64::from(sample) * tap)
                .sum();
            output.push(sum as f32);
            self.produced += 1;
            if self.produced.is_multiple_of(self.to) {
                cycle += self.from;
            }
        }
        self.pending.drain(..cycle.min(self.pending.len()));
    }
}

/// A whole recording at another rate.
pub fn resample(samples: &[f32], from: u32, to: u32) -> Result<Vec<f32>, UnusableRates> {
    let mut resampler = Resampler::new(from, to)?;
    let mut output = Vec::with_capacity((samples.len() * resampler.to).div_ceil(resampler.from));
    resampler.push(samples, &mut output);
    resampler.finish(&mut output);
    Ok(output)
}

/// The margin around the recording and the filter of each output of a cycle.
fn filters(from: usize, to: usize) -> (usize, Vec<Filter>) {
    let (rate_in, rate_out) = (from as f64, to as f64);
    let cutoff = rate_in.min(rate_out) * ROLLOFF;
    let margin = (ZERO_CROSSINGS * rate_in / cutoff).ceil() as usize;
    let filters = (0..to)
        .map(|output| {
            // In zero crossings from the center of the filter.
            let position = |tap: usize| {
                ((tap as f64 - margin as f64) / rate_in - output as f64 / rate_out) * cutoff
            };
            let mut reached =
                (0..2 * margin + from).filter(|&tap| position(tap).abs() < ZERO_CROSSINGS);
            let offset = reached.next().unwrap_or_default();
            let taps = (offset..=reached.next_back().unwrap_or(offset))
                .map(|tap| windowed_sinc(position(tap)) * cutoff / rate_in)
                .collect();
            Filter { offset, taps }
        })
        .collect();
    (margin, filters)
}

fn windowed_sinc(position: f64) -> f64 {
    let window = (position * PI / ZERO_CROSSINGS / 2.0).cos().powi(2);
    let angle = position * PI;
    let sinc = if angle == 0.0 {
        1.0
    } else {
        angle.sin() / angle
    };
    sinc * window
}

fn greatest_common_divisor(a: u32, b: u32) -> u32 {
    if b == 0 {
        a
    } else {
        greatest_common_divisor(b, a % b)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(frequency: f64, sample_rate: u32, samples: usize) -> Vec<f32> {
        (0..samples)
            .map(|i| (2.0 * PI * frequency * i as f64 / f64::from(sample_rate)).sin() as f32)
            .collect()
    }

    /// The largest value away from the edges, where the filter sees the zeros around the sound.
    fn peak(samples: &[f32]) -> f32 {
        let inside = &samples[200..samples.len() - 200];
        inside.iter().fold(0.0, |peak, s| peak.max(s.abs()))
    }

    #[test]
    fn a_tone_keeps_its_frequency_and_its_level() {
        for (from, to) in [(44_100, 16_000), (22_050, 16_000), (16_000, 44_100)] {
            let resampled = resample(&tone(440.0, from, from as usize), from, to).unwrap();
            let expected = tone(440.0, to, to as usize);
            assert_eq!(resampled.len(), expected.len());
            let difference: Vec<f32> = resampled
                .iter()
                .zip(&expected)
                .map(|(a, b)| a - b)
                .collect();
            assert!(
                peak(&difference) < 2e-3,
                "{from} to {to}: {}",
                peak(&difference)
            );
        }
    }

    #[test]
    fn what_the_lower_rate_cannot_hold_is_removed() {
        let resampled = resample(&tone(12_000.0, 44_100, 44_100), 44_100, 16_000).unwrap();
        let level = 20.0 * peak(&resampled).log10();
        assert!(level < -50.0, "{level} dB");
    }

    #[test]
    fn blocks_give_the_same_samples_as_the_whole() {
        let sound = tone(1_000.0, 44_100, 10_007);
        let whole = resample(&sound, 44_100, 16_000).unwrap();
        for size in [1, 440, 441, 4_096] {
            let mut resampler = Resampler::new(44_100, 16_000).unwrap();
            let mut blocks = Vec::new();
            for block in sound.chunks(size) {
                resampler.push(block, &mut blocks);
                assert!(resampler.pending.len() < 1_000 + size);
            }
            resampler.finish(&mut blocks);
            assert_eq!(blocks, whole, "blocks of {size}");
        }
    }

    #[test]
    fn the_length_is_rounded_up() {
        for (samples, expected) in [(0, 0), (1, 1), (441, 160), (442, 161), (44_100, 16_000)] {
            let resampled = resample(&vec![0.5; samples], 44_100, 16_000).unwrap();
            assert_eq!(resampled.len(), expected, "{samples} samples");
        }
    }

    #[test]
    fn equal_rates_change_nothing() {
        let sound = tone(440.0, 16_000, 100);
        assert_eq!(resample(&sound, 16_000, 16_000).unwrap(), sound);
    }

    #[test]
    fn a_rate_of_zero_is_refused() {
        assert_eq!(
            Resampler::new(0, 16_000).unwrap_err(),
            UnusableRates {
                from: 0,
                to: 16_000
            }
        );
        assert!(Resampler::new(44_100, 0).is_err());
    }
}
