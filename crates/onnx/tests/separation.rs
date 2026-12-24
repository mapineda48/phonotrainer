//! The dialogue separator against what the previous application, and the reference script of
//! `tools/model-export`, made of the same recordings.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stderr)]

mod common;

use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

use common::Decoded;
use pt_domain::ports::{DialogueSeparator, Monitor, PortError, Unmonitored};
use pt_dsp::resample::resample;
use pt_onnx::HtDemucs;

fn separator(channels: &[f32]) -> Option<HtDemucs> {
    let weights = common::local("models/955717e8.safetensors")?;
    Some(HtDemucs::new(weights, Box::new(Decoded::new(channels))))
}

/// Compares with `speech_44k.npy`, resampled, what comes out of `decode_44k.npy`.
fn compare(folder: &Path, name: &str) {
    let mix = common::npy(&folder.join("decode_44k.npy"));
    let Some(mut separator) = separator(&mix) else {
        return;
    };
    let started = Instant::now();
    let dialogue = separator.separate(Path::new(name), &Unmonitored).unwrap();
    let elapsed = started.elapsed().as_secs_f64();
    assert_eq!(dialogue.sample_rate, 16_000);

    let expected = common::npy(&folder.join("speech_44k.npy"));
    let expected = resample(&expected, 44_100, 16_000).unwrap();
    let decibels = common::signal_to_noise(&dialogue.samples, &expected);
    let worst = common::worst(&dialogue.samples, &expected);
    eprintln!(
        "{name}: {:.1} s of audio in {elapsed:.1} s, {decibels:.1} dB, the worst sample off by {worst:.1e}",
        dialogue.duration()
    );
    // Below a step of 16-bit audio, or far under the dialogue. Silence has no level to compare.
    assert!(worst < 3e-5 || decibels > 70.0, "{name}");
}

#[test]
fn recorded_dialogue_is_separated_alike() {
    let Some(parity) = common::local("parity") else {
        return;
    };
    let mut compared = 0;
    for clip in common::folders(&parity.join("pipeline")) {
        let folder = clip.join("sep-on/separation");
        if folder.is_dir() {
            compare(&folder, &clip.file_name().unwrap().to_string_lossy());
            compared += 1;
        }
    }
    assert!(compared > 0, "no separated clip in {parity:?}");
}

/// Made by `tools/model-export/separation_cases.py`.
#[test]
fn the_reference_script_agrees() {
    let Some(cases) = common::local("model-export/separation-cases") else {
        return;
    };
    for case in common::folders(&cases) {
        compare(&case, &case.file_name().unwrap().to_string_lossy());
    }
}

/// Cancels once it has been asked a number of times.
struct Impatient {
    questions: AtomicUsize,
    patience: usize,
}

impl Monitor for Impatient {
    fn progress(&self, _: f32) {}

    fn is_cancelled(&self) -> bool {
        self.questions.fetch_add(1, Ordering::Relaxed) >= self.patience
    }
}

#[test]
fn a_cancelled_separation_stops_inside_a_segment() {
    // Ten seconds of noise in stereo: two segments.
    let noise: Vec<f32> = (0..882_000_u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 16) as f32 / 65_536.0 - 0.5)
        .collect();
    let Some(mut separator) = separator(&noise) else {
        return;
    };
    // The decoder asks once per block; then the network is running.
    let blocks = 2 * noise.len().div_ceil(16_384);
    let monitor = Impatient {
        questions: AtomicUsize::new(0),
        patience: blocks + 3,
    };
    let whole = Instant::now();
    separator
        .separate(Path::new("noise"), &Unmonitored)
        .unwrap();
    let whole = whole.elapsed();
    let started = Instant::now();
    let result = separator.separate(Path::new("noise"), &monitor);
    let elapsed = started.elapsed();
    assert!(matches!(result, Err(PortError::Cancelled)), "{result:?}");
    eprintln!("cancelled in {elapsed:.1?}, loading included, of the {whole:.1?} it takes");
    assert!(elapsed < whole / 2 + Duration::from_millis(500));
}

#[test]
fn a_recording_without_audio_is_a_bad_input() {
    let Some(mut separator) = separator(&[]) else {
        return;
    };
    let result = separator.separate(Path::new("empty"), &Unmonitored);
    assert!(matches!(result, Err(PortError::BadInput(_))), "{result:?}");
}

#[test]
fn a_folder_with_an_accent_is_a_folder() {
    let Some(weights) = common::local("models/955717e8.safetensors") else {
        return;
    };
    // Beside the weights, because a hard link cannot leave their disk.
    let folder = tempfile::Builder::new()
        .prefix("señal 音 ")
        .tempdir_in(weights.parent().unwrap())
        .unwrap();
    let link = folder.path().join("955717e8.safetensors");
    fs::hard_link(&weights, &link).unwrap();
    let mut separator = HtDemucs::new(link, Box::new(Decoded::new(&[0.1; 2_000])));
    let dialogue = separator.separate(Path::new("any"), &Unmonitored).unwrap();
    assert_eq!(dialogue.samples.len(), 363);
}

#[test]
fn a_missing_model_is_unavailable() {
    let folder = tempfile::tempdir().unwrap();
    let weights = folder.path().join("955717e8.safetensors");
    let mut separator = HtDemucs::new(weights, Box::new(Decoded::new(&[0.1; 2_000])));
    match separator.separate(Path::new("any"), &Unmonitored) {
        Err(PortError::Unavailable { what, .. }) => assert_eq!(what, "the dialogue separator"),
        other => panic!("{other:?}"),
    }
}
