//! The one window, which shows the interface and nothing else.

use std::sync::Arc;

use tauri::{
    App, AppHandle, DragDropEvent, Manager, Runtime, Url, WebviewWindowBuilder, WindowEvent,
    webview::{NewWindowResponse, PermissionKind, PermissionResponse},
};

use crate::{
    events::{Announcement, DropMessage},
    state::AppState,
};

/// Open the window the configuration describes, kept to the interface's own pages.
pub(crate) fn open<R: Runtime>(app: &App<R>, state: &Arc<AppState>) -> tauri::Result<()> {
    let config = app.config();
    let dev_url = config.build.dev_url.clone().filter(|_| tauri::is_dev());
    for window in &config.app.windows {
        let dev_url = dev_url.clone();
        let window = WebviewWindowBuilder::from_config(app, window)?;
        // Tauri makes the folder of the web view among the data of the user, even if it is not used.
        #[cfg(feature = "probe")]
        let window = window.data_directory(state.folders.web_view());
        let window = window
            .on_navigation(move |url| is_ours(url, dev_url.as_ref()))
            .on_new_window(|url, _| {
                open_in_browser(&url);
                NewWindowResponse::Deny
            })
            .on_permission_request(|_, kind| answer_to(&kind))
            .build()?;
        let state = Arc::clone(state);
        window.on_window_event(move |event| {
            if let WindowEvent::DragDrop(event) = event {
                dropped(&state, event);
            }
        });
    }
    Ok(())
}

/// Shows the window that is already open to whoever started the application again.
pub(crate) fn bring_back<R: Runtime>(app: &AppHandle<R>) {
    // There is none yet when the two starts are almost at once: it is about to appear.
    for window in app.webview_windows().values() {
        let shown = window
            .unminimize()
            .and_then(|()| window.show())
            .and_then(|()| window.set_focus());
        if let Err(error) = shown {
            tracing::warn!(%error, "the window could not be brought to the front");
        }
    }
}

/// Tells the page about files over the window. It never learns their paths.
pub(crate) fn dropped(state: &AppState, event: &DragDropEvent) {
    let message = match event {
        DragDropEvent::Enter { .. } | DragDropEvent::Over { .. } => DropMessage::Over,
        DragDropEvent::Drop { paths, .. } => DropMessage::Dropped {
            items: paths.iter().map(|p| state.picks.add(p.clone())).collect(),
        },
        _ => DropMessage::Left,
    };
    state.announce(Announcement::Drop(message));
}

/// Whether a page belongs to the interface. Nothing else is ever loaded in the window: a page
/// from elsewhere would have the window, though not the commands.
fn is_ours(url: &Url, dev_url: Option<&Url>) -> bool {
    match url.scheme() {
        "tauri" => true,
        "http" | "https" if url.host_str() == Some("tauri.localhost") => true,
        _ => dev_url.is_some_and(|dev| dev.origin() == url.origin()),
    }
}

/// What the page may use. It is always the interface ([`is_ours`]), and it opens the microphone
/// only when the learner presses Record. The question of the web view is not shown because it
/// would ask on behalf of an address nobody knows, and a "Block" there could not be undone. The
/// system still has the last word on the microphone.
fn answer_to(kind: &PermissionKind) -> PermissionResponse {
    match kind {
        PermissionKind::Microphone => PermissionResponse::Allow,
        _ => PermissionResponse::Deny,
    }
}

/// The interface links to its sources with `target="_blank"`: those belong in the browser.
fn open_in_browser(url: &Url) {
    if !is_web_page(url) {
        tracing::warn!(%url, "refused to open a link");
        return;
    }
    if let Err(error) = open::that_detached(url.as_str()) {
        tracing::error!(%url, %error, "could not open the browser");
    }
}

/// `open` also starts programs and files, so only what a browser would open gets that far.
fn is_web_page(url: &Url) -> bool {
    url.scheme() == "https" && url.host().is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(text: &str) -> Url {
        text.parse().unwrap()
    }

    #[test]
    fn the_window_stays_on_the_interface() {
        assert!(is_ours(&url("http://tauri.localhost/learn"), None));
        assert!(is_ours(&url("tauri://localhost/"), None));
        for elsewhere in [
            "https://example.com/",
            "http://tauri.localhost.example.com/",
            "http://localhost:5173/",
            "file:///C:/Windows/win.ini",
            "data:text/html,hello",
            "http://media.localhost/",
        ] {
            assert!(!is_ours(&url(elsewhere), None), "{elsewhere}");
        }
    }

    #[test]
    fn in_development_the_vite_server_is_the_interface() {
        let dev = url("http://localhost:5173/");
        assert!(is_ours(&url("http://localhost:5173/learn"), Some(&dev)));
        assert!(!is_ours(&url("http://localhost:8000/"), Some(&dev)));
    }

    #[test]
    fn only_web_pages_go_to_the_browser() {
        assert!(is_web_page(&url("https://doi.org/10.1000/182")));
        for other in [
            "http://tauri.localhost/api/jobs/x/report",
            "file:///C:/Windows/System32/calc.exe",
            "ms-settings:privacy",
            "javascript:alert(1)",
        ] {
            assert!(!is_web_page(&url(other)), "{other}");
        }
    }
}
