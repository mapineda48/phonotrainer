//! What the interface can ask for. Each command is listed in `command_names.rs`, allowed in
//! `capabilities/main.json` and called from `web/src/api.ts`.

use pt_app::reference::{self, Reference};
use pt_domain::phenomenon::RULES_VERSION;
use serde::Serialize;
use tauri::{AppHandle, Runtime, Webview};

use crate::{
    error::CommandError,
    events::{self, JobsMessage},
};

/// A part of the application this build has. The interface offers what is listed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub(crate) enum Capability {
    /// The `media` protocol.
    Media,
    /// `watch_jobs` and its events.
    Jobs,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct AppInfo {
    version: String,
    /// Generation of the labeling rules new analyses are made with.
    rules_version: u32,
    capabilities: Vec<Capability>,
}

#[tauri::command]
pub(crate) fn app_info<R: Runtime>(app: AppHandle<R>) -> Result<AppInfo, CommandError> {
    Ok(AppInfo {
        version: app.package_info().version.to_string(),
        rules_version: RULES_VERSION,
        capabilities: vec![Capability::Media, Capability::Jobs],
    })
}

/// The vocabulary of the interface: phenomena, figures and choices, with their texts.
#[tauri::command(async)]
pub(crate) fn reference() -> Reference {
    reference::reference()
}

/// Start hearing about jobs. The list as it stands is the first message, sent as an event like
/// the changes after it: an answer to this call could arrive after a newer change and undo it.
#[tauri::command]
pub(crate) fn watch_jobs<R: Runtime>(webview: Webview<R>) -> Result<(), CommandError> {
    // `pt-app` does not queue jobs yet.
    let jobs: Vec<()> = Vec::new();
    events::send_jobs(&webview, &JobsMessage::Snapshot { jobs })?;
    Ok(())
}
