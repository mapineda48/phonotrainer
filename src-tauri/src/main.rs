//! The desktop application: a window over `pt-app`.

// A release has no console window. A debug build keeps it for the log.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

#[cfg(test)]
mod command_names;
mod commands;
mod components;
mod dialogs;
mod error;
mod events;
mod jobs;
mod library_info;
mod log;
mod media;
mod picked;
#[cfg(feature = "probe")]
mod probe;
mod settings;
mod state;
#[cfg(test)]
mod typescript;
mod window;

use std::{
    process::ExitCode,
    sync::{Arc, OnceLock},
};

use pt_assets::Store;
use tauri::{Emitter, Manager, RunEvent};

use crate::{settings::Folders, state::AppState};

fn main() -> ExitCode {
    #[cfg(not(feature = "probe"))]
    let context = tauri::generate_context!();
    #[cfg(feature = "probe")]
    let context = probe::apart(tauri::generate_context!());
    // Where Tauri puts the profile of the web view.
    #[cfg(not(feature = "probe"))]
    let data = dirs::data_local_dir().map(|folder| folder.join(&context.config().identifier));
    #[cfg(feature = "probe")]
    let data = probe::data();
    let Some(data) = data else {
        return ExitCode::FAILURE;
    };
    let folders = Folders::new(data);
    log::start(&folders.logs());

    let store = Store::new(folders.components());
    #[cfg(not(feature = "probe"))]
    let equipment = Arc::new(pt_engines::Installed::new(store.clone()));
    #[cfg(feature = "probe")]
    let equipment = probe::equipment(store.clone());
    // Filled once it is known that there is no other PhonoTrainer. Of two that start almost at once,
    // the one that ends must not have opened the library.
    let state = Arc::new(OnceLock::<Arc<AppState>>::new());

    #[cfg(not(feature = "probe"))]
    let media = media::MediaProtocol::new(Arc::clone(&state));
    #[cfg(feature = "probe")]
    let media = probe::media(Arc::clone(&state));

    let closing = Arc::clone(&state);
    let application = tauri::Builder::default()
        // In a second PhonoTrainer it ends the process, before `setup`.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            window::bring_back(app);
        }))
        .register_asynchronous_uri_scheme_protocol(media::SCHEME, media.into_handler())
        .invoke_handler(tauri::generate_handler![
            commands::app_info,
            commands::reference,
            commands::watch_jobs,
            commands::choose_media,
            commands::choose_results,
            commands::create_job,
            commands::import_results,
            commands::cancel_job,
            commands::delete_job,
            commands::rerun_job,
            commands::analysis,
            commands::open_report,
            commands::study::corpus_stats,
            commands::study::corpus_analyses,
            commands::study::corpus_reduction,
            commands::study::corpus_occurrences,
            commands::study::corpus_variants,
            commands::study::review,
            commands::study::review_sample,
            commands::study::save_review,
            commands::study::contour,
            commands::study::compare_take,
            commands::library_info,
            commands::choose_library,
            commands::use_usual_library,
            commands::reopen_library,
            commands::components,
            commands::install_components,
            commands::cancel_component,
            commands::update_yt_dlp,
            commands::undo_yt_dlp_update,
            commands::show_logs,
            #[cfg(feature = "probe")]
            probe::probe_drop,
        ])
        .setup(move |app| {
            #[cfg(feature = "probe")]
            probe::allow(app)?;
            let opened = Arc::new(AppState::new(folders, store, equipment));
            let state = state.get_or_init(|| opened);
            app.manage(Arc::clone(state));
            let handle = app.handle().clone();
            state.start(Box::new(move |news| {
                if let Err(error) = handle.emit(news.event(), &news) {
                    tracing::error!(%error, "the interface did not hear about a change");
                }
            }));
            // An error returned from here would be a panic that nobody sees.
            if let Err(error) = window::open(app, state) {
                tracing::error!(%error, "there is no window");
                dialogs::no_window();
                app.handle().exit(1);
            }
            Ok(())
        })
        .build(context);
    let application = match application {
        Ok(application) => application,
        Err(error) => {
            tracing::error!(%error, "could not start");
            return ExitCode::FAILURE;
        }
    };
    let code = application.run_return(move |_, event| {
        if matches!(event, RunEvent::Exit)
            && let Some(state) = closing.get()
        {
            state.close();
        }
    });
    u8::try_from(code).map_or(ExitCode::FAILURE, ExitCode::from)
}
