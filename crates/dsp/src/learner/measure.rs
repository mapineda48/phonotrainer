//! One pitch contour: where the speech is, how its pitch moves, and how it ends.

use std::ops::Range;

use pt_domain::{
    Audio,
    analysis::Contour,
    num::{round_ms, round_to},
};
use serde::{Deserialize, Serialize};

use crate::{
    Sound, TimeSpan,
    numeric::{Sorted, interpolate, semitones_between},
    praat::AnalysisError,
    prosody::{MIN_VOICED_FOR_RANGE_STATS, Prosody, TIME_STEP, contour_of_slope, within},
};

/// The interface stops recording on its own here.
pub const MAX_TAKE_S: f64 = 30.0;
/// What a recorder may still deliver after it was told to stop.
pub const TAKE_SLACK_S: f64 = 0.5;
pub const MIN_TAKE_S: f64 = 0.25;
/// A longer stretch of the clip is not something to shadow in one breath.
pub const MAX_SPAN_S: f64 = 30.0;
pub const MIN_SPAN_S: f64 = 0.05;
/// Less voicing than this is a click or a breath, not a voice.
const MIN_TAKE_VOICED_S: f64 = 0.1;
/// Audio read around a stretch of the clip, so that the analysis has context.
const CLIP_CONTEXT_S: f64 = 0.5;

// A frame sounds when it is within this of the loudest one, Praat's own default for finding
// silences. Speech is anchored on voicing and grown outward over the sounding frames, a
// voiceless onset or coda, across silences as short as a stop closure. What lies farther away is
// a breath, the click of a button or the room.
const SILENCE_DB: f64 = 25.0;
const EDGE_UNVOICED_S: f64 = 0.25;
const BRIDGE_S: f64 = 0.12;
/// Without any voicing, a sounding run shorter than this is a click.
const MIN_SOUNDING_S: f64 = 0.05;
/// A silence this long inside the speech is a pause and not a stop closure (the classic
/// threshold of Goldman-Eisler).
const PAUSE_MIN_S: f64 = 0.25;

/// A narrower pitch range is fairly level, with no peak worth placing.
pub(super) const LEVEL_RANGE_ST: f64 = 2.0;
/// Frames (50 ms) of the running median that keeps a one-frame glitch from being the peak.
const PEAK_SMOOTH_FRAMES: usize = 5;
const PEAK_EARLY: f64 = 1.0 / 3.0;
const PEAK_LATE: f64 = 2.0 / 3.0;

/// Absorbs the rounding of times that sit on a limit.
pub(super) const TIME_TOLERANCE_S: f64 = 1e-9;

/// A recording or a stretch of the clip that cannot be measured.
#[derive(Clone, Debug, PartialEq, thiserror::Error)]
pub enum TakeError {
    #[error("the span must satisfy 0 ≤ start < end")]
    SpanOrder,
    #[error("spans are limited to {MAX_SPAN_S:.0} seconds")]
    SpanTooLong,
    #[error("the span is too short to measure")]
    SpanTooShort,
    #[error("the span lies outside this analysis's audio")]
    SpanOutsideAudio,
    #[error("recordings are limited to {MAX_TAKE_S:.0} seconds")]
    TooLong,
    #[error("the recording is too short to measure")]
    TooShort,
    #[error("no voice could be heard in the recording")]
    NoVoice,
    #[error(transparent)]
    Analysis(#[from] AnalysisError),
}

impl TakeError {
    /// A stable name for the interface, which chooses its own words for each.
    pub const fn code(&self) -> &'static str {
        match self {
            TakeError::SpanOrder
            | TakeError::SpanTooLong
            | TakeError::SpanTooShort
            | TakeError::SpanOutsideAudio => "bad_span",
            TakeError::TooLong => "too_long",
            TakeError::TooShort | TakeError::Analysis(_) => "too_short",
            TakeError::NoVoice => "no_voice",
        }
    }
}

/// The pitch of a recording or of a stretch of the clip, ready to draw and to compare.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct PitchContour {
    pub start: f64,
    pub end: f64,
    /// Without the silence before and after. `None` when nothing sounds.
    pub speech: Option<TimeSpan>,
    pub speech_s: Option<f64>,
    /// Voiced time inside the speech.
    pub voiced_s: f64,
    pub median_hz: Option<f64>,
    pub f0_floor: f64,
    pub f0_ceiling: f64,
    /// From the 5th to the 95th percentile, in semitones. `None` with too little voicing.
    pub range_st: Option<f64>,
    /// `None` when the end has too little voicing to tell, which is not the same as flat.
    pub final_contour: Option<Contour>,
    pub final_slope_st: Option<f64>,
    /// `None` when the pitch is fairly level.
    pub peak: Option<Peak>,
    pub pauses: Vec<TimeSpan>,
    pub track: Vec<ContourPoint>,
}

/// One frame of a contour, written as `[time, hz, st, db]`. Pitch is `None` on unvoiced frames:
/// nothing is interpolated, so a chart draws the gaps.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[cfg_attr(
    feature = "typescript",
    ts(type = "[time: number, hz: number | null, st: number | null, db: number]")
)]
#[serde(
    from = "(f64, Option<f64>, Option<f64>, f64)",
    into = "(f64, Option<f64>, Option<f64>, f64)"
)]
pub struct ContourPoint {
    pub time: f64,
    pub hz: Option<f64>,
    /// Semitones from the median of the recording.
    pub st: Option<f64>,
    pub db: f64,
}

impl From<(f64, Option<f64>, Option<f64>, f64)> for ContourPoint {
    fn from((time, hz, st, db): (f64, Option<f64>, Option<f64>, f64)) -> Self {
        Self { time, hz, st, db }
    }
}

impl From<ContourPoint> for (f64, Option<f64>, Option<f64>, f64) {
    fn from(point: ContourPoint) -> Self {
        (point.time, point.hz, point.st, point.db)
    }
}

/// The highest point of the pitch.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Peak {
    pub time: f64,
    /// 0 at the start of the speech, 1 at its end.
    pub position: f64,
    #[serde(rename = "where")]
    pub place: PeakPlace,
    pub st: f64,
}

/// The third of the speech a peak falls in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub enum PeakPlace {
    Early,
    Middle,
    Late,
}

/// A learner's recording, measured.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct Take {
    #[serde(flatten)]
    pub contour: PitchContour,
    /// The whole recording, silence included.
    pub duration_s: f64,
}

/// Measures a learner's recording: one speaker turn, its F0 range adapted over all of it.
pub fn measure_take(audio: &Audio) -> Result<Take, TakeError> {
    let duration = audio.duration();
    if duration > MAX_TAKE_S + TAKE_SLACK_S {
        return Err(TakeError::TooLong);
    }
    if duration.is_nan() || duration < MIN_TAKE_S {
        return Err(TakeError::TooShort);
    }
    let sound = Sound::from(audio);
    let prosody = Prosody::analyze_one_turn(&sound)?;
    let contour = measure(&prosody, sound.span());
    if contour.voiced_s < MIN_TAKE_VOICED_S {
        return Err(TakeError::NoVoice);
    }
    Ok(Take {
        contour,
        duration_s: round_ms(duration),
    })
}

/// Measures a stretch of the clip like a take. `turn` is the phrase it belongs to: the F0 range
/// is adapted over that turn, as the analysis did.
pub fn measure_clip(
    audio: &Audio,
    span: TimeSpan,
    turn: Option<TimeSpan>,
) -> Result<PitchContour, TakeError> {
    let part = clip_part(span, turn, audio.sample_rate, audio.samples.len())?;
    let start = part.start as f64 / f64::from(audio.sample_rate);
    let excerpt = Sound::starting_at(&audio.samples[part], audio.sample_rate, start);
    measure_excerpt(&excerpt, span, turn)
}

/// The samples of a clip that [`measure_excerpt`] needs, for a clip too long to be read whole.
pub fn clip_part(
    span: TimeSpan,
    turn: Option<TimeSpan>,
    sample_rate: u32,
    samples: usize,
) -> Result<Range<usize>, TakeError> {
    check_span(span)?;
    let rate = f64::from(sample_rate);
    let from = turn.map_or(span.start, |t| t.start.min(span.start)) - CLIP_CONTEXT_S;
    let to = turn.map_or(span.end, |t| t.end.max(span.end)) + CLIP_CONTEXT_S;
    let (from, to) = (from.max(0.0), to.min(samples as f64 / rate));
    if span.end <= from || span.start >= to || to - from <= MIN_SPAN_S {
        return Err(TakeError::SpanOutsideAudio);
    }
    Ok((from * rate) as usize..((to * rate).ceil() as usize).min(samples))
}

/// [`measure_clip`] given only the part of the clip that [`clip_part`] names.
pub fn measure_excerpt(
    excerpt: &Sound<'_>,
    span: TimeSpan,
    turn: Option<TimeSpan>,
) -> Result<PitchContour, TakeError> {
    let prosody = match turn {
        Some(turn) => Prosody::analyze(excerpt, &[turn])?,
        None => Prosody::analyze_one_turn(excerpt)?,
    };
    let inside = TimeSpan::new(span.start, span.end.min(excerpt.span().end));
    Ok(measure(&prosody, inside))
}

/// Whether a stretch of the clip is one that can be asked for.
pub fn check_span(span: TimeSpan) -> Result<(), TakeError> {
    if !(span.start.is_finite() && span.end.is_finite())
        || span.start < 0.0
        || span.end <= span.start
    {
        return Err(TakeError::SpanOrder);
    }
    if span.duration() > MAX_SPAN_S {
        return Err(TakeError::SpanTooLong);
    }
    if span.duration() < MIN_SPAN_S {
        return Err(TakeError::SpanTooShort);
    }
    Ok(())
}

/// A frame with everything known about it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Frame {
    pub(crate) time: f64,
    pub(crate) hz: Option<f64>,
    pub(crate) db: f64,
    pub(crate) sounding: bool,
}

pub(crate) fn measure(prosody: &Prosody, span: TimeSpan) -> PitchContour {
    let frames = frames_of(prosody, span);
    let speech = speech_span(&frames);
    let range = prosody.range_over(span);
    let mut contour = PitchContour {
        start: round_ms(span.start),
        end: round_ms(span.end),
        speech: speech.map(rounded),
        speech_s: speech.map(|s| round_ms(s.duration())),
        voiced_s: 0.0,
        median_hz: None,
        f0_floor: range.floor_hz,
        f0_ceiling: range.ceiling_hz,
        range_st: None,
        final_contour: None,
        final_slope_st: None,
        peak: None,
        pauses: Vec::new(),
        track: Vec::new(),
    };

    let mut median = None;
    if let Some(speech) = speech {
        let inside: Vec<Frame> = frames
            .iter()
            .filter(|f| {
                f.time >= speech.start - TIME_TOLERANCE_S && f.time <= speech.end + TIME_TOLERANCE_S
            })
            .copied()
            .collect();
        contour.pauses = pauses(&inside);
        median = Sorted::new(inside.iter().filter_map(|f| f.hz).collect()).median();
        if let Some(median) = median {
            let voiced: Vec<(f64, f64)> = inside
                .iter()
                .filter_map(|f| Some((f.time, semitones_between(median, f.hz?))))
                .collect();
            describe(&mut contour, prosody, speech, &voiced);
        }
    }
    contour.median_hz = median.map(|hz| round_to(hz, 1));
    contour.track = frames
        .iter()
        .map(|f| ContourPoint {
            time: round_ms(f.time),
            hz: f.hz.map(|hz| round_to(hz, 1)),
            st: median
                .zip(f.hz)
                .map(|(median, hz)| round_to(semitones_between(median, hz), 2)),
            db: round_to(f.db, 1),
        })
        .collect();
    contour
}

/// What the voiced frames of the speech (time, semitones from the median) say about its pitch.
fn describe(
    contour: &mut PitchContour,
    prosody: &Prosody,
    speech: TimeSpan,
    voiced: &[(f64, f64)],
) {
    contour.voiced_s = round_to(voiced.len() as f64 * TIME_STEP, 2);
    if voiced.len() >= MIN_VOICED_FOR_RANGE_STATS {
        let st = Sorted::new(voiced.iter().map(|v| v.1).collect());
        contour.range_st = st
            .percentile(5.0)
            .zip(st.percentile(95.0))
            .map(|(low, high)| round_to(high - low, 1));
    }
    if let Some(slope) = prosody.final_slope(speech) {
        contour.final_contour = Some(contour_of_slope(Some(slope)));
        contour.final_slope_st = Some(round_to(slope, 1));
    }
    if contour.range_st.is_some_and(|st| st >= LEVEL_RANGE_ST) {
        contour.peak = peak(voiced, speech);
    }
}

fn frames_of(prosody: &Prosody, span: TimeSpan) -> Vec<Frame> {
    let loudness: Vec<(f64, f64)> = prosody.intensity().iter().map(|f| (f.time, f.db)).collect();
    let mut frames: Vec<Frame> = within(prosody.pitch(), span)
        .iter()
        .filter_map(|f| {
            Some(Frame {
                time: f.time,
                hz: f.f0,
                db: interpolate(&loudness, f.time)?,
                sounding: false,
            })
        })
        .collect();
    let loudest = frames
        .iter()
        .map(|f| f.db)
        .fold(f64::NEG_INFINITY, f64::max);
    for frame in &mut frames {
        frame.sounding = frame.db >= loudest - SILENCE_DB;
    }
    frames
}

fn rounded(span: TimeSpan) -> TimeSpan {
    TimeSpan::new(round_ms(span.start), round_ms(span.end))
}

fn seconds(frames: usize) -> f64 {
    frames as f64 * TIME_STEP
}

/// From the first voiced frame to the last, each grown over the sounding frames next to it.
/// Without voicing, from the first to the last sounding run longer than a click.
pub(crate) fn speech_span(frames: &[Frame]) -> Option<TimeSpan> {
    let anchor = |f: &Frame| f.hz.is_some() && f.sounding;
    let (first, last) = match (
        frames.iter().position(anchor),
        frames.iter().rposition(anchor),
    ) {
        (Some(first), Some(last)) => (
            grow(frames[..=first].iter().rev()),
            grow(frames[last..].iter()),
        ),
        _ => {
            let mut runs = frames
                .chunk_by(|a, b| a.sounding == b.sounding)
                .filter(|run| run[0].sounding && seconds(run.len()) >= MIN_SOUNDING_S);
            let first = runs.next()?;
            let last = runs.next_back().unwrap_or(first);
            (first.first(), last.last())
        }
    };
    Some(TimeSpan::new(first?.time, last?.time))
}

/// Walks away from an anchor over sounding frames and short silences, and returns the last
/// sounding frame reached.
fn grow<'a>(mut outward: impl Iterator<Item = &'a Frame>) -> Option<&'a Frame> {
    let anchor = outward.next()?;
    let mut reached = anchor;
    let mut silent = 0;
    for frame in outward {
        if (frame.time - anchor.time).abs() > EDGE_UNVOICED_S + TIME_TOLERANCE_S {
            break;
        }
        if frame.sounding {
            reached = frame;
            silent = 0;
        } else {
            silent += 1;
            if seconds(silent) > BRIDGE_S {
                break;
            }
        }
    }
    Some(reached)
}

fn pauses(speech: &[Frame]) -> Vec<TimeSpan> {
    speech
        .chunk_by(|a, b| a.sounding == b.sounding)
        .filter(|run| !run[0].sounding && seconds(run.len()) >= PAUSE_MIN_S)
        .map(|run| rounded(TimeSpan::new(run[0].time, run[run.len() - 1].time)))
        .collect()
}

/// Median of each value and its neighbors, the end values repeated past the ends. Too few
/// values are returned as they are.
fn running_median(values: &[f64], width: usize) -> Vec<f64> {
    if values.len() < width {
        return values.to_vec();
    }
    let half = width / 2;
    let last = values.len() - 1;
    (0..values.len())
        .map(|center| {
            let around = (0..width).map(|i| values[(center + i).saturating_sub(half).min(last)]);
            Sorted::new(around.collect())
                .median()
                .unwrap_or(values[center])
        })
        .collect()
}

fn peak(voiced: &[(f64, f64)], speech: TimeSpan) -> Option<Peak> {
    let st: Vec<f64> = voiced.iter().map(|v| v.1).collect();
    let smooth = running_median(&st, PEAK_SMOOTH_FRAMES);
    let top = smooth.iter().copied().reduce(f64::max)?;
    // The median flattens a sharp top into a short plateau: its middle is the peak.
    let plateau: Vec<usize> = (0..smooth.len())
        .filter(|i| smooth[*i] >= top - 1e-9)
        .collect();
    let at = *plateau.get(plateau.len() / 2)?;
    let time = voiced[at].0;
    let position = if speech.duration() <= 0.0 {
        0.5
    } else {
        ((time - speech.start) / speech.duration()).clamp(0.0, 1.0)
    };
    Some(Peak {
        time: round_ms(time),
        position: round_to(position, 2),
        place: if position < PEAK_EARLY {
            PeakPlace::Early
        } else if position > PEAK_LATE {
            PeakPlace::Late
        } else {
            PeakPlace::Middle
        },
        st: round_to(smooth[at], 1),
    })
}

#[cfg(test)]
mod tests;
