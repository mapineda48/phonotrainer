//! whisper.cpp and ONNX Runtime are both C++ linked into the application. This is the test that
//! one executable holds them and that neither disturbs the other.
#![allow(clippy::unwrap_used, clippy::print_stderr)]

mod common;

use std::time::Instant;

use pt_asr::{Compute, WhisperCpp};
use pt_domain::{
    Audio,
    job::WhisperModel,
    ports::{PhoneRecognizer, SpeechToText, Unmonitored},
};
use pt_onnx::Wav2Vec2;

#[test]
fn both_engines_run_in_one_process() {
    let (Some(speech), Some(weights), Some(_)) = (
        common::local("models/whisper/ggml-tiny.bin"),
        common::local("models/model.safetensors"),
        common::local("models/whisper/ggml-silero-v6.2.0.bin"),
    ) else {
        return;
    };
    let Some(clip) =
        common::local("parity/pipeline/ls_2035-147960-0006/sep-off/segments/000/audio.npy")
    else {
        return;
    };
    let audio = Audio {
        samples: common::npy(&clip),
        sample_rate: 16_000,
    };
    let mut whisper = WhisperCpp::new(speech.parent().unwrap(), Compute::Cpu);
    let mut phones = Wav2Vec2::new(weights);
    let mut results = Vec::new();
    for _ in 0..2 {
        let started = Instant::now();
        let transcript = whisper
            .transcribe(&audio, WhisperModel::Tiny, "en", &Unmonitored)
            .unwrap();
        let transcribed = started.elapsed();
        let emissions = phones.emissions(&audio.samples).unwrap();
        let heard = started.elapsed() - transcribed;
        eprintln!("whisper {transcribed:.1?}, phones {heard:.1?}");
        assert!(!transcript.segments.is_empty());
        assert!(emissions.frames() > 0);
        results.push((transcript, emissions));
    }
    // What one engine leaves in the processor (its rounding mode, for one) would show in the other.
    assert_eq!(results[0], results[1]);
}
