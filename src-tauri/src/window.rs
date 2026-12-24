//! The one window, which shows the interface and nothing else.

use tauri::{App, Runtime, Url, WebviewWindowBuilder, webview::NewWindowResponse};

/// Open the window the configuration describes, kept to the interface's own pages.
pub(crate) fn open<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    let config = app.config();
    let dev_url = config.build.dev_url.clone().filter(|_| tauri::is_dev());
    for window in &config.app.windows {
        let dev_url = dev_url.clone();
        WebviewWindowBuilder::from_config(app, window)?
            .on_navigation(move |url| is_ours(url, dev_url.as_ref()))
            .on_new_window(|url, _| {
                open_in_browser(&url);
                NewWindowResponse::Deny
            })
            .build()?;
    }
    Ok(())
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
