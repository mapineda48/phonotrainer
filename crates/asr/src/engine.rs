//! The port, over whisper.cpp.

use std::{
    num::NonZeroUsize,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, RecvTimeoutError},
    },
    thread::{self, JoinHandle},
    time::Duration,
};

use pt_domain::{
    Audio, Transcript,
    audio::ANALYSIS_RATE,
    job::WhisperModel,
    num::round_ms,
    ports::{Monitor, PortError, SpeechToText},
};
use whisper_rs::{
    DtwMode, DtwParameters, WhisperContext, WhisperContextParameters, WhisperError, get_lang_id,
};

use crate::{
    compute::{Compute, gpus},
    decoder::Decoder,
    models,
    phrases::segments,
    speech::Timeline,
    vad::VoiceDetector,
    words::Word,
};

/// How often a cancellation is looked for.
const POLL: Duration = Duration::from_millis(50);

/// Speech to text with whisper.cpp. Holds the last model it used in memory.
#[derive(Debug)]
pub struct WhisperCpp {
    models: PathBuf,
    compute: Compute,
    threads: i32,
    detector: Option<VoiceDetector>,
    loaded: Option<(WhisperModel, WhisperContext)>,
    /// A cancelled call that whisper.cpp has not left yet.
    leaving: Option<JoinHandle<Outcome>>,
}

type Outcome = Result<Vec<Vec<Word>>, WhisperError>;

impl WhisperCpp {
    /// Reads its models from the directory `models`, under the names [`crate::model_file`] and
    /// [`crate::VAD_MODEL_FILE`]. Nothing is loaded until the first call.
    pub fn new(models: impl Into<PathBuf>, compute: Compute) -> Self {
        crate::silence_native_logs();
        Self {
            models: models.into(),
            compute,
            threads: default_threads(),
            detector: None,
            loaded: None,
            leaving: None,
        }
    }

    /// Threads for the CPU. By default, one per core up to eight.
    #[must_use]
    pub fn with_threads(mut self, threads: NonZeroUsize) -> Self {
        self.threads = i32::try_from(threads.get()).unwrap_or(i32::MAX);
        self
    }

    fn detector(&mut self) -> Result<&mut VoiceDetector, PortError> {
        let detector = match self.detector.take() {
            Some(detector) => detector,
            None => VoiceDetector::load(&models::find(
                &self.models,
                models::VAD_MODEL_FILE,
                "the voice activity model",
            )?)?,
        };
        Ok(self.detector.insert(detector))
    }

    fn context(&mut self, model: WhisperModel) -> Result<&WhisperContext, PortError> {
        let context = match self.loaded.take() {
            Some((loaded, context)) if loaded == model => context,
            // Dropped before the next one is read: two may not fit in memory.
            other => {
                drop(other);
                self.load(model)?
            }
        };
        Ok(&self.loaded.insert((model, context)).1)
    }

    fn load(&self, model: WhisperModel) -> Result<WhisperContext, PortError> {
        let what = format!("the {} Whisper model", model.key());
        let path = models::find(&self.models, models::model_file(model), &what)?;

        let mut parameters = WhisperContextParameters::default();
        match self.compute {
            Compute::Cpu => parameters.use_gpu(false),
            Compute::Gpu(index) => {
                // whisper.cpp would silently use the CPU.
                let device = i32::try_from(index)
                    .ok()
                    .filter(|_| gpus().iter().any(|gpu| gpu.index == index))
                    .ok_or_else(|| PortError::Unavailable {
                        what: format!("GPU {index}"),
                        reason: "Vulkan does not list it".to_owned(),
                    })?;
                parameters.use_gpu(true).gpu_device(device)
            }
        };
        // Word times come from the attention weights, which flash attention does not give.
        parameters.flash_attn(false).dtw_parameters(DtwParameters {
            mode: DtwMode::ModelPreset {
                model_preset: models::alignment_heads(model),
            },
            ..DtwParameters::default()
        });

        tracing::debug!(model = model.key(), compute = ?self.compute, "loading a Whisper model");
        WhisperContext::new_with_params(&path, parameters)
            .map_err(|e| PortError::failed(format!("could not load {}", path.display()), e))
    }

    /// Waits for a cancelled call to end: it still uses the processor and the memory.
    fn finish_leaving(&mut self, monitor: &dyn Monitor) -> Result<(), PortError> {
        while self
            .leaving
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
        {
            monitor.checkpoint()?;
            thread::sleep(POLL);
        }
        self.leaving = None;
        Ok(())
    }

    /// Runs `decoder` on a thread of its own. whisper.cpp only looks for a cancellation between
    /// steps, and a step may take seconds: a cancelled call returns at once and leaves the thread
    /// to finish its step.
    fn decode(
        &mut self,
        decoder: Decoder,
        speech: Vec<f32>,
        timeline: &Arc<Timeline>,
        monitor: &dyn Monitor,
    ) -> Result<Vec<Vec<Word>>, PortError> {
        let failed = "speech recognition failed";
        let cancelled = Arc::clone(&decoder.cancelled);
        let timeline = Arc::clone(timeline);
        let (sender, progress) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("whisper".to_owned())
            .spawn(move || decoder.run(&speech, &timeline, &sender))
            .map_err(|e| PortError::failed(failed, e))?;
        loop {
            match progress.recv_timeout(POLL) {
                Ok(fraction) => monitor.progress(fraction),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => break,
            }
            if monitor.is_cancelled() {
                cancelled.store(true, Ordering::Relaxed);
                self.leaving = Some(thread);
                return Err(PortError::Cancelled);
            }
        }
        match thread.join() {
            Ok(outcome) => outcome.map_err(|e| PortError::failed(failed, e)),
            Err(_) => Err(PortError::failed(failed, "its thread panicked")),
        }
    }
}

impl SpeechToText for WhisperCpp {
    fn model_id(&self, model: WhisperModel) -> String {
        format!(
            "whisper.cpp {}",
            models::model_file(model).trim_end_matches(".bin")
        )
    }

    fn transcribe(
        &mut self,
        audio: &Audio,
        model: WhisperModel,
        language: &str,
        monitor: &dyn Monitor,
    ) -> Result<Transcript, PortError> {
        if audio.sample_rate != ANALYSIS_RATE {
            return Err(PortError::BadInput(format!(
                "speech recognition needs audio at {ANALYSIS_RATE} Hz, not {}",
                audio.sample_rate
            )));
        }
        // `get_lang_id` panics on a NUL.
        if language.contains('\0') || get_lang_id(language).is_none() {
            return Err(PortError::BadInput(format!(
                "Whisper does not know the language {language:?}"
            )));
        }
        self.finish_leaving(monitor)?;
        monitor.checkpoint()?;
        self.context(model)?;
        let probabilities = self.detector()?.probabilities(&audio.samples, monitor)?;
        let timeline = Arc::new(Timeline::new(&probabilities, audio.samples.len()));
        monitor.checkpoint()?;

        let phrases = if timeline.is_silent() {
            Vec::new()
        } else {
            let threads = self.threads;
            let context = self.context(model)?;
            let decoder = Decoder {
                // A new one each time: it remembers, and results must not depend on earlier calls.
                state: context
                    .create_state()
                    .map_err(|e| PortError::failed("could not prepare the Whisper model", e))?,
                language: language.to_owned(),
                threads,
                first_timestamp: context.token_beg(),
                end_of_text: context.token_eot(),
                cancelled: Arc::new(AtomicBool::new(false)),
            };
            self.decode(decoder, timeline.join(&audio.samples), &timeline, monitor)?
        };
        monitor.progress(1.0);

        Ok(Transcript {
            language: language.to_owned(),
            // It was given, not guessed.
            language_probability: 1.0,
            duration: round_ms(audio.duration()),
            segments: segments(phrases, &timeline),
        })
    }
}

impl Drop for WhisperCpp {
    /// Native threads must not outlive the engine: at exit they would run over freed memory.
    fn drop(&mut self) {
        if let Some(thread) = self.leaving.take() {
            let _ = thread.join();
        }
    }
}

/// Half the logical processors: the two threads of a core share the units that do this work.
fn default_threads() -> i32 {
    let logical = thread::available_parallelism().map_or(4, NonZeroUsize::get);
    i32::try_from((logical / 2).clamp(1, 8)).unwrap_or(1)
}
