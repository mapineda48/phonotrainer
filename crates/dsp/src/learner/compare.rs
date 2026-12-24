//! Two contours laid over each other, and how they differ, in plain words.

use pt_domain::{
    analysis::Contour,
    num::{round_ms, round_to},
};
use serde::Serialize;

use super::measure::{LEVEL_RANGE_ST, PeakPlace, PitchContour, TIME_TOLERANCE_S};
use crate::{numeric::compensated_sum, prosody::TIME_STEP};

/// One speaker repeating a phrase varies by about this much, which is not worth a remark.
const LENGTH_SIMILAR_RATIO: f64 = 1.2;
// Two pitch ranges differ when both limits are passed. Differences of 1.5 st change perceived
// prominence (Rietveld & Gussenhoven 1985) and those listeners use are nearer 3 ('t Hart 1981);
// the ratio alone would call 1 st against 2 "twice as wide".
const RANGE_SIMILAR_RATIO: f64 = 1.5;
const RANGE_MIN_DIFF_ST: f64 = 2.0;

#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Comparison {
    /// Length of the take's speech over that of the clip's: how much the overlay stretches it.
    /// `None` when either has no speech.
    pub time_scale: Option<f64>,
    pub overlay: Vec<OverlayPoint>,
    pub observations: Vec<Observation>,
}

/// Both pitches at one moment, written as `[x, native, take]`: seconds from the start of the
/// clip's speech, and semitones from the median of each recording (`None` where unvoiced).
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "typescript",
    ts(type = "[x: number, native: number | null, take: number | null]")
)]
#[serde(into = "(f64, Option<f64>, Option<f64>)")]
pub struct OverlayPoint {
    pub x: f64,
    pub native_st: Option<f64>,
    pub take_st: Option<f64>,
}

impl From<OverlayPoint> for (f64, Option<f64>, Option<f64>) {
    fn from(point: OverlayPoint) -> Self {
        (point.x, point.native_st, point.take_st)
    }
}

/// One likeness or difference. Never a verdict.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Observation {
    pub key: ObservationKey,
    pub kind: ObservationKind,
    pub native: Option<Reading>,
    pub take: Option<Reading>,
    /// Take over clip, for lengths and ranges.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "typescript", ts(optional = nullable))]
    pub ratio: Option<f64>,
    pub text: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ObservationKey {
    Ending,
    Peak,
    Range,
    Length,
    Pauses,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum ObservationKind {
    Match,
    Mismatch,
    Same,
    Different,
    Similar,
    Narrower,
    Wider,
    Longer,
    Shorter,
    More,
    Fewer,
    Unmeasured,
}

/// What an observation read in one recording.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(untagged)]
pub enum Reading {
    /// How the pitch ends.
    Ending(Contour),
    /// Where it peaks.
    Peak(PeakReading),
    /// How many pauses there are.
    Count(u32),
    /// Semitones or seconds.
    Amount(f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PeakReading {
    Early,
    Middle,
    Late,
    /// The pitch stays fairly level, with no peak.
    Level,
}

/// Overlays a take on the clip and describes how they differ.
///
/// The take is stretched uniformly onto the clip, not warped (DTW): a warp would absorb the very
/// timing the comparison exists to show, a late peak or a stretched syllable, and on a smooth
/// contour with gaps it would pair frames that merely share a pitch. The stretch is reported as
/// `time_scale`, so nothing is hidden.
pub fn compare(native: &PitchContour, take: &PitchContour) -> Comparison {
    let (time_scale, overlay) = overlay(native, take).unwrap_or_default();
    let mut observations = vec![
        ending(native, take),
        peak(native, take),
        range(native, take),
        length(native, take),
    ];
    observations.extend(pauses(native, take));
    Comparison {
        time_scale,
        overlay,
        observations,
    }
}

fn overlay(native: &PitchContour, take: &PitchContour) -> Option<(Option<f64>, Vec<OverlayPoint>)> {
    let (ours, theirs) = (native.speech?, take.speech?);
    if ours.duration() <= 0.0 || theirs.duration() <= 0.0 {
        return None;
    }
    let scale = theirs.duration() / ours.duration();
    let points = native
        .track
        .iter()
        .filter(|p| {
            p.time >= ours.start - TIME_TOLERANCE_S && p.time <= ours.end + TIME_TOLERANCE_S
        })
        .map(|p| {
            let x = p.time - ours.start;
            let mapped = (theirs.start + x * scale).max(theirs.start).min(theirs.end);
            OverlayPoint {
                x: round_ms(x),
                native_st: p.st,
                take_st: semitones_at(take, mapped),
            }
        })
        .collect();
    Some((Some(round_to(scale, 2)), points))
}

/// The pitch of a contour at any time: between two voiced frames a line, next to a single one
/// its value, and elsewhere nothing.
fn semitones_at(contour: &PitchContour, time: f64) -> Option<f64> {
    let track = &contour.track;
    let after = track.partition_point(|p| p.time < time);
    let before = track.get(after.saturating_sub(1))?;
    let after = track.get(after).or(track.last())?;
    if let (Some(a), Some(b)) = (before.st, after.st)
        && after.time > before.time
    {
        let weight = (time - before.time) / (after.time - before.time);
        return Some(round_to(a + weight * (b - a), 2));
    }
    let distance = |p: &super::ContourPoint| (p.time - time).abs();
    let nearest_first = if distance(after) < distance(before) {
        [after, before]
    } else {
        [before, after]
    };
    nearest_first
        .into_iter()
        .filter(|p| distance(p) <= TIME_STEP + TIME_TOLERANCE_S)
        .find_map(|p| p.st)
        .map(|st| round_to(st, 2))
}

/// Whose measure is missing.
fn lacking(native_missing: bool, take_missing: bool) -> &'static str {
    match (native_missing, take_missing) {
        (true, true) => "either recording",
        (true, false) => "the original",
        _ => "your take",
    }
}

fn ending(native: &PitchContour, take: &PitchContour) -> Observation {
    let one = |contour| match contour {
        Contour::Rising => "rises",
        Contour::Falling => "falls",
        Contour::Flat => "stays level",
    };
    let (n, t) = (native.final_contour, take.final_contour);
    let (kind, text) = match (n, t) {
        (Some(n), Some(t)) if n == t => {
            let both = match n {
                Contour::Rising => "rise",
                Contour::Falling => "fall",
                Contour::Flat => "stay level",
            };
            (ObservationKind::Match, format!("Both {both} at the end."))
        }
        (Some(n), Some(t)) => (
            ObservationKind::Mismatch,
            format!("The original {} at the end; yours {}.", one(n), one(t)),
        ),
        _ => (
            ObservationKind::Unmeasured,
            format!(
                "There is too little continuous voicing at the end of {} to tell how it ends.",
                lacking(n.is_none(), t.is_none())
            ),
        ),
    };
    Observation {
        key: ObservationKey::Ending,
        kind,
        native: n.map(Reading::Ending),
        take: t.map(Reading::Ending),
        ratio: None,
        text,
    }
}

fn peak(native: &PitchContour, take: &PitchContour) -> Observation {
    let reading = |c: &PitchContour| {
        c.range_st?;
        Some(match c.peak.map(|p| p.place) {
            None => PeakReading::Level,
            Some(PeakPlace::Early) => PeakReading::Early,
            Some(PeakPlace::Middle) => PeakReading::Middle,
            Some(PeakPlace::Late) => PeakReading::Late,
        })
    };
    // `None` stands for a level pitch.
    let place = |reading| match reading {
        PeakReading::Early => Some("early"),
        PeakReading::Middle => Some("in the middle"),
        PeakReading::Late => Some("late"),
        PeakReading::Level => None,
    };
    let (n, t) = (reading(native), reading(take));
    let (kind, text) = match (n, t) {
        (Some(n), Some(t)) if n == t => (
            ObservationKind::Same,
            place(n).map_or_else(
                || "Both stay fairly level, with no clear pitch peak.".to_owned(),
                |place| format!("Both reach their highest pitch {place}."),
            ),
        ),
        (Some(n), Some(t)) => {
            let original = place(n).map_or_else(
                || "The original stays fairly level".to_owned(),
                |place| format!("The original's pitch peaks {place}"),
            );
            let yours = place(t).map_or_else(
                || "yours stays fairly level".to_owned(),
                |place| format!("yours peaks {place}"),
            );
            (ObservationKind::Different, format!("{original}; {yours}."))
        }
        _ => (
            ObservationKind::Unmeasured,
            format!(
                "There is too little voicing in {} to place a pitch peak.",
                lacking(n.is_none(), t.is_none())
            ),
        ),
    };
    Observation {
        key: ObservationKey::Peak,
        kind,
        native: n.map(Reading::Peak),
        take: t.map(Reading::Peak),
        ratio: None,
        text,
    }
}

fn range(native: &PitchContour, take: &PitchContour) -> Observation {
    let (n, t) = (native.range_st, take.range_st);
    let observation = |kind, ratio, text| Observation {
        key: ObservationKey::Range,
        kind,
        native: n.map(Reading::Amount),
        take: t.map(Reading::Amount),
        ratio,
        text,
    };
    let (Some(ours), Some(theirs)) = (n, t) else {
        let text = format!(
            "There is too little voicing in {} to measure a pitch range.",
            lacking(n.is_none(), t.is_none())
        );
        return observation(ObservationKind::Unmeasured, None, text);
    };
    let ratio = (ours > 0.0).then(|| round_to(theirs / ours, 2));
    if ours < LEVEL_RANGE_ST && theirs < LEVEL_RANGE_ST {
        let text =
            format!("Both stay within about {LEVEL_RANGE_ST:.0} semitones: a fairly level pitch.");
        return observation(ObservationKind::Similar, ratio, text);
    }
    let differ = (theirs - ours).abs() >= RANGE_MIN_DIFF_ST
        && ratio.is_none_or(|r| r >= RANGE_SIMILAR_RATIO || r <= 1.0 / RANGE_SIMILAR_RATIO);
    if !differ {
        let text = format!(
            "A similar pitch range: {theirs:.1} semitones in yours, {ours:.1} in the original."
        );
        return observation(ObservationKind::Similar, ratio, text);
    }
    let (kind, word) = if theirs < ours {
        (ObservationKind::Narrower, "narrower")
    } else {
        (ObservationKind::Wider, "wider")
    };
    let times = ratio.map(|r| format!(" ({r:.1}×)")).unwrap_or_default();
    let text = format!(
        "Your pitch moves over a {word} range: {theirs:.1} semitones, against {ours:.1} in the \
         original{times}."
    );
    observation(kind, ratio, text)
}

fn length(native: &PitchContour, take: &PitchContour) -> Observation {
    let observation = |kind, ratio, text| Observation {
        key: ObservationKey::Length,
        kind,
        native: native.speech_s.map(Reading::Amount),
        take: take.speech_s.map(Reading::Amount),
        ratio,
        text,
    };
    let measured = |c: &PitchContour| c.speech_s.filter(|s| *s != 0.0);
    let (n, t) = (measured(native), measured(take));
    let (Some(ours), Some(theirs)) = (n, t) else {
        let text = format!(
            "Could not tell where the speech starts and ends in {}.",
            lacking(n.is_none(), t.is_none())
        );
        return observation(ObservationKind::Unmeasured, None, text);
    };
    let ratio = round_to(theirs / ours, 2);
    // Decided on the ratio as the text shows it: "1.2× as long" never means "about the same" for
    // one take and "longer" for another.
    let shown = round_to(ratio, 1);
    let (kind, text) = if shown > LENGTH_SIMILAR_RATIO {
        (
            ObservationKind::Longer,
            format!(
                "You took {ratio:.1}× as long: {theirs:.2} s, against {ours:.2} s in the original."
            ),
        )
    } else if shown < 1.0 / LENGTH_SIMILAR_RATIO {
        (
            ObservationKind::Shorter,
            format!(
                "You were quicker: {theirs:.2} s, against {ours:.2} s in the original \
                 ({ratio:.1}× as long)."
            ),
        )
    } else {
        (
            ObservationKind::Similar,
            format!("About the same length: {theirs:.2} s, against {ours:.2} s in the original."),
        )
    };
    observation(kind, Some(ratio), text)
}

/// Only worth a remark when one recording pauses more than the other.
fn pauses(native: &PitchContour, take: &PitchContour) -> Option<Observation> {
    let times = |count: usize| match count {
        1 => "once".to_owned(),
        2 => "twice".to_owned(),
        n => format!("{n} times"),
    };
    let (n, t) = (native.pauses.len(), take.pauses.len());
    if n == t {
        return None;
    }
    let (kind, text) = if t > n {
        let total = compensated_sum(take.pauses.iter().map(|p| p.end - p.start + TIME_STEP));
        let original = if n == 0 {
            "the original runs straight through".to_owned()
        } else {
            format!("the original pauses {}", times(n))
        };
        (
            ObservationKind::More,
            format!(
                "You paused {} inside it ({total:.2} s in all); {original}.",
                times(t)
            ),
        )
    } else {
        let yours = if t == 0 {
            "you ran straight through".to_owned()
        } else {
            format!("you paused {}", times(t))
        };
        (
            ObservationKind::Fewer,
            format!("The original pauses {}; {yours}.", times(n)),
        )
    };
    Some(Observation {
        key: ObservationKey::Pauses,
        kind,
        native: Some(Reading::Count(n as u32)),
        take: Some(Reading::Count(t as u32)),
        ratio: None,
        text,
    })
}

#[cfg(test)]
mod tests;
