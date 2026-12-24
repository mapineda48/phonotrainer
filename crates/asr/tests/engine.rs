//! The engine as the application uses it. The tests that need a model skip without
//! `.local/models/whisper` (see the README of this crate).
#![allow(clippy::unwrap_used, clippy::print_stderr)]

use std::{
    path::PathBuf,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

use pt_asr::{Compute, VAD_MODEL_FILE, WhisperCpp, model_file};
use pt_domain::{
    Audio, Transcript,
    audio::ANALYSIS_RATE,
    job::WhisperModel,
    ports::{Monitor, PortError, SpeechToText, Unmonitored},
};

const MODEL: WhisperModel = WhisperModel::Tiny;

fn local() -> PathBuf {
    std::env::var_os("PHONOTRAINER_LOCAL").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../.local"),
        PathBuf::from,
    )
}

/// An engine with the models of this machine, or `None` with a message.
fn engine() -> Option<WhisperCpp> {
    let models = local().join("models/whisper");
    for file in [model_file(MODEL), VAD_MODEL_FILE] {
        if !models.join(file).is_file() {
            eprintln!("skipped: {} is not in {}", file, models.display());
            return None;
        }
    }
    Some(WhisperCpp::new(models, Compute::Cpu))
}

fn clip(name: &str) -> Option<Audio> {
    let path = local().join("clips").join(name);
    let Ok(mut reader) = hound::WavReader::open(&path) else {
        eprintln!("skipped: there is no {}", path.display());
        return None;
    };
    assert_eq!(reader.spec().channels, 1);
    Some(Audio {
        sample_rate: reader.spec().sample_rate,
        samples: reader
            .samples::<i16>()
            .map(|sample| f32::from(sample.unwrap()) / 32_768.0)
            .collect(),
    })
}

fn silence(seconds: usize) -> Audio {
    Audio {
        samples: vec![0.0; seconds * ANALYSIS_RATE as usize],
        sample_rate: ANALYSIS_RATE,
    }
}

fn text(transcript: &Transcript) -> String {
    let texts: Vec<&str> = transcript
        .segments
        .iter()
        .map(|s| s.text.as_str())
        .collect();
    texts.join(" ")
}

#[test]
fn a_missing_model_is_unavailable() {
    let mut engine = WhisperCpp::new("no/such/directory", Compute::Cpu);
    let error = engine.transcribe(&silence(1), MODEL, "en", &Unmonitored);
    assert!(
        matches!(error, Err(PortError::Unavailable { .. })),
        "{error:?}"
    );
}

#[test]
fn what_whisper_cannot_read_is_bad_input() {
    let mut engine = WhisperCpp::new("no/such/directory", Compute::Cpu);
    let wrong_rate = Audio {
        samples: vec![0.0; 44_100],
        sample_rate: 44_100,
    };
    let error = engine.transcribe(&wrong_rate, MODEL, "en", &Unmonitored);
    assert!(matches!(error, Err(PortError::BadInput(_))), "{error:?}");
    for language in ["klingon", "", "auto", "e\0n"] {
        let error = engine.transcribe(&silence(1), MODEL, language, &Unmonitored);
        assert!(
            matches!(error, Err(PortError::BadInput(_))),
            "{language:?}: {error:?}"
        );
    }
}

#[test]
fn silence_has_no_text() {
    let Some(mut engine) = engine() else { return };
    for seconds in [0, 1, 40] {
        let transcript = engine
            .transcribe(&silence(seconds), MODEL, "en", &Unmonitored)
            .unwrap();
        assert_eq!(transcript.segments, []);
        assert_eq!(transcript.duration, seconds as f64);
    }
}

#[test]
fn speech_after_a_long_silence_keeps_its_time() {
    let (Some(mut engine), Some(clip)) = (engine(), clip("ls_1272-135031-0018.wav")) else {
        return;
    };
    let alone = engine.transcribe(&clip, MODEL, "en", &Unmonitored).unwrap();
    assert!(
        text(&alone).to_lowercase().contains("quite sure he didn't"),
        "{alone:?}"
    );

    let mut late = silence(20);
    late.samples.extend(&clip.samples);
    late.samples.extend(silence(10).samples);
    let late = engine.transcribe(&late, MODEL, "en", &Unmonitored).unwrap();
    assert_eq!(text(&late), text(&alone));
    let words = |transcript: &Transcript| {
        let words = transcript.segments.iter().flat_map(|s| s.words.clone());
        words.collect::<Vec<_>>()
    };
    for (late, alone) in words(&late).iter().zip(words(&alone)) {
        assert!(
            (late.start - 20.0 - alone.start).abs() < 0.15,
            "{late:?} {alone:?}"
        );
        assert!(
            (late.end - 20.0 - alone.end).abs() < 0.15,
            "{late:?} {alone:?}"
        );
    }
}

#[test]
fn a_call_does_not_depend_on_the_ones_before_it() {
    let (Some(mut engine), Some(clip)) = (engine(), clip("ls_7976-110523-0002.wav")) else {
        return;
    };
    let first = engine.transcribe(&clip, MODEL, "en", &Unmonitored).unwrap();
    let second = engine.transcribe(&clip, MODEL, "en", &Unmonitored).unwrap();
    assert!(!first.segments.is_empty());
    assert_eq!(first, second);
}

/// Cancels when it is told how far the call got, or after a while.
struct Impatient {
    since: Instant,
    patience: Duration,
    seen: AtomicBool,
    reported: Mutex<Vec<f32>>,
}

impl Monitor for Impatient {
    fn progress(&self, fraction: f32) {
        self.reported.lock().unwrap().push(fraction);
    }

    fn is_cancelled(&self) -> bool {
        let cancelled = self.since.elapsed() >= self.patience;
        self.seen.fetch_or(cancelled, Ordering::Relaxed);
        cancelled
    }
}

#[test]
fn a_cancelled_call_returns_at_once_and_the_engine_goes_on() {
    let (Some(mut engine), Some(clip)) = (engine(), clip("joined_speakers.wav")) else {
        return;
    };
    // The model is loaded, so that only the transcription is timed.
    engine
        .transcribe(&silence(1), MODEL, "en", &Unmonitored)
        .unwrap();
    let patience = Duration::from_millis(700);
    let monitor = Impatient {
        since: Instant::now(),
        patience,
        seen: AtomicBool::new(false),
        reported: Mutex::default(),
    };
    let result = engine.transcribe(&clip, MODEL, "en", &monitor);
    let late = monitor.since.elapsed().saturating_sub(patience);
    if monitor.seen.load(Ordering::Relaxed) {
        assert!(matches!(result, Err(PortError::Cancelled)), "{result:?}");
        assert!(late < Duration::from_secs(1), "{late:?}");
    }

    let transcript = engine.transcribe(&clip, MODEL, "en", &Unmonitored).unwrap();
    assert!(transcript.segments.len() > 5);
}
