//! The phone recognizer against the emissions that the previous application recorded.
#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stderr)]

mod common;

use std::sync::{LazyLock, Mutex, MutexGuard, PoisonError};

use pt_domain::ports::{PhoneRecognizer, PortError};
use pt_onnx::Wav2Vec2;
use pt_phonetics::timit::Vocabulary;

/// One for all the tests, which would otherwise load several at once.
fn recognizer() -> Option<MutexGuard<'static, Wav2Vec2>> {
    static RECOGNIZER: LazyLock<Option<Mutex<Wav2Vec2>>> = LazyLock::new(|| {
        common::local("models/model.safetensors").map(|path| Mutex::new(Wav2Vec2::new(path)))
    });
    let recognizer = RECOGNIZER.as_ref()?;
    Some(recognizer.lock().unwrap_or_else(PoisonError::into_inner))
}

fn best(row: &[f32]) -> usize {
    (0..row.len())
        .max_by(|&a, &b| row[a].total_cmp(&row[b]))
        .unwrap()
}

#[test]
fn recorded_phrases_sound_the_same() {
    let (Some(mut recognizer), Some(parity)) = (recognizer(), common::local("parity")) else {
        return;
    };
    let (mut phrases, mut frames, mut overall) = (0, 0, 0.0_f32);
    for clip in common::folders(&parity.join("pipeline")) {
        for segment in common::folders(&clip.join("sep-off/segments")) {
            let samples = common::npy(&segment.join("audio.npy"));
            let expected = common::npy(&segment.join("log_probs.npy"));
            let emissions = recognizer.emissions(&samples).unwrap();
            let labels = emissions.labels();
            assert_eq!(emissions.frames() * labels, expected.len(), "{segment:?}");

            let ours: Vec<f32> = emissions.rows().flatten().copied().collect();
            let worst = common::worst(&ours, &expected);
            for (frame, theirs) in expected.chunks(labels).enumerate() {
                let same = best(emissions.row(frame)) == best(theirs);
                assert!(same, "{segment:?}: another label at frame {frame}");
            }
            phrases += 1;
            frames += emissions.frames();
            overall = overall.max(worst);
        }
    }
    assert!(phrases > 0, "no phrase in {parity:?}");
    eprintln!("{phrases} phrases, {frames} frames, the worst log-probability off by {overall:.1e}");
    assert!(overall < 1e-2, "off by {overall}");
}

#[test]
fn what_is_too_short_to_hear_has_no_frames() {
    let Some(mut recognizer) = recognizer() else {
        return;
    };
    let vocabulary = Vocabulary::new(recognizer.labels()).unwrap();
    for (samples, frames) in [(0, 0), (399, 0), (400, 1), (719, 1), (720, 2)] {
        let emissions = recognizer.emissions(&vec![0.01; samples]).unwrap();
        assert_eq!(emissions.frames(), frames, "{samples} samples");
        assert!(vocabulary.decode(&emissions, 0.0).unwrap().len() <= frames);
    }
}

#[test]
fn silence_has_no_phones() {
    let Some(mut recognizer) = recognizer() else {
        return;
    };
    let vocabulary = Vocabulary::new(recognizer.labels()).unwrap();
    let emissions = recognizer.emissions(&[0.0; 32_000]).unwrap();
    assert!(emissions.rows().flatten().all(|p| p.is_finite()));
    assert_eq!(vocabulary.decode(&emissions, 0.0).unwrap(), []);
}

#[test]
fn a_missing_model_is_unavailable() {
    let folder = tempfile::tempdir().unwrap();
    let mut recognizer = Wav2Vec2::new(folder.path().join("model.safetensors"));
    match recognizer.emissions(&[0.01; 400]) {
        Err(PortError::Unavailable { what, .. }) => assert_eq!(what, "the phone recognizer"),
        other => panic!("{other:?}"),
    }
}
