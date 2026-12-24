//! The Praat port against Praat itself (parselmouth), on synthetic signals and real speech.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stderr)]

mod common;

use std::path::Path;

use pt_dsp::{
    Sound,
    praat::{Intensity, Pitch, PitchParams},
};
use serde::Deserialize;

#[derive(Deserialize)]
struct Case {
    audio: String,
    pitch: Vec<PitchCase>,
    part: PartCase,
    intensity: Frames<f64>,
}

#[derive(Deserialize)]
struct Frames<T> {
    times: Vec<f64>,
    values: Vec<T>,
}

#[derive(Deserialize)]
struct PitchCase {
    floor: f64,
    ceiling: f64,
    #[serde(default)]
    error: bool,
    #[serde(default)]
    times: Vec<f64>,
    #[serde(default)]
    values: Vec<Option<f64>>,
}

#[derive(Deserialize)]
struct PartCase {
    from: f64,
    to: f64,
    #[serde(flatten)]
    pitch: PitchCase,
}

#[derive(Default)]
struct Tally {
    sounds: usize,
    frames: usize,
    voicing: usize,
    worst_time: f64,
    worst_hz: f64,
    intensity_frames: usize,
    worst_db: f64,
}

impl Tally {
    fn intensity(&mut self, sound: &Sound<'_>, times: &[f64], values: &[f64]) {
        let intensity = Intensity::analyze(sound, 65.0, 0.01).unwrap();
        assert_eq!(intensity.frames.len(), times.len());
        for ((frame, time), db) in intensity.frames.iter().zip(times).zip(values) {
            self.intensity_frames += 1;
            self.worst_time = self.worst_time.max((frame.time - time).abs());
            self.worst_db = self.worst_db.max((frame.db - db).abs());
        }
    }

    fn finish(&self) {
        eprintln!(
            "{} sounds, {} pitch frames: {} voicing mismatches, worst F0 {:.2e} Hz, worst time \
             {:.1e} s; {} intensity frames: worst {:.2e} dB",
            self.sounds,
            self.frames,
            self.voicing,
            self.worst_hz,
            self.worst_time,
            self.intensity_frames,
            self.worst_db,
        );
        assert_eq!(self.voicing, 0);
        assert!(self.worst_time < 1e-9);
        assert!(self.worst_hz < 3e-4);
        assert!(self.worst_db < 1e-3);
    }
}

fn compare_pitch(sound: &Sound<'_>, case: &PitchCase, label: &str, tally: &mut Tally) {
    let params = PitchParams {
        time_step: 0.01,
        floor_hz: case.floor,
        ceiling_hz: case.ceiling,
    };
    let pitch = Pitch::analyze(sound, &params);
    if case.error {
        assert!(pitch.is_err(), "{label}: Praat refused it");
        return;
    }
    let pitch = pitch.unwrap();
    assert_eq!(pitch.frames.len(), case.times.len(), "{label}: frames");
    for ((frame, time), value) in pitch.frames.iter().zip(&case.times).zip(&case.values) {
        tally.frames += 1;
        tally.worst_time = tally.worst_time.max((frame.time - time).abs());
        match (frame.f0, value) {
            (Some(ours), Some(theirs)) => {
                tally.worst_hz = tally.worst_hz.max((ours - theirs).abs());
            }
            (None, None) => {}
            _ => {
                eprintln!("{label} at {time}: {:?} against {value:?}", frame.f0);
                tally.voicing += 1;
            }
        }
    }
}

#[test]
fn pitch_and_intensity_match_praat() {
    let Some(folder) = common::local("parity-dsp") else {
        return;
    };
    let cases: Vec<Case> = common::read(&folder.join("pitch.json"));
    let mut tally = Tally::default();
    for case in &cases {
        tally.sounds += 1;
        let audio = common::wav(&folder.join("audio").join(format!("{}.wav", case.audio)));
        let sound = Sound::from(&audio);
        for pitch in &case.pitch {
            let label = format!("{} {}-{} Hz", case.audio, pitch.floor, pitch.ceiling);
            compare_pitch(&sound, pitch, &label, &mut tally);
        }
        let part = sound.part(case.part.from, case.part.to).unwrap();
        let label = format!("{} part", case.audio);
        compare_pitch(&part, &case.part.pitch, &label, &mut tally);
        tally.intensity(&sound, &case.intensity.times, &case.intensity.values);
    }
    tally.finish();
}

/// A sound of the shared parity data, whose arrays are files of their own.
#[derive(Deserialize)]
struct SharedCase {
    /// Synthetic signals have a name, recordings a clip.
    name: Option<String>,
    clip: Option<String>,
    #[serde(default = "mono")]
    channels: u32,
    sample_rate: f64,
    xmin: f64,
    from_time: Option<f64>,
    to_time: Option<f64>,
    pitch: Vec<SharedAnalysis>,
    intensity: Option<SharedAnalysis>,
}

fn mono() -> u32 {
    1
}

#[derive(Deserialize)]
struct SharedAnalysis {
    #[serde(default)]
    floor: f64,
    #[serde(default)]
    ceiling: f64,
    /// Start of the file names; absent when Praat refused the sound.
    files: Option<String>,
}

fn compare_shared(sound: &Sound<'_>, case: &SharedCase, folder: &Path, tally: &mut Tally) {
    tally.sounds += 1;
    let array = |files: &str, what: &str| common::npy(&folder.join(format!("{files}_{what}.npy")));
    for analysis in &case.pitch {
        let label = format!("{:?} {:?}", case.name, analysis.files);
        let expected = PitchCase {
            floor: analysis.floor,
            ceiling: analysis.ceiling,
            error: analysis.files.is_none(),
            times: analysis
                .files
                .iter()
                .flat_map(|f| array(f, "times"))
                .collect(),
            values: analysis
                .files
                .iter()
                .flat_map(|f| array(f, "frequency"))
                .map(|hz| (hz != 0.0).then_some(hz))
                .collect(),
        };
        compare_pitch(sound, &expected, &label, tally);
    }
    match case.intensity.as_ref().map(|i| i.files.as_deref()) {
        Some(Some(files)) => tally.intensity(
            sound,
            &array(files, "intensity_times"),
            &array(files, "intensity_db"),
        ),
        Some(None) => assert!(Intensity::analyze(sound, 65.0, 0.01).is_err()),
        None => {}
    }
}

#[test]
fn shared_synthetic_signals_match_praat() {
    let Some(folder) = common::local("parity/praat/synthetic") else {
        return;
    };
    let cases: Vec<SharedCase> = common::read(&folder.with_extension("json"));
    let mut tally = Tally::default();
    for case in &cases {
        let name = case.name.as_deref().unwrap();
        // These are doubles, and audio is held in single precision: the inputs differ by up to
        // 6e-8 of their value.
        let samples: Vec<f32> = common::npy(&folder.join(format!("{name}_samples.npy")))
            .into_iter()
            .map(|v| v as f32)
            .collect();
        let sound = Sound::starting_at(&samples, case.sample_rate as u32, case.xmin);
        compare_shared(&sound, case, &folder, &mut tally);
    }
    tally.finish();
}

#[test]
fn shared_recordings_match_praat() {
    let (Some(praat), Some(clips)) = (common::local("parity/praat"), common::local("clips")) else {
        return;
    };
    let mut tally = Tally::default();
    for kind in ["clips", "parts"] {
        let cases: Vec<SharedCase> = common::read(&praat.join(format!("{kind}.json")));
        // Praat analyzes both channels of a stereo sound; the application only sees mono audio.
        for case in cases.iter().filter(|case| case.channels == 1) {
            let audio = common::wav(&clips.join(case.clip.as_deref().unwrap()));
            let mut sound = Sound::from(&audio);
            if let (Some(from), Some(to)) = (case.from_time, case.to_time) {
                sound = sound.part(from, to).unwrap();
            }
            compare_shared(&sound, case, &praat.join(kind), &mut tally);
        }
    }
    tally.finish();
}
