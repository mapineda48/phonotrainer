//! What a CTC phone recognizer gives for a stretch of audio.

/// CTC log-probabilities, one row per frame and one column per label.
#[derive(Clone, Debug, PartialEq)]
pub struct Emissions {
    log_probs: Vec<f32>,
    labels: usize,
    samples: usize,
    sample_rate: u32,
}

/// The matrix does not hold whole frames.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{values} values do not make frames of {labels} labels")]
pub struct BadShape {
    pub values: usize,
    pub labels: usize,
}

impl Emissions {
    /// `log_probs` is row-major; `samples` is the length of the audio it was computed from.
    pub fn new(
        log_probs: Vec<f32>,
        labels: usize,
        samples: usize,
        sample_rate: u32,
    ) -> Result<Self, BadShape> {
        if labels == 0 || !log_probs.len().is_multiple_of(labels) {
            return Err(BadShape {
                values: log_probs.len(),
                labels,
            });
        }
        Ok(Self {
            log_probs,
            labels,
            samples,
            sample_rate,
        })
    }

    pub fn frames(&self) -> usize {
        self.log_probs.len() / self.labels
    }

    pub fn labels(&self) -> usize {
        self.labels
    }

    pub fn rows(&self) -> impl ExactSizeIterator<Item = &[f32]> {
        self.log_probs.chunks_exact(self.labels)
    }

    pub fn row(&self, frame: usize) -> &[f32] {
        &self.log_probs[frame * self.labels..(frame + 1) * self.labels]
    }

    /// Seconds each frame covers.
    pub fn frame_duration(&self) -> f64 {
        self.samples as f64 / self.frames() as f64 / f64::from(self.sample_rate)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_matrix_with_a_partial_frame_is_refused() {
        assert_eq!(
            Emissions::new(vec![0.0; 7], 3, 320, 16_000),
            Err(BadShape {
                values: 7,
                labels: 3
            })
        );
    }

    #[test]
    fn frames_share_the_audio_evenly() {
        let emissions = Emissions::new(vec![0.0; 150], 3, 16_000, 16_000).unwrap();
        assert_eq!(emissions.frames(), 50);
        assert_eq!(emissions.row(49).len(), 3);
        assert!((emissions.frame_duration() - 0.02).abs() < 1e-12);
    }
}
