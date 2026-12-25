//! The dialogs of the system: where the user chooses files and folders, and the one that appears
//! when there is no window to say something in.

use std::path::PathBuf;

use pt_app::library::media_extensions;
use rfd::{FileDialog, MessageDialog, MessageLevel};
use tauri::WebviewWindow;

/// `None` when the user changes their mind. They block, so they are not for the main thread.
pub(crate) fn choose_media(window: &WebviewWindow) -> Option<PathBuf> {
    #[cfg(feature = "probe")]
    if let Some(path) = crate::probe::choice() {
        return Some(path);
    }
    let extensions: Vec<&str> = media_extensions().collect();
    FileDialog::new()
        .set_parent(window)
        .set_title("Choose a video or audio file")
        .add_filter("Video and audio", &extensions)
        .pick_file()
}

pub(crate) fn choose_folder(window: &WebviewWindow, title: &str) -> Option<PathBuf> {
    #[cfg(feature = "probe")]
    if let Some(path) = crate::probe::choice() {
        return Some(path);
    }
    FileDialog::new()
        .set_parent(window)
        .set_title(title)
        .pick_folder()
}

/// Without this, whoever starts the application would see nothing happen.
pub(crate) fn no_window() {
    // Tauri has already said that WebView2 is missing, and where to get it.
    if cfg!(all(windows, not(debug_assertions))) && tauri::webview_version().is_err() {
        return;
    }
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title("PhonoTrainer cannot open its window")
        .set_description("The log of PhonoTrainer says why.")
        .show();
}
