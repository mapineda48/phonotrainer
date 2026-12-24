//! ONNX Runtime: loading a network, and stopping it halfway.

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
    session::{RunOptions, Session, SessionInputValue, SessionOutputs},
};
use pt_domain::ports::{Monitor, PortError};

use crate::weights::Weights;

/// How often a running network is checked against the user's cancellation.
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
    pub(crate) fn load(model: &Model, weights: &Path) -> Result<Self, PortError> {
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
        let session = open(model, &folder)
            .map_err(|e| PortError::failed(format!("{} could not be loaded", model.what), e))?;
        Ok(Self {
            what: model.what,
            session,
        })
    }

    pub(crate) fn run<const N: usize>(
        &mut self,
        inputs: [SessionInputValue<'_>; N],
    ) -> Result<SessionOutputs<'_>, PortError> {
        self.session
            .run(inputs)
            .map_err(|e| PortError::failed(format!("{} failed", self.what), e))
    }

    /// As [`Network::run`], but it ends as soon as the user cancels: the runtime looks between one
    /// operator and the next.
    pub(crate) fn run_until_cancelled<'a, const N: usize>(
        &'a mut self,
        inputs: [SessionInputValue<'_>; N],
        options: &'a RunOptions,
        monitor: &dyn Monitor,
    ) -> Result<SessionOutputs<'a>, PortError> {
        monitor.checkpoint()?;
        let session = &mut self.session;
        let outputs = thread::scope(|scope| {
            // Dropped when the run ends, however it ends, and that ends the watch.
            let (_running, ended) = mpsc::channel::<()>();
            scope.spawn(move || {
                while ended.recv_timeout(CANCEL_POLL) == Err(RecvTimeoutError::Timeout) {
                    if monitor.is_cancelled() {
                        if let Err(error) = options.terminate() {
                            tracing::warn!(%error, "a cancelled run goes on to its end");
                        }
                        return;
                    }
                }
            });
            session.run_with_options(inputs, options)
        });
        outputs.map_err(|error| {
            // A terminated run is an error like any other.
            monitor
                .checkpoint()
                .err()
                .unwrap_or_else(|| PortError::failed(format!("{} failed", self.what), error))
        })
    }
}

fn open(model: &Model, folder: &str) -> ort::Result<Session> {
    Session::builder(environment()?)?
        // With inputs of many lengths, a plan of the memory of each one made repeated runs take
        // five times longer.
        .with_memory_pattern(model.fixed_length)?
        .with_config_entry(WEIGHTS_FOLDER, folder)?
        .commit_from_memory(model.graph)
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
    Ok(ENVIRONMENT.get_or_init(|| environment))
}
