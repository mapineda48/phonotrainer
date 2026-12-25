//! ONNX Runtime: loading a network, running it, and stopping either halfway.

use std::{
    path::Path,
    sync::{
        OnceLock,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

use ort::{
    environment::Environment,
    logging::LogLevel,
    session::{RunOptions, Session, SessionInputValue, SessionOutputs},
};
use pt_domain::ports::{Monitor, PortError};

use crate::weights::Weights;

/// How often a working runtime is checked against the user's cancellation.
const CANCEL_POLL: Duration = Duration::from_millis(50);

/// Folder of the weights of a graph that was not read from a file.
const WEIGHTS_FOLDER: &str = "session.model_external_initializers_file_folder_path";

#[derive(Debug)]
pub(crate) struct Model {
    /// How the user knows it: "the phone recognizer".
    pub(crate) what: &'static str,
    pub(crate) graph: &'static [u8],
    pub(crate) weights: Weights,
    /// Whether every input has the same length.
    pub(crate) fixed_length: bool,
}

/// A network in memory.
#[derive(Debug)]
pub(crate) struct Network {
    what: &'static str,
    session: Session,
}

impl Network {
    /// `weights` is the file the model names.
    pub(crate) fn load(
        model: &Model,
        weights: &Path,
        monitor: &dyn Monitor,
    ) -> Result<Self, PortError> {
        model.weights.check(weights, model.what)?;
        // The runtime resolves the name in the graph against this folder.
        let folder = std::path::absolute(weights)
            .ok()
            .and_then(|path| path.parent().map(Path::to_owned))
            .and_then(|folder| folder.into_os_string().into_string().ok())
            .ok_or_else(|| PortError::Unavailable {
                what: model.what.to_owned(),
                reason: format!("the path {} is not valid text", weights.display()),
            })?;
        let session = open(model, &folder, monitor).map_err(|error| {
            cancelled_or(monitor, || {
                PortError::failed(format!("{} could not be loaded", model.what), error)
            })
        })?;
        Ok(Self {
            what: model.what,
            session,
        })
    }

    /// Runs the network and gives its outputs to `read`.
    pub(crate) fn run<T>(
        &mut self,
        inputs: &[SessionInputValue<'_>],
        monitor: &dyn Monitor,
        read: impl Fn(&SessionOutputs<'_>) -> ort::Result<T>,
    ) -> Result<T, PortError> {
        monitor.checkpoint()?;
        let session = &mut self.session;
        let result = RunOptions::new().and_then(|options| {
            // The runtime looks between one operator and the next.
            let terminate = || options.terminate();
            let outputs = stop_if_cancelled(monitor, terminate, || {
                session.run_with_options(inputs, &options)
            })?;
            read(&outputs)
        });
        result.map_err(|error| {
            cancelled_or(monitor, || {
                PortError::failed(format!("{} failed", self.what), error)
            })
        })
    }
}

fn open(model: &Model, folder: &str, monitor: &dyn Monitor) -> ort::Result<Session> {
    let mut builder = Session::builder(environment()?)?
        // With inputs of many lengths, a plan of the memory of each one made repeated runs take
        // five times longer.
        .with_memory_pattern(model.fixed_length)?
        .with_config_entry(WEIGHTS_FOLDER, folder)?;
    let canceler = builder.canceler();
    stop_if_cancelled(
        monitor,
        || canceler.cancel(),
        || builder.commit_from_memory(model.graph),
    )
}

/// Does `work` and, as soon as the user cancels, calls `stop` from another thread.
fn stop_if_cancelled<T>(
    monitor: &dyn Monitor,
    stop: impl Fn() -> ort::Result<()> + Send,
    work: impl FnOnce() -> T,
) -> T {
    thread::scope(|scope| {
        // Dropped when the work ends, however it ends, and that ends the watch.
        let (_working, ended) = mpsc::channel::<()>();
        scope.spawn(move || {
            while ended.recv_timeout(CANCEL_POLL) == Err(RecvTimeoutError::Timeout) {
                if monitor.is_cancelled() {
                    if let Err(error) = stop() {
                        tracing::warn!(%error, "what was cancelled goes on to its end");
                    }
                    return;
                }
            }
        });
        work()
    })
}

/// What was stopped halfway ends with an error like any other.
fn cancelled_or(monitor: &dyn Monitor, failure: impl FnOnce() -> PortError) -> PortError {
    monitor.checkpoint().err().unwrap_or_else(failure)
}

/// The runtime allows one environment per process. It is never released: its threads must not
/// outlive it, and at exit nobody can say in which order things go.
fn environment() -> ort::Result<&'static Environment> {
    static ENVIRONMENT: OnceLock<Environment> = OnceLock::new();
    if let Some(environment) = ENVIRONMENT.get() {
        return Ok(environment);
    }
    let environment = ort::init()
        .with_name("phonotrainer")
        .with_telemetry(false)
        .build()?;
    // Otherwise it describes every operator to a subscriber that seldom listens.
    environment.set_log_level(LogLevel::Warning);
    Ok(ENVIRONMENT.get_or_init(|| environment))
}
