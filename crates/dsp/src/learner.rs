//! Record yourself and compare: a learner's take measured exactly like the clip, and the two
//! contours described in words.
//!
//! The question is the one PhonoTrainer always asks, what does the native speaker do here, so
//! nothing in this module grades the learner: no score, no percentage of correctness. Pitch is
//! compared in semitones from each recording's own median: the melody, not the voice, so a low
//! adult imitating a child overlays cleanly.

mod compare;
mod measure;

pub use compare::{
    Comparison, Observation, ObservationKey, ObservationKind, OverlayPoint, PeakReading, Reading,
    compare,
};
pub use measure::{
    ContourPoint, MAX_SPAN_S, MAX_TAKE_S, MIN_SPAN_S, MIN_TAKE_S, Peak, PeakPlace, PitchContour,
    TAKE_SLACK_S, Take, TakeError, check_span, clip_part, measure_clip, measure_excerpt,
    measure_take,
};
#[cfg(test)]
pub(crate) use measure::{Frame, measure, speech_span};
