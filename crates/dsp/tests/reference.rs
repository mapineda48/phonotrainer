//! The Praat port and the measures on it against committed references, on signals built here.
//! `fixtures/generate.py` wrote the references with Praat and the previous application.
#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{collections::BTreeMap, f64::consts::PI, path::Path};

use pt_domain::Audio;
use pt_dsp::{
    Sound, TimeSpan,
    learner::{compare, measure_take},
    praat::{Intensity, Pitch, PitchParams},
    prosody::{Prosody, SpokenWord},
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

const RATE: u32 = 16_000;

#[derive(Deserialize)]
struct Reference {
    signals: BTreeMap<String, Signal>,
    comparison: Value,
}

#[derive(Deserialize)]
struct Signal {
    parts: Vec<(f64, f64, f64, f64, f64)>,
    samples: usize,
    checksum: i64,
    pitch: Vec<PitchReference>,
    intensity: IntensityReference,
    #[serde(default)]
    turns: Vec<Turn>,
    words: Option<Words>,
    contour: Option<Value>,
}

#[derive(Deserialize)]
struct PitchReference {
    floor: f64,
    ceiling: f64,
    first: f64,
    f0: Vec<Option<f64>>,
}

#[derive(Deserialize)]
struct IntensityReference {
    first: f64,
    db: Vec<f64>,
}

#[derive(Deserialize)]
struct Turn {
    span: (f64, f64),
    stats: Value,
}

#[derive(Deserialize)]
struct Words {
    words: Vec<(String, f64, f64, usize)>,
    units: Value,
    prominence: Value,
}

fn reference() -> Reference {
    common::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/reference.json"))
}

fn build(signal: &Signal) -> Audio {
    let mut state = 48_u32;
    let mut samples = Vec::new();
    for &(first, last, seconds, voice, noise) in &signal.parts {
        for i in 0..(seconds * f64::from(RATE)).round() as usize {
            let t = i as f64 / f64::from(RATE);
            let phase = 2.0 * PI * (first * t + (last - first) * t * t / (2.0 * seconds));
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let tone = 0.6 * phase.sin() + 0.3 * (2.0 * phase).sin() + 0.1 * (3.0 * phase).sin();
            let value = voice * tone + noise * (f64::from(state >> 16) / 32_768.0 - 1.0);
            samples.push((value * 32_767.0 + 0.5).floor() as i16);
        }
    }
    let checksum: i64 = samples
        .iter()
        .enumerate()
        .map(|(i, v)| i64::from(*v) * (i as i64 % 251 + 1))
        .sum();
    assert_eq!((samples.len(), checksum), (signal.samples, signal.checksum));
    Audio {
        samples: samples.iter().map(|v| f32::from(*v) / 32_768.0).collect(),
        sample_rate: RATE,
    }
}

fn assert_same(ours: impl Serialize, theirs: &Value, what: &str) {
    let mut found = Vec::new();
    common::differences(
        &serde_json::to_value(ours).unwrap(),
        theirs,
        what,
        &mut found,
    );
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn pitch_is_that_of_praat() {
    for (name, signal) in &reference().signals {
        let audio = build(signal);
        for expected in &signal.pitch {
            let params = PitchParams {
                time_step: 0.01,
                floor_hz: expected.floor,
                ceiling_hz: expected.ceiling,
            };
            let pitch = Pitch::analyze(&Sound::from(&audio), &params).unwrap();
            assert_eq!(pitch.frames.len(), expected.f0.len(), "{name}");
            for (i, (frame, f0)) in pitch.frames.iter().zip(&expected.f0).enumerate() {
                assert!((frame.time - (expected.first + i as f64 * 0.01)).abs() < 1e-9);
                match (frame.f0, f0) {
                    (Some(ours), Some(theirs)) => {
                        assert!((ours - theirs).abs() < 1e-3, "{name} {i}: {ours} {theirs}");
                    }
                    (ours, theirs) => assert_eq!(ours, *theirs, "{name} {i}"),
                }
            }
        }
    }
}

#[test]
fn intensity_is_that_of_praat() {
    for (name, signal) in &reference().signals {
        let audio = build(signal);
        let intensity = Intensity::analyze(&Sound::from(&audio), 65.0, 0.01).unwrap();
        assert_eq!(intensity.frames.len(), signal.intensity.db.len(), "{name}");
        for (i, (frame, db)) in intensity
            .frames
            .iter()
            .zip(&signal.intensity.db)
            .enumerate()
        {
            let time = signal.intensity.first + i as f64 * 0.01;
            assert!((frame.time - time).abs() < 1e-9, "{name} {i}");
            assert!(
                (frame.db - db).abs() < 1e-6,
                "{name} {i}: {} {db}",
                frame.db
            );
        }
    }
}

#[test]
fn prosody_is_that_of_the_previous_application() {
    for (name, signal) in &reference().signals {
        let audio = build(signal);
        let sound = Sound::from(&audio);
        let turns: Vec<TimeSpan> = signal
            .turns
            .iter()
            .map(|t| TimeSpan::new(t.span.0, t.span.1))
            .collect();
        let prosody = Prosody::analyze(&sound, &turns).unwrap();
        for (span, turn) in turns.iter().zip(&signal.turns) {
            assert_same(prosody.stats(*span), &turn.stats, name);
        }
        if let Some(expected) = &signal.words {
            let words: Vec<SpokenWord<'_>> = expected
                .words
                .iter()
                .map(|(text, start, end, canonical_phones)| SpokenWord {
                    text,
                    start: *start,
                    end: *end,
                    canonical_phones: *canonical_phones,
                })
                .collect();
            let prosody = Prosody::analyze_one_turn(&sound).unwrap();
            let units = prosody.intonation_units(&words, Some(1.6));
            assert_same(units, &expected.units, name);
            assert_same(prosody.prominence(&words), &expected.prominence, name);
        }
    }
}

#[test]
fn takes_and_their_comparison_are_those_of_the_previous_application() {
    let reference = reference();
    let contour = |name: &str| {
        let signal = &reference.signals[name];
        let contour = measure_take(&build(signal)).unwrap().contour;
        assert_same(&contour, signal.contour.as_ref().unwrap(), name);
        contour
    };
    let comparison = compare(&contour("falling"), &contour("rising"));
    assert_same(comparison, &reference.comparison, "comparison");
}
