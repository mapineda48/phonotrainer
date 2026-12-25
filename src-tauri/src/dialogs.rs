//! The dialogs of the system where the user chooses files and folders.

use std::path::PathBuf;

use pt_app::library::media_extensions;
use rfd::FileDialog;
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
