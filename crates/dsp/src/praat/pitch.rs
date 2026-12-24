//! Fundamental frequency every few milliseconds, by autocorrelation.

use std::{
    f64::consts::{LOG2_E, PI},
    sync::Arc,
};

use rayon::prelude::*;
use realfft::{ComplexToReal, RealFftPlanner, RealToComplex, num_complex::Complex};

use super::{
    AnalysisError, FrameGrid,
    interpolation::{SINC_70, SINC_700, improve_maximum, interpolate_sinc},
};
use crate::Sound;

// The defaults of Praat's "To Pitch...".
const PERIODS_PER_WINDOW: f64 = 3.0;
const MAX_CANDIDATES: usize = 15;
const SILENCE_THRESHOLD: f64 = 0.03;
const VOICING_THRESHOLD: f64 = 0.45;
const OCTAVE_COST: f64 = 0.01;
const OCTAVE_JUMP_COST: f64 = 0.35;
const VOICED_UNVOICED_COST: f64 = 0.14;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchParams {
    /// Seconds between frames.
    pub time_step: f64,
    pub floor_hz: f64,
    pub ceiling_hz: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PitchFrame {
    pub time: f64,
    /// Hertz; `None` when the frame is unvoiced.
    pub f0: Option<f64>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pitch {
    pub frames: Vec<PitchFrame>,
}

impl Pitch {
    /// Praat's "To Pitch..." (the "raw autocorrelation" method with its default settings).
    pub fn analyze(sound: &Sound<'_>, params: &PitchParams) -> Result<Self, AnalysisError> {
        let tracker = Tracker::new(sound, params)?;
        let candidates: Vec<FrameCandidates> = if tracker.global_peak > 0.0 {
            (0..tracker.grid.len)
                .into_par_iter()
                .map_init(
                    || Workspace::new(&tracker),
                    |workspace, frame| tracker.candidates(workspace, frame),
                )
                .collect()
        } else {
            vec![FrameCandidates::default(); tracker.grid.len]
        };
        let path = best_path(&candidates, params.time_step, tracker.ceiling);
        Ok(Self {
            frames: path
                .into_iter()
                .enumerate()
                .map(|(frame, f0)| PitchFrame {
                    time: tracker.grid.time(frame),
                    f0,
                })
                .collect(),
        })
    }
}

/// A possible period of one frame.
#[derive(Clone, Copy, Debug)]
struct Candidate {
    frequency: f64,
    /// Height of the autocorrelation peak, at most 1.
    strength: f64,
}

/// The voiced candidates of a frame. Being unvoiced is always one more possibility.
#[derive(Clone, Debug, Default)]
struct FrameCandidates {
    /// Peak of the frame relative to the peak of the whole sound, 0 to 1.
    intensity: f64,
    voiced: Vec<Candidate>,
}

/// Everything the frames share.
struct Tracker<'a> {
    sound: &'a Sound<'a>,
    grid: FrameGrid,
    floor: f64,
    ceiling: f64,
    max_candidates: usize,
    global_peak: f64,
    /// Samples in the longest period.
    period: usize,
    half_period: usize,
    half_window: usize,
    /// Lags from here on are not considered.
    max_lag: usize,
    /// Longest lag used to interpolate.
    interpolation_lag: usize,
    window: Vec<f64>,
    /// Autocorrelation of the window by lag, 1 at lag 0.
    window_autocorrelation: Vec<f64>,
    forward: Arc<dyn RealToComplex<f64>>,
    inverse: Arc<dyn ComplexToReal<f64>>,
}

impl<'a> Tracker<'a> {
    fn new(sound: &'a Sound<'a>, params: &PitchParams) -> Result<Self, AnalysisError> {
        let floor = params.floor_hz;
        let rate = 1.0 / sound.period;
        let ceiling = params.ceiling_hz.min(0.5 / sound.period);
        let window_duration = PERIODS_PER_WINDOW / floor;
        let grid = FrameGrid::fit(sound, window_duration, params.time_step)?;

        let period = (rate / floor).floor() as usize;
        let half_window = ((window_duration / sound.period).floor() as usize / 2).saturating_sub(1);
        if half_window < 2 {
            return Err(AnalysisError::WindowTooShort { floor_hz: floor });
        }
        let window_len = 2 * half_window;
        let max_lag =
            ((window_len as f64 / PERIODS_PER_WINDOW).floor() as usize + 2).min(window_len);
        let interpolation_lag = window_len / 2;

        let window: Vec<f64> = (1..=window_len)
            .map(|i| 0.5 - 0.5 * (i as f64 * 2.0 * PI / (window_len + 1) as f64).cos())
            .collect();
        // Zeros after the window keep the longest lag used clear of the wrap-around.
        let fft_len = (window_len + interpolation_lag).next_power_of_two();
        let mut planner = RealFftPlanner::new();
        let mut tracker = Self {
            sound,
            grid,
            floor,
            ceiling,
            max_candidates: MAX_CANDIDATES.max((params.ceiling_hz / floor).floor() as usize),
            global_peak: global_peak(sound.samples),
            period,
            half_period: period / 2 + 1,
            half_window,
            max_lag,
            interpolation_lag,
            window: Vec::new(),
            window_autocorrelation: Vec::new(),
            forward: planner.plan_fft_forward(fft_len),
            inverse: planner.plan_fft_inverse(fft_len),
        };
        let mut workspace = Workspace::new(&tracker);
        workspace.frame[..window_len].copy_from_slice(&window);
        workspace.autocorrelate(&tracker);
        let at_zero = workspace.autocorrelation[0];
        tracker.window_autocorrelation = workspace.autocorrelation[..=interpolation_lag]
            .iter()
            .map(|v| v / at_zero)
            .collect();
        tracker.window = window;
        Ok(tracker)
    }

    fn candidates(&self, workspace: &mut Workspace, frame: usize) -> FrameCandidates {
        let sound = self.sound;
        let position = (self.grid.time(frame) - sound.first_sample) / sound.period + 1.0;
        // First sample after the middle of the frame.
        let middle = position.floor() as usize;

        // The mean goes before windowing, or it would leak into every lag.
        let around = &sound.samples[middle - self.period..middle + self.period];
        let mean = around.iter().map(|v| f64::from(*v)).sum::<f64>() / (2 * self.period) as f64;
        let window_len = self.window.len();
        let windowed = &sound.samples[middle - self.half_window..middle + self.half_window];
        for ((out, sample), weight) in workspace.frame.iter_mut().zip(windowed).zip(&self.window) {
            *out = (f64::from(*sample) - mean) * weight;
        }
        workspace.frame[window_len..].fill(0.0);

        let peak_from = self.half_window.saturating_sub(self.half_period);
        let peak_to = (self.half_window + self.half_period).min(window_len);
        let local_peak = peak(&workspace.frame[peak_from..peak_to], 0.0);
        let mut result = FrameCandidates {
            intensity: (local_peak / self.global_peak).min(1.0),
            voiced: Vec::new(),
        };
        if local_peak == 0.0 {
            return result;
        }

        workspace.autocorrelate(self);
        let zero = self.interpolation_lag;
        let at_zero = workspace.autocorrelation[0];
        let r = &mut workspace.correlation;
        r[zero] = 1.0;
        for lag in 1..=self.interpolation_lag {
            let value =
                workspace.autocorrelation[lag] / (at_zero * self.window_autocorrelation[lag]);
            r[zero + lag] = value;
            r[zero - lag] = value;
        }

        self.find_maxima(r, &mut workspace.maxima);
        for maximum in &workspace.maxima {
            // A peak beyond the ceiling is as good as unvoiced to the path finder, and the
            // unvoiced candidate comes first: such a peak only had to take its place above.
            if 1.0 / sound.period / (maximum.lag + 1) as f64 >= self.ceiling {
                continue;
            }
            let depth = if maximum.candidate.frequency > 0.3 / sound.period {
                SINC_700
            } else {
                SINC_70
            };
            let (position, height) = improve_maximum(r, maximum.lag + zero + 1, depth);
            let frequency = 1.0 / sound.period / (position - (zero + 1) as f64);
            if frequency > 0.0 && frequency < self.ceiling {
                result.voiced.push(Candidate {
                    frequency,
                    strength: reflect(height),
                });
            }
        }
        result
    }

    /// The strongest peaks of the autocorrelation `r` (symmetric, lag 0 in the middle).
    fn find_maxima(&self, r: &[f64], maxima: &mut Vec<Maximum>) {
        maxima.clear();
        let zero = self.interpolation_lag;
        // High frequencies are favored slightly, or a perfectly periodic sound could be read
        // one or more octaves down.
        let favored = |c: &Candidate| c.strength - OCTAVE_COST * log2(self.floor / c.frequency);
        for lag in 2..self.max_lag.min(self.interpolation_lag) {
            let (before, here, after) = (r[zero + lag - 1], r[zero + lag], r[zero + lag + 1]);
            if !(here > 0.5 * VOICING_THRESHOLD && here > before && here >= after) {
                continue;
            }
            // Place by a parabola, height by a short sinc; both are refined afterwards.
            let slope = 0.5 * (after - before);
            let curvature = 2.0 * here - before - after;
            let frequency = 1.0 / self.sound.period / (lag as f64 + slope / curvature);
            let position = 1.0 / self.sound.period / frequency + (zero + 1) as f64;
            let maximum = Maximum {
                lag,
                candidate: Candidate {
                    frequency,
                    strength: reflect(interpolate_sinc(r, position, 30)),
                },
            };
            // One place belongs to the unvoiced candidate.
            if maxima.len() + 1 < self.max_candidates {
                maxima.push(maximum);
                continue;
            }
            let mut weakest = 2.0;
            let mut place = None;
            for (i, other) in maxima.iter().enumerate() {
                let strength = favored(&other.candidate);
                if strength < weakest {
                    weakest = strength;
                    place = Some(i);
                }
            }
            if let Some(i) = place
                && favored(&maximum.candidate) > weakest
            {
                maxima[i] = maximum;
            }
        }
    }
}

/// A peak of the autocorrelation before its place is refined.
#[derive(Clone, Copy, Debug)]
struct Maximum {
    lag: usize,
    candidate: Candidate,
}

/// Buffers of one thread.
struct Workspace {
    frame: Vec<f64>,
    spectrum: Vec<Complex<f64>>,
    autocorrelation: Vec<f64>,
    /// Normalized autocorrelation from the longest negative lag to the longest positive one.
    correlation: Vec<f64>,
    maxima: Vec<Maximum>,
    scratch: Vec<Complex<f64>>,
}

impl Workspace {
    fn new(tracker: &Tracker<'_>) -> Self {
        let scratch = tracker
            .forward
            .get_scratch_len()
            .max(tracker.inverse.get_scratch_len());
        Self {
            frame: tracker.forward.make_input_vec(),
            spectrum: tracker.forward.make_output_vec(),
            autocorrelation: tracker.inverse.make_output_vec(),
            correlation: vec![0.0; 2 * tracker.interpolation_lag + 1],
            maxima: Vec::with_capacity(tracker.max_candidates),
            scratch: vec![Complex::default(); scratch],
        }
    }

    /// The autocorrelation of `frame` is the inverse transform of its power spectrum. It
    /// overwrites `frame`; its scale is arbitrary.
    fn autocorrelate(&mut self, tracker: &Tracker<'_>) {
        // The transforms fail only on buffers of the wrong length, and these come from the plan.
        let forward = tracker.forward.process_with_scratch(
            &mut self.frame,
            &mut self.spectrum,
            &mut self.scratch,
        );
        debug_assert!(forward.is_ok());
        for bin in &mut self.spectrum {
            *bin = Complex::new(bin.norm_sqr(), 0.0);
        }
        let inverse = tracker.inverse.process_with_scratch(
            &mut self.spectrum,
            &mut self.autocorrelation,
            &mut self.scratch,
        );
        debug_assert!(inverse.is_ok());
    }
}

/// Heights above 1 come from windows too short for the period; they count as their inverse.
fn reflect(strength: f64) -> f64 {
    if strength > 1.0 {
        1.0 / strength
    } else {
        strength
    }
}

fn log2(x: f64) -> f64 {
    x.ln() * LOG2_E
}

/// Largest distance from `center`.
fn peak(values: &[f64], center: f64) -> f64 {
    values
        .iter()
        .fold(0.0, |peak: f64, v| peak.max((v - center).abs()))
}

fn global_peak(samples: &[f32]) -> f64 {
    let samples: Vec<f64> = samples.iter().map(|v| f64::from(*v)).collect();
    crate::numeric::mean(&samples).map_or(0.0, |mean| peak(&samples, mean))
}

/// The cheapest way through the candidates of all frames (Viterbi), which weighs their strength
/// against octave jumps and changes of voicing. `None` is an unvoiced frame.
fn best_path(frames: &[FrameCandidates], time_step: f64, ceiling: f64) -> Vec<Option<f64>> {
    // The costs were set for frames 10 ms apart.
    let per_step = 0.01 / time_step;
    let octave_jump_cost = OCTAVE_JUMP_COST * per_step;
    let voicing_change_cost = VOICED_UNVOICED_COST * per_step;

    // State 0 of a frame is unvoiced and state i + 1 its voiced candidate i. `from` holds, for
    // every state of every frame, the best state of the frame before.
    let mut from: Vec<usize> = Vec::new();
    let mut starts: Vec<usize> = Vec::with_capacity(frames.len());
    let mut previous: Vec<f64> = Vec::new();
    let mut current: Vec<f64> = Vec::new();
    // Logarithms of the candidate frequencies, kept from one frame to the next.
    let mut previous_log2: Vec<f64> = Vec::new();
    let mut current_log2: Vec<f64> = Vec::new();

    for (index, frame) in frames.iter().enumerate() {
        let silence = 2.0 - frame.intensity / (SILENCE_THRESHOLD / (1.0 + VOICING_THRESHOLD));
        current.clear();
        current.push(VOICING_THRESHOLD + silence.max(0.0));
        current_log2.clear();
        for c in &frame.voiced {
            current.push(c.strength - OCTAVE_COST * log2(ceiling / c.frequency));
            current_log2.push(log2(c.frequency));
        }
        starts.push(from.len());
        if index == 0 {
            from.resize(current.len(), 0);
        } else {
            for (state, value) in current.iter_mut().enumerate() {
                let own = *value;
                let mut best = f64::NEG_INFINITY;
                let mut place = 0;
                for (before, so_far) in previous.iter().enumerate() {
                    let cost = match (state, before) {
                        (0, 0) => 0.0,
                        (0, _) | (_, 0) => voicing_change_cost,
                        (now, before) => {
                            octave_jump_cost
                                * (previous_log2[before - 1] - current_log2[now - 1]).abs()
                        }
                    };
                    let total = so_far - cost + own;
                    if total > best {
                        best = total;
                        place = before;
                    }
                }
                *value = best;
                from.push(place);
            }
        }
        std::mem::swap(&mut previous, &mut current);
        std::mem::swap(&mut previous_log2, &mut current_log2);
    }

    let mut state = 0;
    for (candidate, total) in previous.iter().enumerate() {
        if *total > previous[state] {
            state = candidate;
        }
    }
    let mut path = vec![None; frames.len()];
    for (index, frame) in frames.iter().enumerate().rev() {
        path[index] = state
            .checked_sub(1)
            .map(|voiced| frame.voiced[voiced].frequency);
        state = from[starts[index] + state];
    }
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 16_000;

    fn params(floor_hz: f64, ceiling_hz: f64) -> PitchParams {
        PitchParams {
            time_step: 0.01,
            floor_hz,
            ceiling_hz,
        }
    }

    fn voice(f0: f64, seconds: f64) -> Vec<f32> {
        (0..(seconds * f64::from(RATE)) as usize)
            .map(|i| {
                let phase = 2.0 * PI * f0 * i as f64 / f64::from(RATE);
                (0.4 * phase.sin() + 0.2 * (2.0 * phase).sin()) as f32
            })
            .collect()
    }

    #[test]
    fn a_steady_voice_reads_its_own_frequency() {
        for f0 in [70.0, 123.4, 311.0, 640.0] {
            let samples = voice(f0, 0.5);
            let pitch = Pitch::analyze(&Sound::new(&samples, RATE), &params(50.0, 800.0)).unwrap();
            assert_eq!(pitch.frames.len(), 45);
            for frame in &pitch.frames {
                let read = frame.f0.unwrap();
                assert!((read - f0).abs() < 0.05, "{read} for {f0}");
            }
        }
    }

    #[test]
    fn silence_and_a_constant_are_unvoiced() {
        for level in [0.0, 0.5] {
            let samples = vec![level; 8000];
            let pitch = Pitch::analyze(&Sound::new(&samples, RATE), &params(75.0, 600.0)).unwrap();
            assert!(pitch.frames.iter().all(|f| f.f0.is_none()));
        }
    }

    #[test]
    fn what_cannot_be_analyzed_is_an_error() {
        let samples = voice(150.0, 0.05);
        let sound = Sound::new(&samples, RATE);
        assert!(matches!(
            Pitch::analyze(&sound, &params(50.0, 800.0)),
            Err(AnalysisError::TooShort { .. })
        ));
        assert!(matches!(
            Pitch::analyze(&sound, &params(9000.0, 9500.0)),
            Err(AnalysisError::WindowTooShort { .. })
        ));
        assert!(matches!(
            Pitch::analyze(&Sound::new(&[], RATE), &params(50.0, 800.0)),
            Err(AnalysisError::TooShort { .. })
        ));
        let still = PitchParams {
            time_step: 0.0,
            ..params(75.0, 600.0)
        };
        assert_eq!(Pitch::analyze(&sound, &still), Err(AnalysisError::TimeStep));
    }

    #[test]
    fn the_result_does_not_depend_on_the_number_of_threads() {
        let mut samples = voice(180.0, 1.0);
        samples.extend(voice(95.0, 1.0));
        let analyze = |threads| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(|| Pitch::analyze(&Sound::new(&samples, RATE), &params(50.0, 800.0)))
                .unwrap()
        };
        assert_eq!(analyze(1), analyze(7));
    }
}
