//! One pass of the network, with the spectrogram it takes and the one it gives back.

use std::path::Path;

use ort::{
    session::{RunOptions, SessionOutputs},
    value::TensorRef,
};
use pt_domain::ports::{Monitor, PortError};
use pt_dsp::stft::{Complex32, Stft};

use crate::{
    runtime::{Model, Network},
    weights::Weights,
};

/// The length the network was trained on: 7.8 s.
pub(super) const SEGMENT: usize = 343_980;

const FRAME: usize = 4096;
const HOP: usize = FRAME / 4;
/// The bin of the Nyquist frequency is left out, on the way in and on the way back.
const BINS: usize = FRAME / 2;
const FRAMES: usize = SEGMENT.div_ceil(HOP);
/// The real and the imaginary part of every bin of a channel, each as `BINS` rows of `FRAMES`.
const CHANNEL_PLANES: usize = 2 * BINS * FRAMES;

/// Reflected samples at each side of a segment. Its ends still lie under two frames instead of
/// four, and come back at half their level: other segments cover them.
const BEFORE: usize = 3 * HOP / 2;
const AFTER: usize = (FRAMES - 1) * HOP + FRAME - SEGMENT - BEFORE;

const MODEL: Model = Model {
    what: "the dialogue separator",
    graph: include_bytes!("../../graphs/separation.onnx"),
    weights: Weights {
        name: "955717e8.safetensors",
        size: 84_025_440,
        ends: "0e444db6cb4ca3fcffd7d09cd946e905f4936ed6fb50de3c9f45dd201e2fc65d",
    },
    fixed_length: true,
};

/// Whatever takes the voice out of a segment: the network, or a fake in the tests.
pub(super) trait Vocals {
    /// `segment` holds [`SEGMENT`] samples of the left channel and then of the right one, and is
    /// replaced with its voice.
    fn extract(&mut self, segment: &mut [f32], monitor: &dyn Monitor) -> Result<(), PortError>;
}

#[derive(Debug)]
pub(super) struct Demucs {
    network: Network,
    transform: Transform,
    spectrogram: Vec<f32>,
}

impl Demucs {
    pub(super) fn check(weights: &Path) -> Result<(), PortError> {
        MODEL.weights.check(weights, MODEL.what)
    }

    pub(super) fn load(weights: &Path) -> Result<Self, PortError> {
        Ok(Self {
            network: Network::load(&MODEL, weights)?,
            transform: Transform::new(),
            spectrogram: vec![0.0; 2 * CHANNEL_PLANES],
        })
    }
}

impl Vocals for Demucs {
    fn extract(&mut self, segment: &mut [f32], monitor: &dyn Monitor) -> Result<(), PortError> {
        let failed = |error| PortError::failed("the dialogue separator failed", error);
        let (channels, _) = segment.as_chunks::<SEGMENT>();
        let (planes, _) = self.spectrogram.as_chunks_mut::<CHANNEL_PLANES>();
        for (channel, planes) in channels.iter().zip(planes) {
            self.transform.forward(channel, planes);
        }
        let options = RunOptions::new().map_err(failed)?;
        let mix = TensorRef::from_array_view(([1, 2, SEGMENT], &*segment)).map_err(failed)?;
        let spectrogram =
            TensorRef::from_array_view(([1, 4, BINS, FRAMES], self.spectrogram.as_slice()))
                .map_err(failed)?;
        let outputs =
            self.network
                .run_until_cancelled(ort::inputs![mix, spectrogram], &options, monitor)?;
        // One branch of the network answers with a spectrogram and the other with samples. The
        // voice is their sum.
        let (planes, samples) = (
            output(&outputs, "vocals_spec", 2 * CHANNEL_PLANES)?,
            output(&outputs, "vocals_wave", 2 * SEGMENT)?,
        );
        segment.copy_from_slice(samples);
        let (planes, _) = planes.as_chunks::<CHANNEL_PLANES>();
        let (channels, _) = segment.as_chunks_mut::<SEGMENT>();
        for (planes, channel) in planes.iter().zip(channels) {
            self.transform.add_inverse(planes, channel);
        }
        Ok(())
    }
}

fn output<'a>(
    outputs: &'a SessionOutputs<'_>,
    name: &str,
    length: usize,
) -> Result<&'a [f32], PortError> {
    outputs
        .get(name)
        .and_then(|value| value.try_extract_tensor::<f32>().ok())
        .map(|(_, values)| values)
        .filter(|values| values.len() == length)
        .ok_or_else(|| {
            let reason = format!("no output {name} of {length} values");
            PortError::failed("the dialogue separator failed", reason)
        })
}

/// Between the samples of a channel and its planes.
#[derive(Debug)]
struct Transform {
    stft: Stft,
    padded: Vec<f32>,
}

impl Transform {
    fn new() -> Self {
        Self {
            stft: Stft::new(FRAME, HOP),
            padded: vec![0.0; BEFORE + SEGMENT + AFTER],
        }
    }

    fn forward(&mut self, channel: &[f32], planes: &mut [f32]) {
        // A reflection does not repeat the sample at the edge.
        for (i, sample) in self.padded[..BEFORE].iter_mut().enumerate() {
            *sample = channel[BEFORE - i];
        }
        self.padded[BEFORE..BEFORE + SEGMENT].copy_from_slice(channel);
        for (i, sample) in self.padded[BEFORE + SEGMENT..].iter_mut().enumerate() {
            *sample = channel[SEGMENT - 2 - i];
        }
        let (real, imaginary) = planes.split_at_mut(BINS * FRAMES);
        self.stft.analyze(&self.padded, |frame, spectrum| {
            for (bin, value) in spectrum[..BINS].iter().enumerate() {
                real[bin * FRAMES + frame] = value.re;
                imaginary[bin * FRAMES + frame] = value.im;
            }
        });
    }

    fn add_inverse(&mut self, planes: &[f32], channel: &mut [f32]) {
        let (real, imaginary) = planes.split_at(BINS * FRAMES);
        self.stft.synthesize(&mut self.padded, |frame, spectrum| {
            for (bin, value) in spectrum[..BINS].iter_mut().enumerate() {
                let at = bin * FRAMES + frame;
                *value = Complex32::new(real[at], imaginary[at]);
            }
            spectrum[BINS] = Complex32::default();
        });
        for (sample, added) in channel.iter_mut().zip(&self.padded[BEFORE..]) {
            *sample += added;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_cover_a_segment_and_its_margins() {
        assert_eq!((FRAMES, BEFORE, AFTER), (336, 1536, 1620));
    }

    #[test]
    fn a_segment_survives_the_way_there_and_back() {
        let channel: Vec<f32> = (0..SEGMENT)
            .map(|i| {
                let t = i as f64 / 44_100.0;
                ((t * 2_000.0).sin() * 0.3 + (t * t * 5_000.0).cos() * 0.2) as f32
            })
            .collect();
        let mut transform = Transform::new();
        let mut planes = vec![0.0; CHANNEL_PLANES];
        transform.forward(&channel, &mut planes);
        // It is added to what the other branch of the network gave.
        let mut back = vec![1.0; SEGMENT];
        transform.add_inverse(&planes, &mut back);
        for i in BEFORE..SEGMENT - AFTER {
            let error = back[i] - 1.0 - channel[i];
            // The corner that a reflection makes loses a little with the bin left out.
            assert!(error.abs() < 1e-4, "sample {i} is off by {error}");
        }
        assert!((back[0] - 1.0 - channel[0] / 2.0).abs() < 1e-4);
    }
}
