//! Short-time Fourier transform with a periodic Hann window, one frame at a time.

use std::{f64::consts::PI, fmt, sync::Arc};

use realfft::{ComplexToReal, RealFftPlanner, RealToComplex};

pub use realfft::num_complex::Complex32;

/// A transform and its inverse, both scaled by the root of the frame size. Frames start every
/// `hop` samples from the first one: whoever wants them centered pads the signal.
pub struct Stft {
    hop: usize,
    window: Vec<f32>,
    /// What the frames over one sample add up to, once windowed twice.
    overlap: f32,
    forward: Arc<dyn RealToComplex<f32>>,
    inverse: Arc<dyn ComplexToReal<f32>>,
    frame: Vec<f32>,
    spectrum: Vec<Complex32>,
    scratch: Vec<Complex32>,
}

impl fmt::Debug for Stft {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Stft")
            .field("size", &self.window.len())
            .field("hop", &self.hop)
            .finish_non_exhaustive()
    }
}

impl Stft {
    /// `size` must be a multiple of `hop`, and at least three times as long, for the overlapped
    /// windows to add up to a constant.
    pub fn new(size: usize, hop: usize) -> Self {
        debug_assert!(size.is_multiple_of(hop) && size >= 3 * hop);
        let window: Vec<f32> = (0..size)
            .map(|i| (0.5 - 0.5 * (2.0 * PI * i as f64 / size as f64).cos()) as f32)
            .collect();
        let energy: f64 = window.iter().map(|&w| f64::from(w).powi(2)).sum();
        let mut planner = RealFftPlanner::new();
        let forward = planner.plan_fft_forward(size);
        let inverse = planner.plan_fft_inverse(size);
        let scratch = forward.get_scratch_len().max(inverse.get_scratch_len());
        Self {
            hop,
            overlap: (energy / hop as f64) as f32,
            frame: forward.make_input_vec(),
            spectrum: forward.make_output_vec(),
            scratch: vec![Complex32::default(); scratch],
            window,
            forward,
            inverse,
        }
    }

    /// The bins of a frame, from 0 Hz to the Nyquist frequency.
    pub fn bins(&self) -> usize {
        self.spectrum.len()
    }

    /// Gives `on_frame` the number and the spectrum of every frame that fits in `signal`.
    pub fn analyze(&mut self, signal: &[f32], mut on_frame: impl FnMut(usize, &[Complex32])) {
        let scale = (self.window.len() as f32).sqrt().recip();
        for (number, samples) in signal
            .windows(self.window.len())
            .step_by(self.hop)
            .enumerate()
        {
            for ((out, sample), window) in self.frame.iter_mut().zip(samples).zip(&self.window) {
                *out = sample * window * scale;
            }
            // The transforms fail only on buffers of the wrong length, and these come from the plan.
            let transformed = self.forward.process_with_scratch(
                &mut self.frame,
                &mut self.spectrum,
                &mut self.scratch,
            );
            debug_assert!(transformed.is_ok());
            on_frame(number, &self.spectrum);
        }
    }

    /// Writes to `signal` the frames that fit in it, overlapped. `fill` receives the number of a
    /// frame and the bins to write, which hold those of the previous frame.
    ///
    /// Every sample is divided by what the windows of a long signal add up to, also near the ends
    /// of this one, where fewer frames meet: they fade there.
    pub fn synthesize(
        &mut self,
        signal: &mut [f32],
        mut fill: impl FnMut(usize, &mut [Complex32]),
    ) {
        signal.fill(0.0);
        let size = self.window.len();
        let scale = (size as f32).sqrt().recip() / self.overlap;
        let starts = (0..(signal.len() + 1).saturating_sub(size)).step_by(self.hop);
        for (number, start) in starts.enumerate() {
            fill(number, &mut self.spectrum);
            // A real signal has no phase in these two, and the plan refuses one. A spectrum that
            // did not come from a signal may bring it: its real part is what counts.
            if let [zero, .., nyquist] = self.spectrum.as_mut_slice() {
                zero.im = 0.0;
                nyquist.im = 0.0;
            }
            let transformed = self.inverse.process_with_scratch(
                &mut self.spectrum,
                &mut self.frame,
                &mut self.scratch,
            );
            debug_assert!(transformed.is_ok());
            let samples = signal[start..start + size].iter_mut();
            for ((out, sample), window) in samples.zip(&self.frame).zip(&self.window) {
                *out += sample * window * scale;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_signals::noise;

    const SIZE: usize = 4096;
    const HOP: usize = 1024;

    #[test]
    fn a_signal_comes_back_where_all_its_frames_meet() {
        let signal = noise(0.5, (SIZE + 9 * HOP) as f64, 1);
        let mut stft = Stft::new(SIZE, HOP);
        let mut frames = Vec::new();
        stft.analyze(&signal, |_, spectrum| frames.push(spectrum.to_vec()));
        assert_eq!(frames.len(), 10);

        let mut back = vec![9.0; signal.len()];
        stft.synthesize(&mut back, |number, bins| {
            bins.copy_from_slice(&frames[number])
        });
        let full = SIZE - HOP..signal.len() - (SIZE - HOP);
        for i in full {
            assert!((back[i] - signal[i]).abs() < 1e-6, "sample {i}");
        }
        assert!(back[0].abs() < 1e-6, "the first sample has no weight");
    }

    #[test]
    fn a_tone_falls_in_its_bin() {
        let bin = 100;
        let signal: Vec<f32> = (0..SIZE)
            .map(|i| (2.0 * PI * bin as f64 * i as f64 / SIZE as f64).cos() as f32)
            .collect();
        let mut stft = Stft::new(SIZE, HOP);
        assert_eq!(stft.bins(), SIZE / 2 + 1);
        stft.analyze(&signal, |_, spectrum| {
            // Half of the window's sum, over the root of the size.
            assert!((spectrum[bin].re - 16.0).abs() < 1e-3, "{}", spectrum[bin]);
            assert!((spectrum[bin + 1].re + 8.0).abs() < 1e-3);
            assert!(spectrum[bin + 2].norm() < 1e-3);
        });
    }

    #[test]
    fn a_phase_no_signal_has_is_ignored() {
        let mut stft = Stft::new(SIZE, HOP);
        let mut constant = |phase: f32| {
            let mut signal = vec![0.0; SIZE];
            stft.synthesize(&mut signal, |_, bins| {
                bins.fill(Complex32::default());
                bins[0] = Complex32::new(64.0, phase);
            });
            signal
        };
        assert_eq!(constant(0.0), constant(5.0));
    }

    #[test]
    fn a_signal_shorter_than_a_frame_has_none() {
        let mut stft = Stft::new(SIZE, HOP);
        stft.analyze(&[0.5; SIZE - 1], |_, _| panic!("there is no frame"));
        let mut signal = [1.0; SIZE - 1];
        stft.synthesize(&mut signal, |_, _| panic!("there is no frame"));
        assert_eq!(signal, [0.0; SIZE - 1]);
    }
}
