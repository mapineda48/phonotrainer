//! The same networks on a GPU, against the recordings of the previous application. The library of
//! the provider is looked up in `.local/webgpu`. They have a process of their own: once loaded, the
//! provider serves whoever asks for a GPU.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stderr)]

mod common;

use std::{
    path::{Path, PathBuf},
    time::Instant,
};

use common::Decoded;
use pt_domain::ports::{DialogueSeparator, PhoneRecognizer, Unmonitored};
use pt_dsp::resample::resample;
use pt_onnx::{GPU_PROVIDER_FILE, HtDemucs, Wav2Vec2};

fn provider() -> Option<PathBuf> {
    Some(common::local("webgpu")?.join(GPU_PROVIDER_FILE))
}

/// Separates a recorded clip and returns the decibels over what differs.
fn separate(clip: &str, provider: &Path) -> Option<f64> {
    let weights = common::local("models/955717e8.safetensors")?;
    let folder = common::local(&format!("parity/pipeline/{clip}/sep-on/separation"))?;
    let mix = common::npy(&folder.join("decode_44k.npy"));
    let mut separator = HtDemucs::new(weights, Box::new(Decoded::new(&mix))).with_gpu(provider);
    let started = Instant::now();
    let dialogue = separator.separate(Path::new(clip), &Unmonitored).unwrap();
    let elapsed = started.elapsed().as_secs_f64();
    let expected = common::npy(&folder.join("speech_44k.npy"));
    let expected = resample(&expected, 44_100, 16_000).unwrap();
    let decibels = common::signal_to_noise(&dialogue.samples, &expected);
    eprintln!(
        "{clip}: {:.1} s of audio in {elapsed:.1} s, {decibels:.1} dB",
        dialogue.duration()
    );
    Some(decibels)
}

#[test]
fn both_networks_give_the_same_on_a_gpu() {
    let Some(provider) = provider() else {
        return;
    };
    // Twice, because each recording opens the device again.
    for clip in ["music_mix", "ls_1462-170142-0008"] {
        let Some(decibels) = separate(clip, &provider) else {
            return;
        };
        assert!(decibels > 70.0, "{clip}: {decibels} dB");
    }

    let (Some(weights), Some(parity)) = (
        common::local("models/model.safetensors"),
        common::local("parity/pipeline"),
    ) else {
        return;
    };
    let mut recognizer = Wav2Vec2::new(weights).with_gpu(provider);
    let (mut frames, mut others, mut worst) = (0, 0, 0.0_f32);
    let mut elapsed = 0.0;
    for clip in common::folders(&parity) {
        for segment in common::folders(&clip.join("sep-off/segments")) {
            let samples = common::npy(&segment.join("audio.npy"));
            let expected = common::npy(&segment.join("log_probs.npy"));
            let started = Instant::now();
            let emissions = recognizer.emissions(&samples).unwrap();
            elapsed += started.elapsed().as_secs_f64();
            for (ours, theirs) in emissions.rows().zip(expected.chunks(emissions.labels())) {
                frames += 1;
                others += usize::from(common::best(ours) != common::best(theirs));
                worst = worst.max(common::worst(ours, theirs));
            }
        }
    }
    eprintln!(
        "{frames} frames in {elapsed:.1} s, loading included: {others} with another label, the \
         worst log-probability off by {worst:.1e}"
    );
    assert!(frames > 0);
    assert_eq!(others, 0);
    assert!(worst < 1e-2, "off by {worst}");
}
