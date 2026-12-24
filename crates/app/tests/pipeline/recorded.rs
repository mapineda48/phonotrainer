//! Seventeen clips, two of them also with their dialogue separated: the transcript, the emissions
//! and the dialogue of the previous application are replayed, so all that is compared is what this
//! crate does between the engines.
//!
//! The data lives in `/.local/parity`, outside git. Without it this test passes and says that it
//! was skipped.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use pt_app::{pipeline::AnalysisMonitor, store::AnalysisFolder};
use pt_domain::{
    Audio,
    job::{AnalysisOptions, Progress, Stage},
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::{
    document::{comparable, differences},
    fakes::{Fake, Given, Matrix},
};

/// Something in `.local`, looked up from this crate outwards: a git worktree shares the folder of
/// the checkout it lives in.
fn local(name: &str) -> Option<PathBuf> {
    let found = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|dir| dir.join(".local").join(name))
        .find(|path| path.exists());
    if found.is_none() {
        println!("skipped: there is no .local/{name}");
    }
    found
}

fn read<T: DeserializeOwned>(path: &Path) -> T {
    serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap()
}

fn subfolders(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).unwrap();
    let mut found: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
    found.retain(|path| path.is_dir());
    found.sort();
    found
}

/// A `.npy` file of `<f4`, of one or two dimensions.
fn npy(path: &Path) -> Matrix {
    let bytes = fs::read(path).unwrap();
    assert_eq!(&bytes[..8], b"\x93NUMPY\x01\x00", "{path:?}");
    let data = 10 + usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    let header = std::str::from_utf8(&bytes[10..data]).unwrap();
    assert!(header.contains("'<f4'"), "{path:?}: {header}");
    let shape = header.split(['(', ')']).nth(1).unwrap();
    let last_axis = shape.split(',').rfind(|axis| !axis.trim().is_empty());
    let (values, _) = bytes[data..].as_chunks::<4>();
    Matrix {
        values: values.iter().map(|v| f32::from_le_bytes(*v)).collect(),
        columns: last_axis.unwrap().trim().parse().unwrap(),
    }
}

fn wav(path: &Path) -> Audio {
    let mut reader = hound::WavReader::open(path).unwrap();
    let samples = reader.samples::<i16>();
    Audio {
        samples: samples.map(|v| f32::from(v.unwrap()) / 32_768.0).collect(),
        sample_rate: reader.spec().sample_rate,
    }
}

/// A run of the previous application: a folder of `pipeline/`.
struct Run {
    name: String,
    /// The media it analyzed.
    source: PathBuf,
    folder: PathBuf,
}

impl Run {
    fn all(parity: &Path) -> Vec<Self> {
        let clips = parity.with_file_name("clips");
        let run = |folder: PathBuf| {
            let mut names = folder.iter().rev().map(|name| name.to_str().unwrap());
            let (mode, clip) = (names.next().unwrap(), names.next().unwrap());
            Self {
                name: format!("{clip}/{mode}"),
                source: clips.join(format!("{clip}.wav")),
                folder: folder.clone(),
            }
        };
        let clips = subfolders(&parity.join("pipeline"));
        let folders = clips.iter().flat_map(|clip| subfolders(clip));
        folders.map(run).collect()
    }

    fn written(&self, file: &str) -> PathBuf {
        self.folder.join("app").join(file)
    }

    fn phrases(&self, file: &str) -> Vec<Matrix> {
        let phrases = subfolders(&self.folder.join("segments"));
        phrases
            .iter()
            .map(|phrase| npy(&phrase.join(file)))
            .collect()
    }

    /// Runs the analysis on what was recorded and lists how the documents differ.
    fn repeat(&self, labels: &[String], clock: &Clock) -> Vec<String> {
        let separated = self.folder.ends_with("sep-on");
        let mix = wav(&self.written("audio.wav"));
        // What the separator gives, and what is left of it in the file that is analyzed.
        let dialogue = separated.then(|| Audio {
            samples: npy(&self.folder.join("separation/speech_16k.npy")).values,
            sample_rate: mix.sample_rate,
        });
        let heard = if separated {
            wav(&self.written("audio_dialogue.wav"))
        } else {
            mix.clone()
        };
        let fake = Fake::new(Given {
            mix,
            dialogue,
            transcript: read(&self.written("transcript.json")),
            labels: labels.to_vec(),
            emissions: self.phrases("log_probs.npy"),
            fault: None,
        });
        let options = AnalysisOptions {
            separate_dialogue: separated,
            ..AnalysisOptions::default()
        };
        let folder = tempfile::tempdir().unwrap();
        let folder = AnalysisFolder::new(folder.path());
        let mut analyzer = fake.analyzer();
        let analysis = analyzer
            .analyze(&self.source, &options, &folder, clock)
            .unwrap();
        clock.stop();

        let asked = fake.asked();
        assert!(
            asked.transcribed == Some(heard),
            "{}: other audio",
            self.name
        );
        let excerpts = self.phrases("audio.npy").into_iter().map(|m| m.values);
        assert!(asked.excerpts.into_iter().eq(excerpts), "{}", self.name);
        assert_eq!(folder.read().unwrap(), analysis, "{}", self.name);

        let recorded = fs::read_to_string(self.written("analysis.json")).unwrap();
        let theirs: Value = serde_json::from_str(&recorded).unwrap();
        let ours = comparable(read(&folder.document()), &theirs);
        let found = differences(&ours, &theirs);
        if found.is_empty() {
            // Not only the same values: the same text.
            let ours = serde_json::to_string_pretty(&ours).unwrap();
            assert!(ours == recorded.replace("\r\n", "\n"), "{}", self.name);
        }
        found
    }
}

/// When each stage started, and the end of the last one.
#[derive(Default)]
struct Clock(Mutex<Vec<(Option<Stage>, Instant)>>);

impl AnalysisMonitor for Clock {
    fn progress(&self, progress: Progress) {
        if progress.fraction.is_none() {
            let now = Instant::now();
            self.0.lock().unwrap().push((Some(progress.stage), now));
        }
    }

    fn is_cancelled(&self) -> bool {
        false
    }
}

impl Clock {
    fn stop(&self) {
        self.0.lock().unwrap().push((None, Instant::now()));
    }

    fn times(&self) -> Vec<(Stage, Duration)> {
        let marks = self.0.lock().unwrap();
        let spans = marks.windows(2);
        spans
            .filter_map(|pair| Some((pair[0].0?, pair[1].1 - pair[0].1)))
            .collect()
    }
}

#[test]
fn documents_are_those_of_the_previous_application() {
    let Some(parity) = local("parity") else {
        return;
    };
    let vocabulary: Value = read(&parity.join("pipeline/vocabulary.json"));
    let mut labels: Vec<String> = serde_json::from_value(vocabulary["labels"].clone()).unwrap();
    // The model has two more columns than its vocabulary file.
    labels.extend(["<s>", "</s>"].map(String::from));

    let runs = Run::all(&parity);
    assert_eq!(runs.len(), 19);
    let mut different = Vec::new();
    for run in &runs {
        let clock = Clock::default();
        let found = run.repeat(&labels, &clock);
        println!("{}: {} differences", run.name, found.len());
        println!("  {:.1?}", clock.times());
        different.extend(found.iter().map(|d| format!("{}{d}", run.name)));
    }
    assert!(different.is_empty(), "{}", different.join("\n"));
}
