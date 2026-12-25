//! Which sounds were pronounced: wav2vec2 fine-tuned on TIMIT, a CTC network.

use std::path::PathBuf;

use ort::value::TensorRef;
use pt_domain::{
    Emissions,
    audio::ANALYSIS_RATE,
    ports::{PhoneRecognizer, PortError, Unmonitored},
};

use crate::{
    runtime::{Model, Network},
    weights::Weights,
};

static MODEL: Model = Model {
    what: "the phone recognizer",
    graph: include_bytes!("../graphs/phones.onnx"),
    weights: Weights {
        name: "model.safetensors",
        size: 1_262_078_032,
        ends: "29d6c5fcae55816ac64d19dec4fe00d760f9e9dc4a826b7f70c581328b8ed596",
    },
    fixed_length: false,
};

/// The columns of the network, in order. Its vocabulary names neither of the last two.
const LABELS: [&str; 66] = [
    "aa", "ae", "ah", "ao", "aw", "ax", "ax-h", "axr", "ay", "b", "bcl", "ch", "d", "dcl", "dh",
    "dx", "eh", "el", "em", "en", "eng", "epi", "er", "ey", "f", "g", "gcl", "h#", "hh", "hv",
    "ih", "ix", "iy", "jh", "k", "kcl", "l", "m", "n", "ng", "nx", "ow", "oy", "p", "pau", "pcl",
    "q", "r", "s", "sh", "t", "tcl", "th", "uh", "uw", "ux", "v", "w", "y", "z", "zh", "|",
    "[UNK]", "[PAD]", "[64]", "[65]",
];

/// The span of audio one frame looks at. Anything shorter has no frame.
const FRAME_SAMPLES: usize = 400;

/// It loads the network with the first excerpt and keeps it, 1.2 GB, for the next ones.
#[derive(Debug)]
pub struct Wav2Vec2 {
    weights: PathBuf,
    gpu: Option<PathBuf>,
    network: Option<Network>,
    labels: Vec<String>,
}

impl Wav2Vec2 {
    /// `weights` is the `model.safetensors` of the model.
    pub fn new(weights: impl Into<PathBuf>) -> Self {
        Self {
            weights: weights.into(),
            gpu: None,
            network: None,
            labels: LABELS.map(str::to_owned).to_vec(),
        }
    }

    /// Runs on the GPU, if there is one that can. `provider` is ONNX Runtime's library for it.
    #[must_use]
    pub fn with_gpu(mut self, provider: impl Into<PathBuf>) -> Self {
        self.gpu = Some(provider.into());
        self
    }

    fn network(&mut self) -> Result<&mut Network, PortError> {
        let network = match self.network.take() {
            Some(network) => network,
            None => Network::load(&MODEL, &self.weights, self.gpu.as_deref(), &Unmonitored)?,
        };
        Ok(self.network.insert(network))
    }
}

impl PhoneRecognizer for Wav2Vec2 {
    fn engine(&self) -> &str {
        "timit61"
    }

    fn model_id(&self) -> &str {
        "excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k"
    }

    fn labels(&self) -> &[String] {
        &self.labels
    }

    fn emissions(&mut self, samples: &[f32]) -> Result<Emissions, PortError> {
        let log_probs = if samples.len() < FRAME_SAMPLES {
            Vec::new()
        } else {
            let input = normalize(samples);
            let input = TensorRef::from_array_view(([1, input.len()], input.as_slice()))
                .map_err(|e| PortError::failed("the phone recognizer failed", e))?;
            // The port has no monitor: a phrase takes a second or two.
            self.network()?
                .run(&[input.into()], &Unmonitored, |outputs| {
                    let (_, log_probs) = outputs[0].try_extract_tensor::<f32>()?;
                    Ok(log_probs.to_vec())
                })?
        };
        Emissions::new(log_probs, LABELS.len(), samples.len(), ANALYSIS_RATE)
            .map_err(|e| PortError::failed("the phone recognizer gave an unexpected result", e))
    }
}

/// Zero mean and unit variance, over exactly what the network hears.
fn normalize(samples: &[f32]) -> Vec<f32> {
    let count = samples.len() as f64;
    let mean = samples.iter().map(|&s| f64::from(s)).sum::<f64>() / count;
    let squares: f64 = samples.iter().map(|&s| (f64::from(s) - mean).powi(2)).sum();
    // The small term is part of how the network was trained. It also keeps silence at zero.
    let scale = (squares / count + 1e-7).sqrt().recip();
    samples
        .iter()
        .map(|&s| ((f64::from(s) - mean) * scale) as f32)
        .collect()
}

#[cfg(test)]
mod tests {
    use pt_phonetics::timit::Vocabulary;

    use super::*;

    #[test]
    fn the_labels_make_a_vocabulary() {
        assert!(Vocabulary::new(&LABELS).is_ok());
    }

    #[test]
    fn the_input_has_zero_mean_and_unit_variance() {
        let normalized = normalize(&[1.0, 2.0, 3.0, 4.0]);
        let expected = [-1.341_640_7, -0.447_213_6, 0.447_213_6, 1.341_640_7];
        for (value, expected) in normalized.iter().zip(expected) {
            assert!((value - expected).abs() < 1e-6, "{normalized:?}");
        }
        assert_eq!(normalize(&[0.25; 8]), [0.0; 8]);
    }
}
