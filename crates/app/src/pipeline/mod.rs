//! The analysis: from a media file to the document that describes how its words were said.
//!
//! ```text
//! media → audio → (dialogue) → transcript → citation forms aligned ┐
//!                                         → phones heard ──────────┴→ words → labels, prosody
//! ```
//!
//! Engines run one at a time, in the order of [`Stage`]. What happens between them is a pure
//! function of what they gave.

mod describe;
mod dialogue;
mod neighbors;
mod phrase;

use std::{fmt, path::Path};

use pt_domain::{
    Analysis, Audio,
    analysis::{DialogueSeparation, Meta, Models, PhoneCleanup, Summary},
    audio::ANALYSIS_RATE,
    job::{AnalysisOptions, Progress, Stage},
    phenomenon::RULES_VERSION,
    ports::{
        DialogueSeparator, MediaDecoder, Monitor, PhoneRecognizer, PortError, SpeechToText,
        Unmonitored,
    },
};
use pt_dsp::{Sound, TimeSpan, praat, prosody::Prosody};
use pt_phonetics::{
    BadAsset,
    canonical::Pronouncer,
    metrics,
    rules::count_phenomena,
    timit::{Vocabulary, VocabularyError, WrongVocabulary},
};

use crate::store::{AnalysisFolder, Draft, StoreError, Track};
use describe::describe;
pub(crate) use dialogue::is_for_the_document;
use phrase::{Acoustics, Phrase};

/// How the citation forms got their times, for the document.
const ALIGNMENT: &str = "CTC forced alignment of the CMUdict citation form over TIMIT-61 emissions";

/// How an analysis reports back, and how it learns it should stop.
pub trait AnalysisMonitor: Sync {
    /// Called when a stage starts and as it advances.
    fn progress(&self, progress: Progress);

    fn is_cancelled(&self) -> bool;
}

impl AnalysisMonitor for Unmonitored {
    fn progress(&self, _progress: Progress) {}

    fn is_cancelled(&self) -> bool {
        false
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AnalyzeError {
    /// The user cancelled: an order, not a failure.
    #[error("cancelled")]
    Cancelled,
    #[error("the analysis failed while {}", doing(*stage))]
    Failed {
        stage: Stage,
        #[source]
        reason: Failure,
    },
}

/// What made a stage fail.
#[derive(Debug, thiserror::Error)]
pub enum Failure {
    #[error(transparent)]
    Engine(#[from] PortError),
    #[error(transparent)]
    Emissions(#[from] WrongVocabulary),
    #[error(transparent)]
    Prosody(#[from] praat::AnalysisError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

const fn doing(stage: Stage) -> &'static str {
    match stage {
        Stage::Download => "downloading the media",
        Stage::ExtractAudio => "extracting the audio",
        Stage::SeparateDialogue => "separating the dialogue",
        Stage::Transcribe => "transcribing the speech",
        Stage::RecognizePhones => "recognizing the phones",
        Stage::MeasureProsody => "measuring the prosody",
        Stage::LabelPhenomena => "labeling the phenomena",
        Stage::Save => "saving the results",
    }
}

/// The analyzer cannot be built.
#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error(transparent)]
    PhoneRecognizer(#[from] VocabularyError),
    #[error(transparent)]
    Dictionary(#[from] BadAsset),
}

/// Everything an analysis asks of the outside world.
pub struct Engines {
    pub media: Box<dyn MediaDecoder>,
    /// `None` when it is not installed: recordings are then analyzed as they are.
    pub separator: Option<Box<dyn DialogueSeparator>>,
    pub speech: Box<dyn SpeechToText>,
    pub phones: Box<dyn PhoneRecognizer>,
}

impl fmt::Debug for Engines {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Engines")
            .field("separator", &self.separator.as_ref().map(|s| s.model_id()))
            .field("phones", &self.phones.model_id())
            .finish_non_exhaustive()
    }
}

/// Analyzes one recording at a time. Building one reads the dictionary: keep it.
#[derive(Debug)]
pub struct Analyzer {
    engines: Engines,
    vocabulary: Vocabulary,
    pronouncer: Pronouncer,
}

impl Analyzer {
    pub fn new(engines: Engines) -> Result<Self, SetupError> {
        Ok(Self {
            vocabulary: Vocabulary::new(engines.phones.labels())?,
            pronouncer: Pronouncer::embedded()?,
            engines,
        })
    }

    /// Analyzes a media file and leaves the document and its audio in `folder`. They appear there
    /// together at the end: one that is cancelled, or fails before [`Stage::Save`], changes
    /// nothing.
    pub fn analyze(
        &mut self,
        source: &Path,
        options: &AnalysisOptions,
        folder: &AnalysisFolder,
        monitor: &dyn AnalysisMonitor,
    ) -> Result<Analysis, AnalyzeError> {
        let step = Step::start(Stage::ExtractAudio, monitor)?;
        let mut draft = folder.draft().map_err(|e| step.failed(e))?;
        let mix = self.extract_audio(source, &mut draft, &step)?;
        let (audio, separation) = if options.separate_dialogue {
            let step = Step::start(Stage::SeparateDialogue, monitor)?;
            self.separate_dialogue(source, mix, &mut draft, &step)?
        } else {
            (mix, dialogue::not_asked_for())
        };

        let step = Step::start(Stage::Transcribe, monitor)?;
        let transcript = self
            .engines
            .speech
            .transcribe(&audio, options.whisper_model, &options.language, &step)
            .map_err(|e| step.failed(e))?;
        let phrases: Vec<Phrase> = transcript
            .segments
            .into_iter()
            .map(|segment| Phrase::new(segment, &self.pronouncer))
            .collect();
        let spans: Vec<TimeSpan> = phrases.iter().map(|phrase| phrase.span).collect();

        let step = Step::start(Stage::RecognizePhones, monitor)?;
        let mut heard = self.recognize_phones(&audio, &phrases, &step)?;
        neighbors::keep_own_phones(&spans, &mut heard);

        let step = Step::start(Stage::MeasureProsody, monitor)?;
        // A phrase is, as a rule, the turn of one speaker: each gets a pitch range of its own.
        let prosody = Prosody::analyze(&Sound::from(&audio), &spans).map_err(|e| step.failed(e))?;
        drop(audio);

        let step = Step::start(Stage::LabelPhenomena, monitor)?;
        let mut segments = Vec::with_capacity(phrases.len());
        for (phrase, heard) in phrases.iter().zip(&heard) {
            step.checkpoint().map_err(|e| step.failed(e))?;
            segments.push(describe(phrase, heard, &prosody));
        }
        let mut analysis = Analysis {
            meta: Meta {
                source: file_name(source),
                duration: transcript.duration,
                language: transcript.language,
                phonotrainer_version: env!("CARGO_PKG_VERSION").to_owned(),
                rules_version: Some(RULES_VERSION),
                phone_engine: Some(self.engines.phones.engine().to_owned()),
                models: Models {
                    asr: self.engines.speech.model_id(options.whisper_model),
                    phones: self.engines.phones.model_id().to_owned(),
                    alignment: ALIGNMENT.to_owned(),
                },
                attraction: false,
                dialogue_separation: Some(separation),
                form_scoring: None,
                phone_cleanup: PhoneCleanup::default(),
            },
            summary: Summary {
                phenomena_counts: count_phenomena(&segments),
                metrics: None,
            },
            segments,
        };
        analysis.summary.metrics = Some(metrics::compute(&analysis));

        let step = Step::start(Stage::Save, monitor)?;
        draft.publish(&analysis).map_err(|e| step.failed(e))?;
        Ok(analysis)
    }

    fn extract_audio(
        &self,
        source: &Path,
        draft: &mut Draft<'_>,
        step: &Step<'_>,
    ) -> Result<Audio, AnalyzeError> {
        let media = &self.engines.media;
        let mut mix = media
            .decode_mono(source, ANALYSIS_RATE, step)
            .map_err(|e| step.failed(e))?;
        draft
            .keep(Track::Mix, &mut mix)
            .map_err(|e| step.failed(e))?;
        Ok(mix)
    }

    /// The audio that every later engine receives: the dialogue, or the mix without it.
    fn separate_dialogue(
        &mut self,
        source: &Path,
        mix: Audio,
        draft: &mut Draft<'_>,
        step: &Step<'_>,
    ) -> Result<(Audio, DialogueSeparation), AnalyzeError> {
        let separator = self.engines.separator.as_deref_mut();
        let (dialogue, report) =
            dialogue::separate(separator, source, &mix, draft, step).map_err(|e| step.failed(e))?;
        Ok((dialogue.unwrap_or(mix), report))
    }

    /// One phrase at a time: the emissions of a long recording never pile up.
    fn recognize_phones(
        &mut self,
        audio: &Audio,
        phrases: &[Phrase],
        step: &Step<'_>,
    ) -> Result<Vec<Acoustics>, AnalyzeError> {
        let mut heard = Vec::with_capacity(phrases.len());
        for phrase in phrases {
            step.checkpoint().map_err(|e| step.failed(e))?;
            let excerpt = phrase.excerpt(audio);
            let emissions = self
                .engines
                .phones
                .emissions(excerpt.samples)
                .map_err(|e| step.failed(e))?;
            heard.push(
                phrase
                    .listen(&self.vocabulary, &emissions, excerpt.offset)
                    .map_err(|e| step.failed(e))?,
            );
            step.progress(heard.len() as f32 / phrases.len() as f32);
        }
        Ok(heard)
    }
}

/// The document names the media, never where it was.
fn file_name(source: &Path) -> String {
    let name = source.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

/// A stage under way, which is also what its engine reports to.
struct Step<'a> {
    stage: Stage,
    monitor: &'a dyn AnalysisMonitor,
}

impl<'a> Step<'a> {
    fn start(stage: Stage, monitor: &'a dyn AnalysisMonitor) -> Result<Self, AnalyzeError> {
        monitor.progress(Progress {
            stage,
            fraction: None,
        });
        let step = Self { stage, monitor };
        step.checkpoint().map_err(|e| step.failed(e))?;
        Ok(step)
    }

    fn failed(&self, reason: impl Into<Failure>) -> AnalyzeError {
        match reason.into() {
            Failure::Engine(PortError::Cancelled) => AnalyzeError::Cancelled,
            reason => AnalyzeError::Failed {
                stage: self.stage,
                reason,
            },
        }
    }
}

impl Monitor for Step<'_> {
    fn progress(&self, fraction: f32) {
        self.monitor.progress(Progress {
            stage: self.stage,
            fraction: Some(fraction),
        });
    }

    fn is_cancelled(&self) -> bool {
        self.monitor.is_cancelled()
    }
}
