//! What the interface can ask for. Each command is listed in `command_names.rs`, allowed in
//! `capabilities/main.json` and called from `web/src/api.ts`.
//!
//! They are all `async`, which here means that they run on a thread of their own: they read files,
//! wait for locks and open dialogs, and the window must not stop meanwhile.

pub(crate) mod study;

use std::sync::Arc;

use pt_app::{
    library::{Job, Library, LibraryError, NewJob, NewMedia, Request},
    reference::{self, Reference},
};
use pt_domain::{
    Analysis,
    job::{AnalysisOptions, JobId},
    phenomenon::RULES_VERSION,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State, WebviewWindow, ipc::Response};

use crate::{
    components::ComponentView,
    dialogs,
    error::{CommandError, ErrorCode},
    jobs::JobView,
    library_info::LibraryInfo,
    picked::Picked,
    state::AppState,
};

type App<'a> = State<'a, Arc<AppState>>;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct AppInfo {
    version: String,
    /// Generation of the labeling rules new analyses are made with.
    rules_version: u32,
}

#[tauri::command(async)]
pub(crate) fn app_info(app: AppHandle) -> AppInfo {
    AppInfo {
        version: app.package_info().version.to_string(),
        rules_version: RULES_VERSION,
    }
}

/// The vocabulary of the interface: phenomena, figures and choices, with their texts.
#[tauri::command(async)]
pub(crate) fn reference() -> Reference {
    reference::reference()
}

/// Start hearing about jobs. The list as it stands is the first message, sent as an event like
/// the changes after it: an answer to this call could arrive after a newer change and undo it.
#[tauri::command(async)]
pub(crate) fn watch_jobs(app: App<'_>) {
    app.send_jobs();
}

/// The user chooses a video or audio file. Nothing if they change their mind.
#[tauri::command(async)]
pub(crate) fn choose_media(app: App<'_>, window: WebviewWindow) -> Option<Picked> {
    Some(app.picks.add(dialogs::choose_media(&window)?))
}

/// The user chooses the folder of an analysis made elsewhere.
#[tauri::command(async)]
pub(crate) fn choose_results(app: App<'_>, window: WebviewWindow) -> Option<Picked> {
    let folder = dialogs::choose_folder(&window, "Choose the folder of an analysis")?;
    Some(app.picks.add(folder))
}

/// What to analyze.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "from", rename_all = "snake_case")]
pub(crate) enum MediaChoice {
    /// Something the user picked: `Picked::handle`.
    File {
        handle: String,
    },
    Link {
        url: String,
        audio_only: bool,
    },
}

#[tauri::command(async)]
pub(crate) fn create_job(
    app: App<'_>,
    media: MediaChoice,
    options: AnalysisOptions,
) -> Result<JobView, CommandError> {
    let media = match media {
        MediaChoice::File { handle } => NewMedia::File(picked(&app, &handle)?),
        MediaChoice::Link { url, audio_only } => NewMedia::Link { url, audio_only },
    };
    with_library(&app, |library| {
        library.create(NewJob {
            media,
            options,
            request: Request::default(),
        })
    })
}

/// Adds the analysis of a folder the user picked, which stays where it is.
#[tauri::command(async)]
pub(crate) fn import_results(app: App<'_>, handle: String) -> Result<JobView, CommandError> {
    let folder = picked(&app, &handle)?;
    with_library(&app, |library| library.import(&folder))
}

#[tauri::command(async)]
pub(crate) fn cancel_job(app: App<'_>, id: JobId) -> Result<JobView, CommandError> {
    with_library(&app, |library| library.cancel(&id))
}

#[tauri::command(async)]
pub(crate) fn delete_job(app: App<'_>, id: JobId) -> Result<(), CommandError> {
    Ok(app.library()?.delete(&id)?)
}

/// A new job in the place of one that failed or was cancelled.
#[tauri::command(async)]
pub(crate) fn rerun_job(app: App<'_>, id: JobId) -> Result<JobView, CommandError> {
    with_library(&app, |library| library.rerun(&id, &Request::default()))
}

/// The document of a finished analysis as it is on disk: one made by an earlier version lacks
/// some fields, and the interface knows what that means.
#[tauri::command(async)]
pub(crate) fn analysis(app: App<'_>, id: JobId) -> Result<Response, CommandError> {
    let folder = app.library()?.analysis(&id);
    let folder = folder.ok_or(LibraryError::NotFound)?;
    let json = std::fs::read_to_string(folder.document()).map_err(|error| {
        CommandError::storage("The files of this analysis cannot be read.", &error)
    })?;
    if let Err(error) = serde_json::from_str::<Analysis>(&json) {
        tracing::error!(%id, %error, "not an analysis");
        return Err(LibraryError::NotAnAnalysis.into());
    }
    Ok(Response::new(json))
}

/// Writes the report of a finished analysis next to it, and opens it in the browser.
#[tauri::command(async)]
pub(crate) fn open_report(app: App<'_>, id: JobId) -> Result<(), CommandError> {
    let folder = app.library()?.analysis(&id);
    let report = folder.ok_or(LibraryError::NotFound)?.write_report()?;
    // The scripts read the file: the browser belongs to whoever runs them.
    if cfg!(feature = "probe") {
        return Ok(());
    }
    open::that_detached(report)
        .map_err(|error| CommandError::storage("The report cannot be opened.", &error))
}

/// Which library is open, or why none is.
#[tauri::command(async)]
pub(crate) fn library_info(app: App<'_>) -> LibraryInfo {
    app.library_info()
}

/// The user chooses the folder of another library. Nothing if they change their mind.
#[tauri::command(async)]
pub(crate) fn choose_library(
    app: App<'_>,
    window: WebviewWindow,
) -> Result<Option<LibraryInfo>, CommandError> {
    dialogs::choose_folder(&window, "Choose the folder of your library")
        .map(|folder| app.change_library(Some(folder)))
        .transpose()
}

#[tauri::command(async)]
pub(crate) fn use_usual_library(app: App<'_>) -> Result<LibraryInfo, CommandError> {
    app.change_library(None)
}

#[tauri::command(async)]
pub(crate) fn reopen_library(app: App<'_>) -> LibraryInfo {
    app.reopen_library()
}

/// The tools and models the analyses need. Their changes arrive as events.
#[tauri::command(async)]
pub(crate) fn components(app: App<'_>) -> Vec<ComponentView> {
    app.components.list()
}

#[tauri::command(async)]
pub(crate) fn install_components(app: App<'_>, ids: Vec<String>) -> Result<(), CommandError> {
    app.install(&ids)
}

#[tauri::command(async)]
pub(crate) fn cancel_component(app: App<'_>, id: String) {
    app.components.cancel(&id);
    app.send_components();
}

/// Looks for a later yt-dlp and installs it. The only thing that does: nobody looks unasked.
#[tauri::command(async)]
pub(crate) fn update_yt_dlp(app: App<'_>) -> Result<(), CommandError> {
    app.update_yt_dlp()
}

/// Goes back to the yt-dlp there was before the last update.
#[tauri::command(async)]
pub(crate) fn undo_yt_dlp_update(app: App<'_>) -> Result<(), CommandError> {
    let undone = app.components.undo_yt_dlp_update();
    app.send_components();
    undone.map_err(|error| CommandError::storage("The new version could not be removed.", &error))
}

/// Opens the folder of the log in the file manager.
#[tauri::command(async)]
pub(crate) fn show_logs(app: App<'_>) -> Result<(), CommandError> {
    open::that_detached(app.folders.logs())
        .map_err(|error| CommandError::storage("The folder of the log cannot be opened.", &error))
}

fn picked(app: &AppState, handle: &str) -> Result<std::path::PathBuf, CommandError> {
    app.picks.path(handle).ok_or_else(|| {
        CommandError::new(
            ErrorCode::BadInput,
            "Choose the file again: this one was forgotten.",
        )
    })
}

fn with_library(
    app: &AppState,
    ask: impl FnOnce(&Library) -> Result<Job, LibraryError>,
) -> Result<JobView, CommandError> {
    let library = app.library()?;
    let job = ask(&library)?;
    Ok(JobView::new(&library, job))
}
