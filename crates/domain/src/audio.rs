//! Audio held in memory.

/// The rate every recognizer and the prosody read.
pub const ANALYSIS_RATE: u32 = 16_000;

/// Mono samples in −1 to 1.
#[derive(Clone, Debug, PartialEq)]
pub struct Audio {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
}

impl Audio {
    pub fn duration(&self) -> f64 {
        self.samples.len() as f64 / f64::from(self.sample_rate)
    }
}
