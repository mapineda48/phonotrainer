//! Two analyses of Praat, by Paul Boersma and David Weenink (<https://www.praat.org>).
//!
//! A port of Praat 6.1.38, the version inside parselmouth 0.4.7, with which the previous
//! application measured. Its files are published under the GPL, version 2 or later, and are
//! used here under version 3 or later. Files followed:
//!
//! - `fon/Sound_to_Pitch.cpp` and `fon/Pitch.cpp` (the path finder): [`Pitch`];
//! - `fon/Sound_to_Intensity.cpp` and `melder/NUMspecfunc.cpp` (Bessel function): [`Intensity`];
//! - `melder/NUMinterpol.cpp` and `dwsys/NUM2.cpp` (Brent's minimizer): interpolation;
//! - `fon/Sampled.cpp` and `fon/Sound.cpp`: frame placement and excerpts ([`crate::Sound`]).
//!
//! Copyright (C) 1992-2020 Paul Boersma; `NUM2.cpp`, copyright (C) 1993-2020 David Weenink and
//! Paul Boersma.
//!
//! The pitch algorithm is described in P. Boersma (1993), "Accurate short-term analysis of the
//! fundamental frequency and the harmonics-to-noise ratio of a sampled sound", IFA Proceedings 17.

mod intensity;
mod interpolation;
mod pitch;

pub use intensity::{Intensity, IntensityFrame};
pub use pitch::{Pitch, PitchFrame, PitchParams};

use crate::Sound;

#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum AnalysisError {
    #[error("the sound lasts {duration:.3} s and the analysis needs at least {needed:.3} s")]
    TooShort { duration: f64, needed: f64 },
    #[error("the pitch floor ({floor_hz} Hz) is too high for the sampling rate")]
    WindowTooShort { floor_hz: f64 },
    #[error("the time step must be positive")]
    TimeStep,
}

/// Where the frames of an analysis lie: as many as fit, centered as a whole on the sound.
#[derive(Clone, Copy, Debug)]
struct FrameGrid {
    first: f64,
    step: f64,
    len: usize,
}

impl FrameGrid {
    fn fit(sound: &Sound<'_>, window: f64, step: f64) -> Result<Self, AnalysisError> {
        if step.is_nan() || step <= 0.0 {
            return Err(AnalysisError::TimeStep);
        }
        let duration = sound.period * sound.samples.len() as f64;
        if duration.is_nan() || window > duration {
            return Err(AnalysisError::TooShort {
                duration,
                needed: window,
            });
        }
        let len = ((duration - window) / step).floor() as usize + 1;
        let middle = sound.first_sample - 0.5 * sound.period + 0.5 * duration;
        Ok(Self {
            first: middle - 0.5 * (len as f64 * step) + 0.5 * step,
            step,
            len,
        })
    }

    fn time(&self, frame: usize) -> f64 {
        self.first + frame as f64 * self.step
    }
}
