//! Calls recorded while the previous application ran its own test suite: the same arguments must
//! give the same results. The data is not committed (see `tests/common`).

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{
    TimeSpan,
    learner::{Frame, PitchContour, compare, measure, speech_span},
    praat::{IntensityFrame, PitchFrame},
    prosody::{
        F0Range, Prosody, SpokenWord, TurnRange, contour_of_slope, fold_octave_errors,
        most_prominent, split_units, unit_type,
    },
};

#[path = "../tests/common/mod.rs"]
mod common;

#[derive(Deserialize)]
struct Call {
    args: Value,
    result: Value,
}

/// The state of the extractor when it was called.
#[derive(Deserialize)]
struct Extractor {
    f0_times: Vec<f64>,
    f0: Vec<Option<f64>>,
    intensity_times: Vec<f64>,
    intensity: Vec<f64>,
    ranges: Vec<(f64, f64, f64, f64)>,
}

impl From<Extractor> for Prosody {
    fn from(state: Extractor) -> Self {
        let pitch = pitch_frames(&state.f0_times, &state.f0);
        let intensity = state
            .intensity_times
            .into_iter()
            .zip(state.intensity)
            .map(|(time, db)| IntensityFrame { time, db })
            .collect();
        let ranges = state
            .ranges
            .into_iter()
            .map(|(start, end, floor_hz, ceiling_hz)| TurnRange {
                turn: TimeSpan::new(start, end),
                range: F0Range {
                    floor_hz,
                    ceiling_hz,
                },
            })
            .collect();
        Prosody::from_tracks(pitch, intensity, ranges)
    }
}

fn pitch_frames(times: &[f64], f0: &[Option<f64>]) -> Vec<PitchFrame> {
    times
        .iter()
        .zip(f0)
        .map(|(time, f0)| PitchFrame {
            time: *time,
            f0: *f0,
        })
        .collect()
}

fn read<T: serde::de::DeserializeOwned>(value: &Value) -> T {
    serde_json::from_value(value.clone()).unwrap()
}

fn span(args: &Value, start: &str, end: &str) -> TimeSpan {
    TimeSpan::new(read(&args[start]), read(&args[end]))
}

fn words(args: &Value) -> Vec<SpokenWord<'_>> {
    args["words"]
        .as_array()
        .unwrap()
        .iter()
        .map(|w| SpokenWord {
            text: w["word"].as_str().unwrap_or_default(),
            start: w["start"].as_f64().unwrap_or_default(),
            end: w["end"].as_f64().unwrap_or_default(),
            canonical_phones: w["canonical"].as_array().map_or(0, Vec::len),
        })
        .collect()
}

/// Runs every recorded call of one function and lists the results that differ.
fn replay(name: &str, call: impl Fn(&Value) -> Value) {
    let Some(folder) = common::local("parity/cases") else {
        return;
    };
    let calls: Vec<Call> = common::read(&folder.join(format!("{name}.json")));
    assert!(!calls.is_empty());
    let mut found = Vec::new();
    for (i, recorded) in calls.iter().enumerate() {
        let ours = call(&recorded.args);
        common::differences(&ours, &recorded.result, &format!("{name} {i}"), &mut found);
    }
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn prosody_functions() {
    replay("prosody.contour_label", |args| {
        json!(contour_of_slope(read(&args["slope_st"])))
    });
    replay("prosody.fold_octave_errors", |args| {
        let frames = pitch_frames(
            &read::<Vec<f64>>(&args["times"]),
            &read::<Vec<_>>(&args["f0"]),
        );
        json!(
            fold_octave_errors(&frames)
                .iter()
                .map(|f| f.f0)
                .collect::<Vec<_>>()
        )
    });
    replay("prosody.peak_index", |args| {
        json!(most_prominent(&read::<Vec<f64>>(&args["scores"])))
    });
    replay("prosody.split_units", |args| {
        json!(split_units(words(args).iter().map(|w| w.text)))
    });
    replay("prosody.unit_type", |args| {
        let tokens: Vec<String> = read(&args["tokens"]);
        json!(unit_type(
            &tokens.iter().map(String::as_str).collect::<Vec<_>>()
        ))
    });
}

fn prosody(args: &Value) -> Prosody {
    read::<Extractor>(&args["extractor"]).into()
}

#[test]
fn prosody_of_known_tracks() {
    replay("prosody_extractor.f0_track", |args| {
        json!(prosody(args).f0_track(span(args, "t0", "t1")))
    });
    replay("prosody_extractor.segment_stats", |args| {
        json!(prosody(args).stats(span(args, "t0", "t1")))
    });
    replay("prosody_extractor.intonation_units", |args| {
        json!(prosody(args).intonation_units(&words(args), read(&args["seg_end"])))
    });
    replay("prosody_extractor.word_prominence", |args| {
        json!(prosody(args).prominence(&words(args)))
    });
}

#[test]
fn final_slopes_of_known_tracks() {
    let Some(folder) = common::local("parity/cases") else {
        return;
    };
    let calls: Vec<Call> = common::read(&folder.join("prosody_extractor.final_slope.json"));
    for (i, call) in calls.iter().enumerate() {
        let ours = prosody(&call.args).final_slope(span(&call.args, "t0", "t1"));
        let theirs: Option<f64> = read(&call.result);
        // A least-squares line has no exact answer in floating point; it is stored to 0.1 st/s.
        match (ours, theirs) {
            (Some(ours), Some(theirs)) => {
                assert!((ours - theirs).abs() < 1e-9, "{i}: {ours} {theirs}")
            }
            _ => assert_eq!(ours, theirs, "{i}"),
        }
    }
}

#[test]
fn learner_functions() {
    replay("learner_audio.speech_span", |args| {
        let sounding: Vec<bool> = read(&args["sounding"]);
        let times: Vec<f64> = read(&args["times"]);
        let frames: Vec<Frame> = pitch_frames(&times, &read::<Vec<_>>(&args["hz"]))
            .iter()
            .zip(sounding)
            .map(|(frame, sounding)| Frame {
                time: frame.time,
                hz: frame.f0,
                db: 0.0,
                sounding,
            })
            .collect();
        json!(speech_span(&frames).map(|s| (s.start, s.end)))
    });
    replay("learner_audio.measure", |args| {
        json!(measure(&prosody(args), span(args, "start", "end")))
    });
}

#[test]
fn comparisons() {
    replay("learner_audio.compare", |args| {
        json!(compare(&contour(&args["native"]), &contour(&args["take"])))
    });
}

/// The tests of the previous application compared contours with only the fields they needed.
fn contour(partial: &Value) -> PitchContour {
    let mut full = json!({
        "start": 0.0, "end": 0.0, "speech": null, "speech_s": null, "voiced_s": 0.0,
        "median_hz": null, "f0_floor": 50.0, "f0_ceiling": 800.0, "range_st": null,
        "final_contour": null, "final_slope_st": null, "peak": null, "pauses": [], "track": [],
    });
    for (field, value) in partial.as_object().unwrap() {
        full[field] = value.clone();
    }
    if let Some(peak) = full["peak"].as_object_mut() {
        for field in ["time", "position", "st"] {
            peak.entry(field).or_insert(json!(0.0));
        }
    }
    serde_json::from_value(full).unwrap()
}
