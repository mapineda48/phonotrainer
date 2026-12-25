//! How far the work got, on the standard error, and Ctrl+C.

use std::{
    io::{self, IsTerminal, Write},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
};

use pt_app::pipeline::AnalysisMonitor;
use pt_domain::{
    job::{Progress, Stage},
    ports::Monitor,
};

pub(crate) struct Terminal {
    cancelled: Arc<AtomicBool>,
    line: Mutex<Line>,
}

#[derive(Default)]
struct Line {
    what: String,
    percent: Option<u8>,
}

impl Terminal {
    /// From now on Ctrl+C cancels, which leaves nothing half written.
    pub(crate) fn new() -> Result<Self, ctrlc::Error> {
        let cancelled = Arc::<AtomicBool>::default();
        let flag = Arc::clone(&cancelled);
        ctrlc::set_handler(move || flag.store(true, Ordering::Relaxed))?;
        Ok(Self {
            cancelled,
            line: Mutex::default(),
        })
    }

    pub(crate) fn start(&self, what: impl Into<String>) {
        let mut line = self.line();
        end(&mut line);
        line.what = what.into();
        eprint!("{}", line.what);
        if !io::stderr().is_terminal() {
            eprintln!();
        }
    }

    pub(crate) fn end(&self) {
        end(&mut self.line());
    }

    /// Written over itself. In a file, only what starts is worth a line.
    fn advance(&self, fraction: f32) {
        let mut line = self.line();
        let percent = (fraction.clamp(0.0, 1.0) * 100.0) as u8;
        if line.percent.replace(percent) != Some(percent) && io::stderr().is_terminal() {
            eprint!("\r{} {percent} %", line.what);
            let _ = io::stderr().flush();
        }
    }

    fn line(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn stop(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

fn end(line: &mut Line) {
    if !line.what.is_empty() && io::stderr().is_terminal() {
        eprintln!();
    }
    *line = Line::default();
}

/// Of what is downloaded.
impl Monitor for Terminal {
    fn progress(&self, fraction: f32) {
        if self.line().what.is_empty() {
            self.start(doing(Stage::Download));
        }
        self.advance(fraction);
    }

    fn is_cancelled(&self) -> bool {
        self.stop()
    }
}

impl AnalysisMonitor for Terminal {
    fn progress(&self, progress: Progress) {
        let what = doing(progress.stage);
        if self.line().what != what {
            self.start(what);
        }
        if let Some(fraction) = progress.fraction {
            self.advance(fraction);
        }
    }

    fn is_cancelled(&self) -> bool {
        self.stop()
    }
}

const fn doing(stage: Stage) -> &'static str {
    match stage {
        Stage::Download => "Downloading the media",
        Stage::ExtractAudio => "Extracting the audio",
        Stage::SeparateDialogue => "Separating the dialogue",
        Stage::Transcribe => "Transcribing the speech",
        Stage::RecognizePhones => "Recognizing the phones",
        Stage::MeasureProsody => "Measuring the prosody",
        Stage::LabelPhenomena => "Labeling the phenomena",
        Stage::Save => "Saving the results",
    }
}
