//! Continuous voicing: octave errors inside it, and how it ends.

use pt_domain::analysis::Contour;

use super::{Prosody, within};
use crate::{
    TimeSpan,
    numeric::{Sorted, fitted_slope, semitones_between},
    praat::PitchFrame,
};

// Octave errors: for a few frames the tracker locks onto a harmonic or a subharmonic, which
// drags the quantiles of a short turn. A short run far from the median of its turn is folded by
// whole octaves toward it. A long one is left alone: it is a second voice, not an error.
const OCTAVE_SUSPECT_ST: f64 = 9.0;
const OCTAVE_SUSPECT_MAX_FRAMES: usize = 15;

/// The end of a phrase, over which its final movement is measured.
const FINAL_TAIL_S: f64 = 0.35;
/// Above the perceptual threshold for a glide this long (1.3 st/s, 't Hart 1976). In semitones,
/// so that the same melody reads the same in a bass and in a child.
pub(super) const FINAL_SLOPE_ST_PER_S: f64 = 3.0;
// Voicing is continuous across one or two dropped frames, but not across a jump that speech
// cannot make in 10 ms (an octave error, or the next speaker): a line fitted across such breaks
// gives slopes no voice has.
const MAX_GAP_S: f64 = 0.03;
const MAX_JUMP_ST: f64 = 4.0;
/// A final run shorter than this (0.1 s) is a blip, often the next speaker: the one before it
/// is measured.
const FINAL_MIN_FRAMES: usize = 10;

#[derive(Clone, Copy, Debug)]
struct VoicedPoint {
    frame: usize,
    time: f64,
    /// Semitones above 1 Hz.
    st: f64,
}

fn voiced_points(frames: &[PitchFrame]) -> Vec<VoicedPoint> {
    frames
        .iter()
        .enumerate()
        .filter_map(|(frame, f)| {
            Some(VoicedPoint {
                frame,
                time: f.time,
                st: semitones_between(1.0, f.f0?),
            })
        })
        .collect()
}

fn continuous(a: &VoicedPoint, b: &VoicedPoint) -> bool {
    b.time - a.time <= MAX_GAP_S + 1e-6 && (b.st - a.st).abs() <= MAX_JUMP_ST
}

/// The frames with their short octave errors moved by whole octaves toward the median.
pub fn fold_octave_errors(frames: &[PitchFrame]) -> Vec<PitchFrame> {
    let median =
        |points: &[VoicedPoint]| Sorted::new(points.iter().map(|p| p.st).collect()).median();
    let mut folded = frames.to_vec();
    let points = voiced_points(frames);
    let Some(center) = median(&points) else {
        return folded;
    };
    for run in points.chunk_by(continuous) {
        if run.len() > OCTAVE_SUSPECT_MAX_FRAMES {
            continue;
        }
        let Some(offset) = median(run).map(|m| m - center) else {
            continue;
        };
        if offset.abs() >= OCTAVE_SUSPECT_ST {
            let octaves = (offset / 12.0).round_ties_even();
            for point in run {
                let f0 = &mut folded[point.frame].f0;
                *f0 = f0.map(|hz| hz / octaves.exp2());
            }
        }
    }
    folded
}

/// What a final slope, in semitones per second, is called. No slope counts as flat.
pub fn contour_of_slope(slope_st_per_s: Option<f64>) -> Contour {
    match slope_st_per_s {
        Some(slope) if slope > FINAL_SLOPE_ST_PER_S => Contour::Rising,
        Some(slope) if slope < -FINAL_SLOPE_ST_PER_S => Contour::Falling,
        _ => Contour::Flat,
    }
}

impl Prosody {
    /// Slope of F0 at the end of the last continuous voicing of a span, in semitones per
    /// second. `None` when no voicing lasts long enough to tell.
    pub fn final_slope(&self, span: TimeSpan) -> Option<f64> {
        let points = voiced_points(within(&self.pitch, span));
        let run = points
            .chunk_by(continuous)
            .rev()
            .find(|run| run.len() >= FINAL_MIN_FRAMES)?;
        let tail_start = run.last()?.time - FINAL_TAIL_S;
        let tail: Vec<(f64, f64)> = run
            .iter()
            .filter(|p| p.time >= tail_start)
            .map(|p| (p.time, p.st))
            .collect();
        fitted_slope(&tail)
    }
}
