//! Engines that give what a test tells them to, and remember what they were asked.

use std::{
    path::Path,
    sync::{Arc, Mutex},
};

use pt_app::pipeline::{AnalysisMonitor, Analyzer, Engines};
use pt_domain::{
    Audio, Emissions, Transcript,
    audio::ANALYSIS_RATE,
    job::{Progress, Stage, WhisperModel},
    ports::{DialogueSeparator, MediaDecoder, Monitor, PhoneRecognizer, PortError, SpeechToText},
};

/// How an engine ends its call when it does not do its work.
#[derive(Clone, Debug)]
pub(crate) enum Fault {
    Cancelled,
    Broken(String),
}

/// The log-probabilities of a phrase, row by row.
#[derive(Clone, Debug)]
pub(crate) struct Matrix {
    pub(crate) values: Vec<f32>,
    pub(crate) columns: usize,
}

#[derive(Clone, Debug)]
pub(crate) struct Given {
    pub(crate) mix: Audio,
    /// `None`: there is no separator.
    pub(crate) dialogue: Option<Audio>,
    pub(crate) transcript: Transcript,
    pub(crate) labels: Vec<String>,
    /// One per phrase.
    pub(crate) emissions: Vec<Matrix>,
    /// The engine of this stage fails.
    pub(crate) fault: Option<(Stage, Fault)>,
}

#[derive(Debug, Default)]
pub(crate) struct Asked {
    /// One entry per call.
    pub(crate) stages: Vec<Stage>,
    pub(crate) transcribed: Option<Audio>,
    pub(crate) excerpts: Vec<Vec<f32>>,
}

/// All the engines in one.
#[derive(Clone, Debug)]
pub(crate) struct Fake {
    given: Arc<Given>,
    asked: Arc<Mutex<Asked>>,
}

impl Fake {
    pub(crate) fn new(given: Given) -> Self {
        Self {
            given: Arc::new(given),
            asked: Arc::default(),
        }
    }

    pub(crate) fn analyzer(&self) -> Analyzer {
        let separator = self.given.dialogue.as_ref();
        Analyzer::new(Engines {
            media: Box::new(self.clone()),
            separator: separator.map(|_| Box::new(self.clone()) as _),
            speech: Box::new(self.clone()),
            phones: Box::new(self.clone()),
        })
        .unwrap()
    }

    pub(crate) fn asked(&self) -> Asked {
        std::mem::take(&mut self.asked.lock().unwrap())
    }

    fn called(&self, stage: Stage, remember: impl FnOnce(&mut Asked)) -> Result<(), PortError> {
        let mut asked = self.asked.lock().unwrap();
        asked.stages.push(stage);
        remember(&mut asked);
        match &self.given.fault {
            Some((at, Fault::Cancelled)) if *at == stage => Err(PortError::Cancelled),
            Some((at, Fault::Broken(why))) if *at == stage => Err(PortError::BadInput(why.clone())),
            _ => Ok(()),
        }
    }
}

impl MediaDecoder for Fake {
    fn decode_mono(
        &self,
        _media: &Path,
        sample_rate: u32,
        _monitor: &dyn Monitor,
    ) -> Result<Audio, PortError> {
        assert_eq!(sample_rate, ANALYSIS_RATE);
        self.called(Stage::ExtractAudio, |_| ())?;
        Ok(self.given.mix.clone())
    }

    fn decode_stereo(
        &self,
        _media: &Path,
        _sample_rate: u32,
        _monitor: &dyn Monitor,
        _on_block: &mut dyn FnMut(&[f32]) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        panic!("an analysis does not decode in stereo")
    }
}

impl DialogueSeparator for Fake {
    fn model_id(&self) -> &str {
        "htdemucs"
    }

    fn separate(&mut self, _media: &Path, monitor: &dyn Monitor) -> Result<Audio, PortError> {
        self.called(Stage::SeparateDialogue, |_| ())?;
        monitor.progress(0.5);
        Ok(self.given.dialogue.clone().unwrap())
    }
}

impl SpeechToText for Fake {
    fn model_id(&self, model: WhisperModel) -> String {
        format!("faster-whisper {} (int8)", model.key())
    }

    fn transcribe(
        &mut self,
        audio: &Audio,
        _model: WhisperModel,
        _language: &str,
        monitor: &dyn Monitor,
    ) -> Result<Transcript, PortError> {
        self.called(Stage::Transcribe, |asked| {
            asked.transcribed = Some(audio.clone());
        })?;
        monitor.progress(0.5);
        Ok(self.given.transcript.clone())
    }
}

impl PhoneRecognizer for Fake {
    fn engine(&self) -> &str {
        "timit61"
    }

    fn model_id(&self) -> &str {
        "excalibur12/wav2vec2-large-lv60_phoneme-timit_english_timit-4k"
    }

    fn labels(&self) -> &[String] {
        &self.given.labels
    }

    fn emissions(&mut self, samples: &[f32]) -> Result<Emissions, PortError> {
        let mut phrase = 0;
        self.called(Stage::RecognizePhones, |asked| {
            phrase = asked.excerpts.len();
            asked.excerpts.push(samples.to_vec());
        })?;
        let Matrix { values, columns } = self.given.emissions[phrase].clone();
        Ok(Emissions::new(values, columns, samples.len(), ANALYSIS_RATE).unwrap())
    }
}

/// Writes down what is reported, and cancels once a certain report arrives.
#[derive(Debug, Default)]
pub(crate) struct Recorder {
    pub(crate) reports: Mutex<Vec<Progress>>,
    pub(crate) cancel_at: Option<Progress>,
}

impl Recorder {
    /// The stages in the order they started.
    pub(crate) fn stages(&self) -> Vec<Stage> {
        let reports = self.reports.lock().unwrap();
        let starts = reports.iter().filter(|report| report.fraction.is_none());
        starts.map(|report| report.stage).collect()
    }
}

impl AnalysisMonitor for Recorder {
    fn progress(&self, progress: Progress) {
        self.reports.lock().unwrap().push(progress);
    }

    fn is_cancelled(&self) -> bool {
        let reports = self.reports.lock().unwrap();
        self.cancel_at.is_some_and(|at| reports.contains(&at))
    }
}
