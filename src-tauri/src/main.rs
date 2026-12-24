//! The desktop application: a window over `pt-app`.

// A release has no console window. A debug build keeps it for the log.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod command_names;
mod commands;
mod error;
mod events;
mod media;
#[cfg(feature = "probe")]
mod probe;
#[cfg(test)]
mod typescript;
mod window;

use std::process::ExitCode;

use tracing_subscriber::EnvFilter;

fn main() -> ExitCode {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(std::io::stderr)
        .init();

    #[cfg(not(feature = "probe"))]
    let media = media::MediaProtocol::new(media::NoJobs);
    #[cfg(feature = "probe")]
    let media = probe::media();

    let outcome = tauri::Builder::default()
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, media.into_handler())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::reference,
            commands::watch_jobs,
            #[cfg(feature = "probe")]
            probe::probe_jobs,
        ])
        .setup(|app| {
            #[cfg(feature = "probe")]
            probe::allow(app)?;
            window::open(app)?;
            Ok(())
        })
        .run(tauri::generate_context!());
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            tracing::error!(%error, "could not start");
            ExitCode::FAILURE
        }
    }
}
