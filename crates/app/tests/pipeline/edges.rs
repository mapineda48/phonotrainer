//! What the clips do not hold: words with no citation form, phrases that do not align, silence,
//! recordings with nobody speaking. `tools/parity/edges.py` made them up and ran the previous
//! application over them.

use pt_app::{
    pipeline::{AnalyzeError, Failure},
    store::{AnalysisFolder, Track},
};
use pt_domain::{
    Audio, Transcript,
    audio::ANALYSIS_RATE,
    job::{AnalysisOptions, Stage},
    ports::Unmonitored,
    transcript::TranscriptSegment,
};
use serde::Deserialize;
use serde_json::Value;

use crate::{
    document::{comparable, differences},
    fakes::{Fake, Fault, Given, Matrix},
};

#[derive(Deserialize)]
struct Fixture {
    labels: Vec<String>,
    best: f32,
    rest: f32,
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    name: String,
    audio: Vec<Wave>,
    dialogue: Option<Separated>,
    segments: Vec<TranscriptSegment>,
    /// The label that each frame spells, per phrase.
    emissions: Vec<String>,
    /// `None` when the previous application refused the recording.
    document: Option<Value>,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Separated {
    Failed(String),
    Audio(Vec<Wave>),
}

/// Samples, first and last frequency in hertz, and amplitude of a sawtooth that glides.
#[derive(Clone, Copy, Deserialize)]
struct Wave(i64, i64, i64, i64);

/// In integers, like the script, so that both make the same samples.
fn audio(waves: &[Wave]) -> Audio {
    const TURN: i64 = 65_536;
    let mut samples = Vec::new();
    for &Wave(count, first, last, amplitude) in waves {
        let mut phase = 0;
        for i in 0..count {
            let sample = 2 * amplitude * phase / TURN - amplitude;
            samples.push(sample as f32 / 32_768.0);
            let hertz_by_count = first * count + (last - first) * i;
            let step = hertz_by_count * TURN / (count * i64::from(ANALYSIS_RATE));
            phase = (phase + step) % TURN;
        }
    }
    Audio {
        samples,
        sample_rate: ANALYSIS_RATE,
    }
}

impl Fixture {
    fn read() -> Self {
        serde_json::from_str(include_str!("fixtures/edges.json")).unwrap()
    }

    fn matrix(&self, frames: &str) -> Matrix {
        let values = frames.split(' ').flat_map(|spelled| {
            let spelled = if spelled == "-" { "[PAD]" } else { spelled };
            assert!(self.labels.iter().any(|label| label == spelled));
            let value = move |label| {
                if label == spelled {
                    self.best
                } else {
                    self.rest
                }
            };
            self.labels.iter().map(value)
        });
        Matrix {
            values: values.collect(),
            columns: self.labels.len(),
        }
    }

    fn given(&self, case: &Case) -> Given {
        let mix = audio(&case.audio);
        let (dialogue, fault) = match &case.dialogue {
            None => (None, None),
            Some(Separated::Audio(waves)) => (Some(audio(waves)), None),
            Some(Separated::Failed(why)) => {
                let fault = Fault::Broken(why.clone());
                (Some(mix.clone()), Some((Stage::SeparateDialogue, fault)))
            }
        };
        Given {
            transcript: Transcript {
                language: "en".into(),
                language_probability: 1.0,
                duration: pt_domain::num::round_ms(mix.duration()),
                segments: case.segments.clone(),
            },
            mix,
            dialogue,
            labels: self.labels.clone(),
            emissions: case.emissions.iter().map(|f| self.matrix(f)).collect(),
            fault,
        }
    }
}

/// What the engines give in one of the cases.
pub(crate) fn given(name: &str) -> Given {
    let fixture = Fixture::read();
    let case = fixture.cases.iter().find(|case| case.name == name);
    fixture.given(case.unwrap())
}

#[test]
fn documents_are_those_of_the_previous_application() {
    let fixture = Fixture::read();
    for case in &fixture.cases {
        let given = fixture.given(case);
        let separated = matches!(case.dialogue, Some(Separated::Audio(_)));
        let heard = match &given.dialogue {
            Some(dialogue) if separated => dialogue.clone(),
            _ => given.mix.clone(),
        };
        let fake = Fake::new(given);
        let options = AnalysisOptions {
            separate_dialogue: case.dialogue.is_some(),
            ..AnalysisOptions::default()
        };
        let folder = tempfile::tempdir().unwrap();
        let folder = AnalysisFolder::new(folder.path());
        let result = fake
            .analyzer()
            .analyze("clip.wav".as_ref(), &options, &folder, &Unmonitored);
        assert_eq!(fake.asked().transcribed, Some(heard), "{}", case.name);

        let Some(theirs) = &case.document else {
            let Err(AnalyzeError::Failed { stage, reason }) = result else {
                panic!("{}: {result:?}", case.name);
            };
            assert_eq!(stage, Stage::MeasureProsody, "{}", case.name);
            assert!(matches!(reason, Failure::Prosody(_)), "{}", case.name);
            assert!(!folder.document().exists());
            continue;
        };
        let ours = comparable(serde_json::to_value(result.unwrap()).unwrap(), theirs);
        assert_eq!(
            differences(&ours, theirs),
            Vec::<String>::new(),
            "{}",
            case.name
        );
        assert_eq!(
            folder.track(Track::Dialogue).exists(),
            separated,
            "{}",
            case.name
        );
    }
}
