//! Requests in, bytes of a file out.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    sync::Arc,
};

use http::{HeaderMap, HeaderValue, Method, Request, Response, StatusCode, header};
use tauri::{Runtime, UriSchemeContext, UriSchemeResponder};

use super::{
    MediaLibrary, Track,
    range::{self, Selection, Span},
};

pub(crate) const SCHEME: &str = "media";

/// The most bytes one response carries.
///
/// The web view reads a response into memory before the page sees it, and a player asks for
/// "everything from here" at each seek, most of which it then throws away. Measured with
/// `probe/media.mjs` on one-hour files: against this, 4 MiB makes a seek about twice as slow, and
/// 256 KiB is faster for the WAV but slower for video.
const MAX_RESPONSE: u64 = 1024 * 1024;

#[derive(Debug, thiserror::Error)]
enum MediaError {
    #[error("there is no such track")]
    NotFound,
    #[error("only GET and HEAD are answered here")]
    MethodNotAllowed,
    #[error("the range starts past the end")]
    Unsatisfiable { size: u64 },
    /// Whoever wants a whole recording reads it in ranges, so that it is never in memory at once.
    #[error("the file is larger than one response: ask for ranges of it")]
    TooLarge,
    #[error("the file could not be read: {0}")]
    Io(#[from] io::Error),
}

impl MediaError {
    fn status(&self) -> StatusCode {
        match self {
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::MethodNotAllowed => StatusCode::METHOD_NOT_ALLOWED,
            Self::Unsatisfiable { .. } => StatusCode::RANGE_NOT_SATISFIABLE,
            Self::TooLarge => StatusCode::BAD_REQUEST,
            Self::Io(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

/// Answers the requests of the `media` scheme.
pub(crate) struct MediaProtocol {
    library: Box<dyn MediaLibrary>,
    max_response: u64,
}

impl MediaProtocol {
    pub(crate) fn new(library: impl MediaLibrary) -> Self {
        Self {
            library: Box::new(library),
            max_response: MAX_RESPONSE,
        }
    }

    #[cfg(feature = "probe")]
    pub(crate) fn with_max_response(self, max_response: u64) -> Self {
        Self {
            max_response,
            ..self
        }
    }

    /// The handler to register for [`SCHEME`]. It is called on the main thread, so the work goes
    /// to the blocking pool.
    pub(crate) fn into_handler<R: Runtime>(
        self,
    ) -> impl Fn(UriSchemeContext<'_, R>, Request<Vec<u8>>, UriSchemeResponder) + Send + Sync + 'static
    {
        let protocol = Arc::new(self);
        move |_, request, responder| {
            let protocol = Arc::clone(&protocol);
            tauri::async_runtime::spawn_blocking(move || {
                responder.respond(protocol.respond(&request));
            });
        }
    }

    fn respond<B>(&self, request: &Request<B>) -> Response<Vec<u8>> {
        let mut response = self.answer(request).unwrap_or_else(|error| {
            if let MediaError::Io(error) = &error {
                tracing::error!(uri = %request.uri(), %error, "media file");
            }
            failure(&error)
        });
        // The page is on another origin (`tauri.localhost`), and reads the waveform with `fetch`.
        // Only the web view can reach this scheme, and it never loads a page that is not ours.
        let headers = response.headers_mut();
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static("*"),
        );
        headers.insert(
            header::ACCESS_CONTROL_EXPOSE_HEADERS,
            HeaderValue::from_static("content-range"),
        );
        tracing::debug!(
            method = %request.method(),
            path = request.uri().path(),
            range = ?range_of(request.headers()),
            status = response.status().as_u16(),
            bytes = response.body().len(),
            "media"
        );
        response
    }

    fn answer<B>(&self, request: &Request<B>) -> Result<Response<Vec<u8>>, MediaError> {
        let head = match *request.method() {
            Method::GET => false,
            Method::HEAD => true,
            _ => return Err(MediaError::MethodNotAllowed),
        };
        let path = self.locate(request.uri().path())?;
        let mut file = File::open(&path).map_err(|error| match error.kind() {
            io::ErrorKind::NotFound => MediaError::NotFound,
            _ => error.into(),
        })?;
        let size = file.metadata()?.len();

        let mut response = Response::new(Vec::new());
        let span = match range::select(range_of(request.headers()), size, self.max_response) {
            Selection::Unsatisfiable => return Err(MediaError::Unsatisfiable { size }),
            Selection::Part(span) => {
                *response.status_mut() = StatusCode::PARTIAL_CONTENT;
                if let Ok(value) = HeaderValue::try_from(span.content_range(size)) {
                    response.headers_mut().insert(header::CONTENT_RANGE, value);
                }
                span
            }
            Selection::Whole if head || size <= self.max_response => Span {
                start: 0,
                len: size,
            },
            Selection::Whole => return Err(MediaError::TooLarge),
        };
        let headers = response.headers_mut();
        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        headers.insert(header::CONTENT_LENGTH, span.len.into());
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static(content_type(&path)),
        );
        if !head {
            *response.body_mut() = read(&mut file, span)?;
        }
        Ok(response)
    }

    /// `/<job id>/<track>`, and nothing else. Neither part has characters a URL escapes.
    fn locate(&self, path: &str) -> Result<PathBuf, MediaError> {
        let (job, track) = path
            .strip_prefix('/')
            .and_then(|path| path.split_once('/'))
            .ok_or(MediaError::NotFound)?;
        let job = job.parse().map_err(|_| MediaError::NotFound)?;
        let track = Track::from_key(track).ok_or(MediaError::NotFound)?;
        self.library.locate(&job, track).ok_or(MediaError::NotFound)
    }
}

fn read(file: &mut File, span: Span) -> io::Result<Vec<u8>> {
    file.seek(SeekFrom::Start(span.start))?;
    let mut bytes = Vec::with_capacity(usize::try_from(span.len).unwrap_or_default());
    // A file that shrank since its size was read gives an error, not a short body.
    if file.take(span.len).read_to_end(&mut bytes)? as u64 == span.len {
        Ok(bytes)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

fn range_of(headers: &HeaderMap) -> Option<&str> {
    headers.get(header::RANGE)?.to_str().ok()
}

fn failure(error: &MediaError) -> Response<Vec<u8>> {
    let mut response = Response::new(error.to_string().into_bytes());
    *response.status_mut() = error.status();
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    if let MediaError::Unsatisfiable { size } = error
        && let Ok(value) = HeaderValue::try_from(format!("bytes */{size}"))
    {
        headers.insert(header::CONTENT_RANGE, value);
    }
    response
}

/// The types a job can hold. Anything else is served as bytes, never as something to run.
fn content_type(path: &Path) -> &'static str {
    let extension = path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(str::to_ascii_lowercase);
    match extension.as_deref() {
        Some("webm") => "video/webm",
        Some("mp4") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("mov") => "video/quicktime",
        Some("avi") => "video/x-msvideo",
        Some("m4v") => "video/x-m4v",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("flac") => "audio/flac",
        Some("ogg" | "opus") => "audio/ogg",
        Some("aac") => "audio/aac",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use pt_domain::job::JobId;
    use tempfile::TempDir;

    use super::*;

    const JOB: &str = "20261010-091503-4be1";
    const CAP: u64 = 100;

    /// One job in a temporary folder. `Original` points at a file that is not there.
    struct OneJob(TempDir);

    impl MediaLibrary for OneJob {
        fn locate(&self, job: &JobId, track: Track) -> Option<PathBuf> {
            if job.as_str() != JOB {
                return None;
            }
            match track {
                Track::Mix => Some(self.0.path().join("long.wav")),
                Track::Dialogue => Some(self.0.path().join("short.wav")),
                Track::Original => Some(self.0.path().join("gone.mp4")),
            }
        }
    }

    fn long() -> Vec<u8> {
        (0..=255).cycle().take(1000).collect()
    }

    fn protocol() -> MediaProtocol {
        let folder = tempfile::tempdir().unwrap();
        std::fs::write(folder.path().join("long.wav"), long()).unwrap();
        std::fs::write(folder.path().join("short.wav"), b"short").unwrap();
        MediaProtocol {
            library: Box::new(OneJob(folder)),
            max_response: CAP,
        }
    }

    fn ask(method: Method, path: &str, range: Option<&str>) -> Response<Vec<u8>> {
        let mut request = Request::builder()
            .method(method)
            .uri(format!("media://localhost{path}"));
        if let Some(range) = range {
            request = request.header(header::RANGE, range);
        }
        protocol().respond(&request.body(()).unwrap())
    }

    fn get(path: &str, range: Option<&str>) -> Response<Vec<u8>> {
        ask(Method::GET, path, range)
    }

    fn header_of(response: &Response<Vec<u8>>, name: header::HeaderName) -> &str {
        response.headers()[name].to_str().unwrap()
    }

    #[test]
    fn a_range_gets_its_bytes_and_says_which_they_are() {
        let response = get(&format!("/{JOB}/mix"), Some("bytes=300-349"));
        assert_eq!(response.status(), StatusCode::PARTIAL_CONTENT);
        assert_eq!(response.body(), &long()[300..350]);
        assert_eq!(
            header_of(&response, header::CONTENT_RANGE),
            "bytes 300-349/1000"
        );
        assert_eq!(header_of(&response, header::CONTENT_LENGTH), "50");
        assert_eq!(header_of(&response, header::CONTENT_TYPE), "audio/wav");
        assert_eq!(header_of(&response, header::ACCEPT_RANGES), "bytes");
    }

    #[test]
    fn an_open_range_is_capped() {
        let response = get(&format!("/{JOB}/mix"), Some("bytes=300-"));
        assert_eq!(response.body(), &long()[300..400]);
        assert_eq!(
            header_of(&response, header::CONTENT_RANGE),
            "bytes 300-399/1000"
        );
    }

    #[test]
    fn a_range_past_the_end_gets_416_and_the_size() {
        let response = get(&format!("/{JOB}/mix"), Some("bytes=1000-"));
        assert_eq!(response.status(), StatusCode::RANGE_NOT_SATISFIABLE);
        assert_eq!(header_of(&response, header::CONTENT_RANGE), "bytes */1000");
    }

    #[test]
    fn without_a_range_only_a_small_file_is_sent_whole() {
        let response = get(&format!("/{JOB}/dialogue"), None);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.body(), b"short");
        assert!(!response.headers().contains_key(header::CONTENT_RANGE));

        let response = get(&format!("/{JOB}/mix"), None);
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    }

    #[test]
    fn head_describes_the_file_without_its_bytes() {
        let response = ask(Method::HEAD, &format!("/{JOB}/mix"), None);
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(header_of(&response, header::CONTENT_LENGTH), "1000");
        assert!(response.body().is_empty());
    }

    #[test]
    fn only_a_known_job_and_track_name_a_file() {
        for path in [
            "",
            "/",
            "/mix",
            "/20261010-091503-4be2/mix",
            "/20261010-091503-4be1/",
            "/20261010-091503-4be1/report",
            "/20261010-091503-4be1/mix/",
            "/20261010-091503-4be1/original",
            "/../20261010-091503-4be1/mix",
            "/20261010-091503-4be1/..%2Fjob.json",
            "/C:/Windows/win.ini",
        ] {
            assert_eq!(get(path, None).status(), StatusCode::NOT_FOUND, "{path}");
        }
    }

    #[test]
    fn it_only_reads() {
        let response = ask(Method::POST, &format!("/{JOB}/mix"), None);
        assert_eq!(response.status(), StatusCode::METHOD_NOT_ALLOWED);
    }

    #[test]
    fn the_type_comes_from_a_closed_table() {
        for (name, expected) in [
            ("a.MP4", "video/mp4"),
            ("a.opus", "audio/ogg"),
            ("a.html", "application/octet-stream"),
            ("a", "application/octet-stream"),
        ] {
            assert_eq!(content_type(Path::new(name)), expected);
        }
    }
}
