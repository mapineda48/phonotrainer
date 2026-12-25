//! Where the application says what happened, for whoever has to find out.

use std::path::Path;

use pt_engines::QUIET_ENGINES;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::{EnvFilter, Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt};

const DAYS_KEPT: usize = 7;

/// To a file per day in `folder`, and to the console when there is one. The files may name paths
/// of this computer: nothing sends them anywhere.
pub(crate) fn start(folder: &Path) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(format!("info,{QUIET_ENGINES}")));
    // It looks for old files before it makes the folder, and complains on the console. If the folder
    // cannot be made, neither can the file, which is told below.
    let _ = std::fs::create_dir_all(folder);
    let file = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("phonotrainer")
        .filename_suffix("log")
        .max_log_files(DAYS_KEPT)
        .build(folder);
    let (file, problem) = match file {
        Ok(file) => (Some(fmt::layer().with_ansi(false).with_writer(file)), None),
        Err(error) => (None, Some(error)),
    };
    tracing_subscriber::registry()
        .with(fmt::layer().with_writer(std::io::stderr).and_then(file))
        .with(filter)
        .init();
    if let Some(error) = problem {
        tracing::error!(%error, "there will be no log file");
    }
    // A release has no console where a panic would be seen.
    let usual = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        tracing::error!(%panic, "panicked");
        usual(panic);
    }));
}
