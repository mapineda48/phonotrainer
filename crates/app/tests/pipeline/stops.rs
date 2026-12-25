//! Analyses that do not reach the end: cancelled, or with an engine that fails.

use std::{error::Error, fs, path::Path};

use pt_app::{
    pipeline::{AnalyzeError, Engines, Failure, SetupError},
    store::{AnalysisFolder, Track},
};
use pt_domain::{
    Analysis,
    job::{AnalysisOptions, Progress, Stage},
    ports::PortError,
};
use tempfile::TempDir;

use crate::{
    edges::given,
    fakes::{Fake, Fault, Given, Recorder},
};

const STAGES: [Stage; 7] = [
    Stage::ExtractAudio,
    Stage::SeparateDialogue,
    Stage::Transcribe,
    Stage::RecognizePhones,
    Stage::MeasureProsody,
    Stage::LabelPhenomena,
    Stage::Save,
];

/// Two phrases, with a dialogue track.
fn two_phrases() -> Given {
    let mut given = given("phrases at both ends of the recording");
    given.dialogue = Some(given.mix.clone());
    given
}

fn analyze(fake: &Fake, folder: &Path, monitor: &Recorder) -> Result<Analysis, AnalyzeError> {
    fake.analyzer().analyze(
        Path::new("somewhere/private/clip.mp4"),
        &AnalysisOptions::default(),
        &AnalysisFolder::new(folder),
        monitor,
    )
}

fn files(folder: &TempDir) -> Vec<String> {
    let entries = fs::read_dir(folder.path()).unwrap();
    let mut names: Vec<_> = entries
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn an_analysis_reports_its_stages_in_order_and_leaves_its_files() {
    let fake = Fake::new(two_phrases());
    let folder = tempfile::tempdir().unwrap();
    let monitor = Recorder::default();
    let analysis = analyze(&fake, folder.path(), &monitor).unwrap();

    assert_eq!(monitor.stages(), STAGES);
    let reports = monitor.reports.lock().unwrap();
    let fractions = |stage| -> Vec<f32> {
        let of_stage = reports.iter().filter(|report| report.stage == stage);
        of_stage.filter_map(|report| report.fraction).collect()
    };
    // What an engine reports reaches the user, and phones advance phrase by phrase.
    assert_eq!(fractions(Stage::SeparateDialogue), [0.5]);
    assert_eq!(fractions(Stage::Transcribe), [0.5]);
    assert_eq!(fractions(Stage::RecognizePhones), [0.5, 1.0]);

    assert_eq!(
        files(&folder),
        ["analysis.json", "audio.wav", "audio_dialogue.wav"]
    );
    assert_eq!(analysis.meta.source, "clip.mp4");
}

#[test]
fn a_cancelled_analysis_stops_at_any_stage_and_leaves_nothing() {
    for (i, stage) in STAGES.into_iter().enumerate() {
        let fake = Fake::new(two_phrases());
        let folder = tempfile::tempdir().unwrap();
        let monitor = Recorder {
            cancel_at: Some(Progress {
                stage,
                fraction: None,
            }),
            ..Recorder::default()
        };
        let result = analyze(&fake, folder.path(), &monitor);
        assert!(matches!(result, Err(AnalyzeError::Cancelled)), "{stage:?}");
        assert_eq!(monitor.stages(), STAGES[..=i]);
        assert!(fake.asked().stages.iter().all(|asked| *asked < stage));
        assert_eq!(files(&folder), [""; 0], "{stage:?}");
    }
}

#[test]
fn a_cancellation_is_seen_between_phrases() {
    let fake = Fake::new(two_phrases());
    let folder = tempfile::tempdir().unwrap();
    let monitor = Recorder {
        cancel_at: Some(Progress {
            stage: Stage::RecognizePhones,
            fraction: Some(0.5),
        }),
        ..Recorder::default()
    };
    let result = analyze(&fake, folder.path(), &monitor);
    assert!(matches!(result, Err(AnalyzeError::Cancelled)));
    assert_eq!(fake.asked().excerpts.len(), 1);
}

const WITH_ENGINE: [Stage; 4] = [
    Stage::ExtractAudio,
    Stage::SeparateDialogue,
    Stage::Transcribe,
    Stage::RecognizePhones,
];

/// The separator too: its failures are forgiven, an order to stop is not.
#[test]
fn an_engine_that_was_cancelled_cancels_the_analysis() {
    for stage in WITH_ENGINE {
        let mut given = two_phrases();
        given.fault = Some((stage, Fault::Cancelled));
        let folder = tempfile::tempdir().unwrap();
        let result = analyze(&Fake::new(given), folder.path(), &Recorder::default());
        assert!(matches!(result, Err(AnalyzeError::Cancelled)), "{stage:?}");
        assert_eq!(files(&folder), [""; 0]);
    }
}

#[test]
fn a_failure_says_in_which_stage_and_keeps_the_error_of_the_engine() {
    for stage in WITH_ENGINE {
        let mut given = two_phrases();
        given.fault = Some((stage, Fault::Broken("it broke".into())));
        let fake = Fake::new(given);
        let folder = tempfile::tempdir().unwrap();
        let result = analyze(&fake, folder.path(), &Recorder::default());
        if stage == Stage::SeparateDialogue {
            // An analysis of the mix is better than none.
            let separation = result.unwrap().meta.dialogue_separation.unwrap();
            assert!(!separation.applied);
            // The document may go to a phone: what the engine said is only in the log.
            assert_eq!(separation.error.as_deref(), Some("the separator failed"));
            assert_eq!(files(&folder), ["analysis.json", "audio.wav"]);
            continue;
        }
        let error = result.unwrap_err();
        assert_eq!(error.source().unwrap().to_string(), "it broke");
        let AnalyzeError::Failed { stage: at, reason } = error else {
            panic!("{stage:?}: {error:?}");
        };
        assert_eq!(at, stage);
        assert!(matches!(reason, Failure::Engine(PortError::BadInput(_))));
        assert_eq!(files(&folder), [""; 0]);
    }
}

#[test]
fn emissions_of_another_vocabulary_are_refused() {
    let mut given = two_phrases();
    for matrix in &mut given.emissions {
        matrix.values.truncate(20);
        matrix.columns = 10;
    }
    let folder = tempfile::tempdir().unwrap();
    let result = analyze(&Fake::new(given), folder.path(), &Recorder::default());
    assert!(matches!(
        result,
        Err(AnalyzeError::Failed {
            stage: Stage::RecognizePhones,
            reason: Failure::Emissions(_)
        })
    ));
}

#[test]
fn without_a_separator_the_mix_is_analyzed() {
    let mut given = two_phrases();
    given.dialogue = None;
    let fake = Fake::new(given);
    let folder = tempfile::tempdir().unwrap();
    let analysis = analyze(&fake, folder.path(), &Recorder::default()).unwrap();
    let separation = analysis.meta.dialogue_separation.unwrap();
    assert!(!separation.applied && separation.model.is_none());
    assert!(separation.error.unwrap().contains("not installed"));
}

#[test]
fn a_folder_that_cannot_be_written_fails_when_it_is_written() {
    let folder = tempfile::tempdir().unwrap();
    let failed_at = |folder: &Path| {
        let result = analyze(&Fake::new(two_phrases()), folder, &Recorder::default());
        match result.unwrap_err() {
            AnalyzeError::Failed {
                stage,
                reason: Failure::Store(_),
            } => stage,
            error => panic!("{error:?}"),
        }
    };
    let file = folder.path().join("file");
    fs::write(&file, "").unwrap();
    assert_eq!(failed_at(&file), Stage::ExtractAudio);

    fs::create_dir_all(folder.path().join("job/analysis.json/in the way")).unwrap();
    assert_eq!(failed_at(&folder.path().join("job")), Stage::Save);
}

#[test]
fn a_second_analysis_replaces_the_first_or_leaves_it() {
    let folder = tempfile::tempdir().unwrap();
    let store = AnalysisFolder::new(folder.path());
    let first = analyze(
        &Fake::new(two_phrases()),
        folder.path(),
        &Recorder::default(),
    )
    .unwrap();

    let mut broken = two_phrases();
    broken.fault = Some((Stage::RecognizePhones, Fault::Broken("it broke".into())));
    analyze(&Fake::new(broken), folder.path(), &Recorder::default()).unwrap_err();
    assert_eq!(store.read().unwrap(), first);
    assert!(store.track(Track::Dialogue).exists());

    let mut mix_only = given("nobody speaks");
    mix_only.dialogue = None;
    let second = analyze(&Fake::new(mix_only), folder.path(), &Recorder::default()).unwrap();
    assert_eq!(store.read().unwrap(), second);
    // The dialogue of the first one is not the dialogue of this one.
    assert_eq!(files(&folder), ["analysis.json", "audio.wav"]);
}

#[test]
fn a_recognizer_without_a_label_is_refused_before_anything_runs() {
    let mut given = two_phrases();
    given.labels.retain(|label| label != "dx");
    let fake = Fake::new(given);
    let setup = pt_app::pipeline::Analyzer::new(Engines {
        media: Box::new(fake.clone()),
        separator: None,
        speech: Box::new(fake.clone()),
        phones: Box::new(fake),
    });
    assert!(matches!(setup, Err(SetupError::PhoneRecognizer(_))));
}
