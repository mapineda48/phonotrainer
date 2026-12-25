//! ONNX Runtime: loading a network, running it, and stopping either halfway.

use std::{
    path::{self, Path},
    sync::{
        Mutex, OnceLock, PoisonError,
        mpsc::{self, RecvTimeoutError},
    },
    thread,
    time::Duration,
};

use ort::{
    device::Device,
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

/// The library for `with_gpu`, inside the package that ONNX Runtime publishes. On Windows it needs
/// `dxcompiler.dll` beside it.
pub const GPU_PROVIDER_FILE: &str = if cfg!(windows) {
    "onnxruntime_providers_webgpu.dll"
} else {
    "libonnxruntime_providers_webgpu.so"
};

/// The name the GPU provider gives itself, and prefix of its options.
const GPU_PROVIDER: &str = "WebGpuExecutionProvider";

/// A network in memory.
#[derive(Debug)]
pub(crate) struct Network {
    model: &'static Model,
    /// The folder of the weights.
    folder: String,
    session: Session,
    on_gpu: bool,
}

impl Network {
    /// `weights` is the file the model names, and `gpu` the library of the GPU provider. Without
    /// it, or if the network does not load there, it runs on the CPU.
    pub(crate) fn load(
        model: &'static Model,
        weights: &Path,
        gpu: Option<&Path>,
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
        let on_gpu = gpu.and_then(|provider| {
            open(model, &folder, Some(provider), monitor)
                .inspect_err(|error| tracing::warn!(%error, "{} stays on the CPU", model.what))
                .ok()
        });
        monitor.checkpoint()?;
        Ok(Self {
            on_gpu: on_gpu.is_some(),
            session: match on_gpu {
                Some(session) => session,
                None => open_on_cpu(model, &folder, monitor)?,
            },
            model,
            folder,
        })
    }

    /// Runs the network and gives its outputs to `read`.
    ///
    /// A GPU can go away at any moment, with its driver or with its eGPU. The network then moves to
    /// the CPU for good, and nobody else notices.
    pub(crate) fn run<T>(
        &mut self,
        inputs: &[SessionInputValue<'_>],
        monitor: &dyn Monitor,
        read: impl Fn(&SessionOutputs<'_>) -> ort::Result<T>,
    ) -> Result<T, PortError> {
        match self.try_to_run(inputs, monitor, &read) {
            Err(PortError::Failed { source, .. }) if self.on_gpu => {
                tracing::warn!(error = source, "{} leaves the GPU", self.model.what);
                self.session = open_on_cpu(self.model, &self.folder, monitor)?;
                self.on_gpu = false;
                self.try_to_run(inputs, monitor, &read)
            }
            result => result,
        }
    }

    fn try_to_run<T>(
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
                PortError::failed(format!("{} failed", self.model.what), error)
            })
        })
    }
}

fn open_on_cpu(model: &Model, folder: &str, monitor: &dyn Monitor) -> Result<Session, PortError> {
    open(model, folder, None, monitor).map_err(|error| {
        cancelled_or(monitor, || {
            PortError::failed(format!("{} could not be loaded", model.what), error)
        })
    })
}

fn open(
    model: &Model,
    folder: &str,
    gpu: Option<&Path>,
    monitor: &dyn Monitor,
) -> ort::Result<Session> {
    let environment = environment()?;
    let mut builder = Session::builder(environment)?
        // With inputs of many lengths, a plan of the memory of each one made repeated runs take
        // five times longer.
        .with_memory_pattern(model.fixed_length)?
        .with_config_entry(WEIGHTS_FOLDER, folder)?;
    if let Some(provider) = gpu {
        // Of two GPUs, the fast one: the other is there to save battery.
        let preference = (
            format!("{GPU_PROVIDER}.powerPreference"),
            "high-performance".to_owned(),
        );
        let gpu = find_gpu(environment, provider)?;
        builder = builder.with_devices([gpu], Some(&[preference]))?;
    }
    let canceler = builder.canceler();
    stop_if_cancelled(
        monitor,
        || canceler.cancel(),
        || builder.commit_from_memory(model.graph),
    )
}

/// The device that stands for all the GPUs. The library is loaded with the first call, and stays.
fn find_gpu<'a>(environment: &'a Environment, provider: &Path) -> ort::Result<Device<'a>> {
    static LOADING: Mutex<()> = Mutex::new(());
    let _loading = LOADING.lock().unwrap_or_else(PoisonError::into_inner);
    let find = || {
        environment
            .devices()
            .find(|device| device.ep().is_ok_and(|name| name == GPU_PROVIDER))
    };
    if let Some(gpu) = find() {
        return Ok(gpu);
    }
    // ONNX Runtime looks for a relative path next to the executable, not in the current folder.
    let provider = path::absolute(provider).map_err(ort::Error::wrap)?;
    environment.register_ep_library("webgpu", provider)?;
    find().ok_or_else(|| ort::Error::new("there is no GPU"))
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

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use ort::value::TensorRef;
    use pt_domain::ports::Unmonitored;

    use super::*;

    /// Two numbers that come out as they went in.
    static IDENTITY: Model = Model {
        what: "the test network",
        graph: b"\x08\x08\x42\x02\x10\x0d\x3a\x37\
            \x0a\x10\x0a\x01x\x12\x01y\x22\x08Identity\
            \x12\x01g\
            \x5a\x0f\x0a\x01x\x12\x0a\x0a\x08\x08\x01\x12\x04\x0a\x02\x08\x02\
            \x62\x0f\x0a\x01y\x12\x0a\x0a\x08\x08\x01\x12\x04\x0a\x02\x08\x02",
        weights: Weights {
            name: "",
            size: 0,
            ends: "",
        },
        fixed_length: true,
    };

    /// Runs a network whose first `failures` runs fail. Returns how many times it ran too.
    fn run(network: &mut Network, failures: u32) -> (Result<Vec<f32>, PortError>, u32) {
        let runs = Cell::new(0);
        let input = TensorRef::from_array_view(([2], [0.25_f32, -1.0].as_slice())).unwrap();
        let result = network.run(&[input.into()], &Unmonitored, |outputs| {
            runs.set(runs.get() + 1);
            if runs.get() <= failures {
                return Err(ort::Error::new("the device is lost"));
            }
            Ok(outputs[0].try_extract_tensor::<f32>()?.1.to_vec())
        });
        (result, runs.get())
    }

    fn network(on_gpu: bool) -> Network {
        Network {
            model: &IDENTITY,
            folder: String::new(),
            session: open_on_cpu(&IDENTITY, "", &Unmonitored).unwrap(),
            on_gpu,
        }
    }

    #[test]
    fn a_network_leaves_a_gpu_that_fails_and_repeats_the_run() {
        let mut network = network(true);
        let (result, runs) = run(&mut network, 1);
        assert_eq!((result.unwrap(), runs), (vec![0.25, -1.0], 2));
        assert!(!network.on_gpu);
    }

    #[test]
    fn on_the_cpu_a_failure_is_final() {
        let (result, runs) = run(&mut network(false), 1);
        assert!(
            matches!(result, Err(PortError::Failed { .. })),
            "{result:?}"
        );
        assert_eq!(runs, 1);
    }
}
