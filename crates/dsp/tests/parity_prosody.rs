//! Prosody and the learner's comparison against the previous application: every value it stored,
//! after its rounding.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stderr)]

mod common;

use std::path::Path;

use common::differences;
use pt_domain::{Audio, TimedPhone, analysis::Rhythm};
use pt_dsp::{
    Sound, TimeSpan,
    learner::{PitchContour, compare, measure_clip, measure_take},
    praat::PitchFrame,
    prosody::{
        Prosody, RhythmWord, SpokenWord, fold_octave_errors, most_prominent, rhythm,
        rhythm_summary, split_units, unit_type,
    },
};
use serde::Deserialize;
use serde_json::{Value, json};

#[derive(Deserialize)]
struct Recording {
    audio: String,
    turns: Vec<(f64, f64)>,
    ranges: Value,
    f0: Vec<Option<f64>>,
    segments: Vec<Segment>,
    rhythm_summary: Value,
}

#[derive(Deserialize)]
struct Segment {
    start: f64,
    end: f64,
    words: Vec<Word>,
    f0_stats: Value,
    f0_track: Value,
    final_slope: Option<f64>,
    units: Value,
    units_open: Value,
    prominence: Value,
    emphasis: Value,
    rhythm: Value,
}

#[derive(Deserialize)]
struct Word {
    word: String,
    start: f64,
    end: f64,
    canonical: Vec<Value>,
    real: Vec<RealPhone>,
    low_confidence: bool,
}

#[derive(Deserialize)]
struct RealPhone {
    phone: String,
    start: f64,
    end: f64,
}

#[derive(Deserialize)]
struct Learner {
    takes: Vec<TakeCase>,
    natives: Vec<NativeCase>,
    contours: Vec<PitchContour>,
    comparisons: Vec<ComparisonCase>,
}

#[derive(Deserialize)]
struct TakeCase {
    audio: String,
    result: Value,
}

#[derive(Deserialize)]
struct NativeCase {
    audio: String,
    start: f64,
    end: f64,
    turn: Option<(f64, f64)>,
    result: Value,
}

#[derive(Deserialize)]
struct ComparisonCase {
    native: usize,
    take: usize,
    result: Value,
}

#[derive(Deserialize)]
struct Functions {
    folds: Vec<Fold>,
    rhythms: Vec<RhythmCase>,
    units: Vec<UnitCase>,
    rhythm_summary: Value,
}

#[derive(Deserialize)]
struct Fold {
    times: Vec<f64>,
    f0: Vec<Option<f64>>,
    result: Vec<Option<f64>>,
}

#[derive(Deserialize)]
struct RhythmCase {
    words: Vec<Word>,
    result: Value,
}

#[derive(Deserialize)]
struct UnitCase {
    tokens: Vec<String>,
    split: Value,
    #[serde(rename = "type")]
    kind: Value,
}

fn audio(folder: &Path, name: &str) -> Audio {
    common::wav(&folder.join("audio").join(format!("{name}.wav")))
}

fn spoken(word: &Word) -> SpokenWord<'_> {
    SpokenWord {
        text: &word.word,
        start: word.start,
        end: word.end,
        canonical_phones: word.canonical.len(),
    }
}

fn rhythm_of(words: &[Word]) -> Option<Rhythm> {
    let phones: Vec<Vec<TimedPhone>> = words
        .iter()
        .map(|word| {
            word.real
                .iter()
                .map(|p| TimedPhone {
                    phone: p.phone.parse().unwrap(),
                    start: p.start,
                    end: p.end,
                    score: 1.0,
                })
                .collect()
        })
        .collect();
    rhythm(phones.iter().zip(words).map(|(phones, word)| RhythmWord {
        phones,
        low_confidence: word.low_confidence,
    }))
}

fn value(of: impl serde::Serialize) -> Value {
    serde_json::to_value(of).unwrap()
}

/// How many values a document holds.
fn size(document: &Value) -> usize {
    match document {
        Value::Array(items) => items.iter().map(size).sum(),
        Value::Object(fields) => fields.values().map(size).sum(),
        _ => 1,
    }
}

#[derive(Default)]
struct Tally {
    values: usize,
    found: Vec<String>,
}

impl Tally {
    fn check(&mut self, ours: &Value, theirs: &Value, at: &str) {
        self.values += size(theirs);
        differences(ours, theirs, at, &mut self.found);
    }

    fn finish(&self, what: &str) {
        eprintln!(
            "{what}: {} values, {} differ",
            self.values,
            self.found.len()
        );
        for difference in &self.found {
            eprintln!("  {difference}");
        }
        assert!(self.found.is_empty(), "{what} differ");
    }
}

#[test]
fn prosody_matches() {
    let Some(folder) = common::local("parity-dsp") else {
        return;
    };
    let recordings: Vec<Recording> = common::read(&folder.join("prosody.json"));
    let mut tally = Tally::default();
    let (mut worst_hz, mut worst_slope) = (0.0_f64, 0.0_f64);
    for recording in &recordings {
        let audio = audio(&folder, &recording.audio);
        let turns: Vec<TimeSpan> = recording
            .turns
            .iter()
            .map(|t| TimeSpan::new(t.0, t.1))
            .collect();
        let prosody = Prosody::analyze(&Sound::from(&audio), &turns).unwrap();
        let at = &recording.audio;
        let ranges: Vec<_> = prosody
            .ranges()
            .iter()
            .map(|r| {
                json!([
                    r.turn.start,
                    r.turn.end,
                    r.range.floor_hz,
                    r.range.ceiling_hz
                ])
            })
            .collect();
        tally.check(
            &Value::from(ranges),
            &recording.ranges,
            &format!("{at} ranges"),
        );

        assert_eq!(prosody.pitch().len(), recording.f0.len());
        for (frame, theirs) in prosody.pitch().iter().zip(&recording.f0) {
            assert_eq!(frame.f0.is_some(), theirs.is_some(), "{at} {frame:?}");
            if let Some((ours, theirs)) = frame.f0.zip(*theirs) {
                worst_hz = worst_hz.max((ours - theirs).abs());
            }
        }

        let mut rhythms = Vec::new();
        for (i, segment) in recording.segments.iter().enumerate() {
            let at = format!("{at} {i}");
            let span = TimeSpan::new(segment.start, segment.end);
            let words: Vec<SpokenWord<'_>> = segment.words.iter().map(spoken).collect();
            let slope = prosody.final_slope(span);
            assert_eq!(slope.is_some(), segment.final_slope.is_some(), "{at}");
            if let Some((ours, theirs)) = slope.zip(segment.final_slope) {
                worst_slope = worst_slope.max((ours - theirs).abs());
            }
            let prominence = prosody.prominence(&words);
            let rhythm = rhythm_of(&segment.words);
            for (ours, theirs, what) in [
                (value(prosody.stats(span)), &segment.f0_stats, "f0_stats"),
                (value(prosody.f0_track(span)), &segment.f0_track, "f0_track"),
                (
                    value(prosody.intonation_units(&words, Some(segment.end))),
                    &segment.units,
                    "units",
                ),
                (
                    value(prosody.intonation_units(&words, None)),
                    &segment.units_open,
                    "units_open",
                ),
                (value(&prominence), &segment.prominence, "prominence"),
                (
                    value(most_prominent(&prominence)),
                    &segment.emphasis,
                    "emphasis",
                ),
                (value(&rhythm), &segment.rhythm, "rhythm"),
            ] {
                tally.check(&ours, theirs, &format!("{at} {what}"));
            }
            rhythms.push(rhythm);
        }
        let summary = value(rhythm_summary(rhythms.iter().flatten()));
        tally.check(
            &summary,
            &recording.rhythm_summary,
            &format!("{at} summary"),
        );
    }
    eprintln!("worst F0 {worst_hz:.2e} Hz, worst final slope {worst_slope:.2e} st/s");
    tally.finish("prosody");
}

/// Whole runs of the previous application on recorded speech, with their real words and phones.
#[test]
fn pipeline_runs_match() {
    let Some(folder) = common::local("parity/pipeline") else {
        return;
    };
    let mut tally = Tally::default();
    let runs = std::fs::read_dir(&folder)
        .unwrap()
        .map(|entry| entry.unwrap().path().join("sep-off"))
        .filter(|run| run.join("prosody").join("prosody.json").is_file());
    let mut count = 0;
    for run in runs {
        count += 1;
        let analysis: Value = common::read(&run.join("app").join("analysis.json"));
        let transcript: Value = common::read(&run.join("app").join("transcript.json"));
        let audio = common::wav(&run.join("app").join("audio.wav"));
        let seconds = |value: &Value| value.as_f64().unwrap();
        let turns: Vec<TimeSpan> = transcript["segments"]
            .as_array()
            .unwrap()
            .iter()
            .map(|s| TimeSpan::new(seconds(&s["start"]), seconds(&s["end"])))
            .collect();
        let prosody = Prosody::analyze(&Sound::from(&audio), &turns).unwrap();
        let mut rhythms = Vec::new();
        for (i, (turn, expected)) in turns
            .iter()
            .zip(analysis["segments"].as_array().unwrap())
            .enumerate()
        {
            let stages = run
                .join("segments")
                .join(format!("{i:03}"))
                .join("stages.json");
            let stages: Value = common::read(&stages);
            let words: Vec<Word> = serde_json::from_value(stages["detect_output"].clone()).unwrap();
            let spoken: Vec<SpokenWord<'_>> = words.iter().map(spoken).collect();
            let prominence = prosody.prominence(&spoken);
            let rhythm = rhythm_of(&words);
            for (ours, field) in [
                (value(prosody.stats(*turn)), "f0_stats"),
                (value(prosody.f0_track(*turn)), "f0_track"),
                (value(most_prominent(&prominence)), "emphasis_word_idx"),
                (value(&prominence), "prominence"),
                (
                    value(prosody.intonation_units(&spoken, Some(turn.end))),
                    "intonation_units",
                ),
                (value(&rhythm), "rhythm"),
            ] {
                let at = format!("{} {i} {field}", run.display());
                tally.check(&ours, &expected[field], &at);
            }
            rhythms.push(rhythm);
        }
        let summary = value(rhythm_summary(rhythms.iter().flatten()));
        let at = format!("{} summary", run.display());
        tally.check(&summary, &analysis["summary"]["metrics"]["rhythm"], &at);
    }
    eprintln!("{count} runs");
    tally.finish("pipeline runs");
}

#[test]
fn pure_functions_match() {
    let Some(folder) = common::local("parity-dsp") else {
        return;
    };
    let cases: Functions = common::read(&folder.join("functions.json"));
    for fold in &cases.folds {
        let frames: Vec<PitchFrame> = fold
            .times
            .iter()
            .zip(&fold.f0)
            .map(|(time, f0)| PitchFrame {
                time: *time,
                f0: *f0,
            })
            .collect();
        let folded: Vec<Option<f64>> = fold_octave_errors(&frames).iter().map(|f| f.f0).collect();
        assert_eq!(folded, fold.result);
    }
    let mut tally = Tally::default();
    let mut rhythms = Vec::new();
    for (i, case) in cases.rhythms.iter().enumerate() {
        let rhythm = rhythm_of(&case.words);
        tally.check(&value(&rhythm), &case.result, &format!("rhythm {i}"));
        rhythms.push(rhythm);
    }
    let summary = value(rhythm_summary(rhythms.iter().flatten()));
    tally.check(&summary, &cases.rhythm_summary, "summary");
    for case in &cases.units {
        let tokens: Vec<&str> = case.tokens.iter().map(String::as_str).collect();
        let at = tokens.join(" ");
        tally.check(
            &value(split_units(tokens.iter().copied())),
            &case.split,
            &at,
        );
        tally.check(&value(unit_type(&tokens)), &case.kind, &at);
    }
    tally.finish("functions");
}

#[test]
fn takes_and_comparisons_match() {
    let Some(folder) = common::local("parity-dsp") else {
        return;
    };
    let cases: Learner = common::read(&folder.join("learner.json"));
    let mut contours = Tally::default();
    for case in &cases.takes {
        let refused = case.result["voiced_s"].as_f64().unwrap() < 0.1;
        match measure_take(&audio(&folder, &case.audio)) {
            Ok(take) => {
                contours.check(&value(&take), &case.result, &format!("{} take", case.audio))
            }
            Err(error) => assert!(refused, "{}: {error}", case.audio),
        }
    }
    for case in &cases.natives {
        let span = TimeSpan::new(case.start, case.end);
        let turn = case.turn.map(|t| TimeSpan::new(t.0, t.1));
        let ours = match measure_clip(&audio(&folder, &case.audio), span, turn) {
            Ok(contour) => value(&contour),
            Err(error) => json!({"error": error.code()}),
        };
        let at = format!("{} {}-{}", case.audio, case.start, case.end);
        contours.check(&ours, &case.result, &at);
    }
    // From the contours of the previous application, so that only the comparison is compared.
    let mut comparisons = Tally::default();
    for case in &cases.comparisons {
        let (native, take) = (&cases.contours[case.native], &cases.contours[case.take]);
        let at = format!("{} against {}", case.take, case.native);
        comparisons.check(&value(compare(native, take)), &case.result, &at);
    }
    comparisons.finish("comparisons");
    contours.finish("contours");
}
