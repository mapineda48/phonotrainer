//! Engines that give what the previous application recorded of a few clips (`tools/parity`), so
//! that the window can be tried without any model. Everything between them is the real analysis.
//!
//! The clip is known by the name of its file, wherever the file is. One that was not recorded
//! fails as a file without audio. A link gives the clip in its last segment, and one with
//! `blocked` in it fails like a tool the system does not let run.

use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use pt_app::{
    library::{Analyze, Equipment, Needs, NotReady},
    pipeline::{Analyzer, Engines},
};
use pt_domain::{
    Audio, Emissions, Transcript,
    audio::ANALYSIS_RATE,
    job::WhisperModel,
    ports::{
        DialogueSeparator, DownloadError, DownloadRequest, MediaDecoder, MediaDownloader, Monitor,
        PhoneRecognizer, PortError, SpeechToText,
    },
};
use serde::de::DeserializeOwned;

use crate::state::lock;

/// How many times a step says how far it is.
const REPORTS: u32 = 10;

#[derive(Clone, Debug)]
pub(crate) struct Replay {
    parity: PathBuf,
    pace: Duration,
    labels: Vec<String>,
    /// What is being analyzed.
    playing: Arc<Mutex<Playing>>,
}

#[derive(Debug, Default)]
struct Playing {
    /// The folder of the run: a clip, with its dialogue separated or not.
    run: PathBuf,
    phrase: usize,
}

impl Replay {
    pub(crate) fn new(parity: PathBuf, pace_ms: u64) -> Self {
        Self {
            parity,
            pace: Duration::from_millis(pace_ms),
            labels: Vec::new(),
            playing: Arc::default(),
        }
    }

    /// Takes the time of a step, reporting as an engine does.
    fn take_time(&self, monitor: &dyn Monitor) -> Result<(), PortError> {
        for report in 1..=REPORTS {
            monitor.checkpoint()?;
            thread::sleep(self.pace / REPORTS);
            monitor.progress(report as f32 / REPORTS as f32);
        }
        monitor.checkpoint()
    }

    /// Without the dialogue, and with it if it was also recorded.
    fn runs(&self, media: &Path) -> Result<PathBuf, PortError> {
        let clip = media.file_stem().unwrap_or_default();
        let folder = self.parity.join("pipeline").join(clip);
        match folder.is_dir() {
            true => Ok(folder),
            false => Err(PortError::BadInput("this clip was not recorded".to_owned())),
        }
    }

    fn written(&self, file: &str) -> PathBuf {
        lock(&self.playing).run.join("app").join(file)
    }
}

impl Equipment for Replay {
    fn check(&self, _: &Needs<'_>) -> Result<(), NotReady> {
        match self.parity.is_dir() {
            true => Ok(()),
            false => Err(NotReady::NoEngines),
        }
    }

    fn analyzer(&self) -> Result<Box<dyn Analyze>, PortError> {
        #[derive(serde::Deserialize)]
        struct Vocabulary {
            labels: Vec<String>,
        }
        let vocabulary = self.parity.join("pipeline").join("vocabulary.json");
        let Vocabulary { mut labels } = json(&vocabulary)?;
        // The model has two more columns than its vocabulary file.
        labels.extend(["<s>", "</s>"].map(String::from));
        let replay = Self {
            labels,
            ..self.clone()
        };
        let engines = Engines {
            media: Box::new(replay.clone()),
            separator: Some(Box::new(replay.clone())),
            speech: Box::new(replay.clone()),
            phones: Box::new(replay),
        };
        let analyzer = Analyzer::new(engines)
            .map_err(|error| PortError::failed("the vocabulary is not the one", error))?;
        Ok(Box::new(analyzer))
    }

    fn downloader(&self) -> Result<Box<dyn MediaDownloader>, PortError> {
        Ok(Box::new(self.clone()))
    }
}

impl MediaDecoder for Replay {
    fn decode_mono(
        &self,
        media: &Path,
        _sample_rate: u32,
        monitor: &dyn Monitor,
    ) -> Result<Audio, PortError> {
        self.take_time(monitor)?;
        *lock(&self.playing) = Playing {
            run: self.runs(media)?.join("sep-off"),
            phrase: 0,
        };
        wav(&self.written("audio.wav"))
    }

    fn decode_stereo(
        &self,
        _media: &Path,
        _sample_rate: u32,
        _monitor: &dyn Monitor,
        _on_block: &mut dyn FnMut(&[f32]) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        Err(PortError::BadInput("nothing here asks for it".to_owned()))
    }
}

impl DialogueSeparator for Replay {
    fn model_id(&self) -> &str {
        "htdemucs"
    }

    fn separate(&mut self, media: &Path, monitor: &dyn Monitor) -> Result<Audio, PortError> {
        self.take_time(monitor)?;
        let run = self.runs(media)?.join("sep-on");
        if !run.is_dir() {
            return Err(PortError::BadInput(
                "this clip was not recorded with its dialogue apart".to_owned(),
            ));
        }
        let (samples, _) = npy(&run.join("separation").join("speech_16k.npy"))?;
        lock(&self.playing).run = run;
        Ok(Audio {
            samples,
            sample_rate: ANALYSIS_RATE,
        })
    }
}

impl SpeechToText for Replay {
    fn transcribe(
        &mut self,
        _audio: &Audio,
        _model: WhisperModel,
        _language: &str,
        monitor: &dyn Monitor,
    ) -> Result<Transcript, PortError> {
        self.take_time(monitor)?;
        json(&self.written("transcript.json"))
    }
}

impl PhoneRecognizer for Replay {
    fn engine(&self) -> &str {
        "timit61"
    }

    fn model_id(&self) -> &str {
        "excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k"
    }

    fn labels(&self) -> &[String] {
        &self.labels
    }

    fn emissions(&mut self, samples: &[f32]) -> Result<Emissions, PortError> {
        thread::sleep(self.pace / REPORTS);
        let phrase = {
            let mut playing = lock(&self.playing);
            let phrase = format!("{:03}", playing.phrase);
            playing.phrase += 1;
            playing.run.join("segments").join(phrase)
        };
        let (values, columns) = npy(&phrase.join("log_probs.npy"))?;
        Emissions::new(values, columns, samples.len(), ANALYSIS_RATE)
            .map_err(|error| PortError::failed("other emissions were expected", error))
    }
}

impl MediaDownloader for Replay {
    fn download(
        &self,
        request: &DownloadRequest<'_>,
        monitor: &dyn Monitor,
    ) -> Result<PathBuf, DownloadError> {
        if request.url.contains("blocked") {
            let what = "yt-dlp".to_owned();
            return Err(PortError::Blocked { what }.into());
        }
        self.take_time(monitor)?;
        let clip = request.url.rsplit('/').next().unwrap_or_default();
        let name = format!("{clip}.wav");
        let failed = |error| PortError::failed("the clip could not be copied", error);
        fs::create_dir_all(request.directory).map_err(failed)?;
        let file = request.directory.join(&name);
        let clips = self.parity.with_file_name("clips");
        fs::copy(clips.join(&name), &file).map_err(failed)?;
        Ok(file)
    }
}

fn unreadable(error: impl Into<Box<dyn std::error::Error + Send + Sync>>) -> PortError {
    PortError::failed("a recorded file could not be read", error)
}

fn json<T: DeserializeOwned>(path: &Path) -> Result<T, PortError> {
    let json = fs::read(path).map_err(unreadable)?;
    serde_json::from_slice(&json).map_err(unreadable)
}

/// The values of a `.npy` file of `<f4`, and the length of its last axis.
fn npy(path: &Path) -> Result<(Vec<f32>, usize), PortError> {
    let bytes = fs::read(path).map_err(unreadable)?;
    let parsed = (|| {
        let header = bytes.strip_prefix(b"\x93NUMPY\x01\x00")?;
        let (length, rest) = header.split_first_chunk::<2>()?;
        let (header, data) = rest.split_at_checked(u16::from_le_bytes(*length).into())?;
        let header = std::str::from_utf8(header).ok()?;
        let shape = header
            .contains("'<f4'")
            .then(|| header.split(['(', ')']).nth(1))??;
        let last_axis = shape.split(',').rfind(|axis| !axis.trim().is_empty())?;
        let (values, _) = data.as_chunks::<4>();
        let values = values.iter().map(|value| f32::from_le_bytes(*value));
        Some((values.collect(), last_axis.trim().parse().ok()?))
    })();
    parsed.ok_or_else(|| unreadable("it is not an array of <f4"))
}

/// A recording in 16 bits, as every one of these is.
fn wav(path: &Path) -> Result<Audio, PortError> {
    let bytes = fs::read(path).map_err(unreadable)?;
    let at = bytes.windows(4).position(|name| name == b"data");
    let samples = at.and_then(|at| bytes.get(at + 8..));
    let (samples, _) = samples
        .ok_or_else(|| unreadable("it is not a recording"))?
        .as_chunks::<2>();
    let samples = samples.iter().map(|sample| i16::from_le_bytes(*sample));
    Ok(Audio {
        samples: samples.map(|sample| f32::from(sample) / 32_768.0).collect(),
        sample_rate: ANALYSIS_RATE,
    })
}
