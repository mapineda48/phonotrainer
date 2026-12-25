//! Downloading over HTTPS: resumed, verified and cancellable at any moment.

use std::{
    fs::{self, File},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel},
    },
    thread,
    time::{Duration, Instant},
};

use pt_domain::ports::Monitor;
use sha2::{Digest, Sha256};
use ureq::{
    Agent, Error as HttpError,
    http::{HeaderMap, header},
    tls::{RootCerts, TlsConfig, TlsProvider},
};

use crate::error::{AssetError, checkpoint};

/// Says nothing about the user, the computer or the application.
const USER_AGENT: &str = "asset-fetcher";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(20);
/// Silence after which a connection counts as cut.
const STALL_TIMEOUT: Duration = Duration::from_secs(30);
const CANCEL_POLL: Duration = Duration::from_millis(100);
const CHUNK_BYTES: usize = 128 * 1024;
/// Failures in a row, without a new byte in between, after which the download is given up.
const ATTEMPTS: u32 = 5;
const FIRST_PAUSE: Duration = Duration::from_secs(1);

/// The exact file wanted.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Remote<'a> {
    pub(crate) url: &'a str,
    pub(crate) sha256: &'a str,
    pub(crate) size: Size,
}

#[derive(Clone, Copy, Debug)]
pub(crate) enum Size {
    Exactly(u64),
    AtMost(u64),
}

impl Size {
    fn most(self) -> u64 {
        match self {
            Self::Exactly(size) | Self::AtMost(size) => size,
        }
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Fetcher {
    agent: Agent,
    first_pause: Duration,
}

/// Whether trying again could help.
enum Failure {
    Passing(AssetError),
    Final(AssetError),
}

impl From<AssetError> for Failure {
    fn from(error: AssetError) -> Self {
        Self::Final(error)
    }
}

impl Fetcher {
    pub(crate) fn new() -> Self {
        Self::with(true, FIRST_PAUSE)
    }

    /// Speaks plain HTTP, to a server inside a test.
    #[cfg(test)]
    pub(crate) fn for_tests() -> Self {
        Self::with(false, Duration::from_millis(1))
    }

    fn with(https_only: bool, first_pause: Duration) -> Self {
        let tls = TlsConfig::builder()
            .provider(TlsProvider::Rustls)
            .unversioned_rustls_crypto_provider(Arc::new(
                rustls::crypto::aws_lc_rs::default_provider(),
            ))
            // The certificates the system trusts, those of a company's proxy included.
            .root_certs(RootCerts::PlatformVerifier)
            .build();
        let agent = Agent::config_builder()
            // It holds for every redirection too.
            .https_only(https_only)
            .tls_config(tls)
            .user_agent(USER_AGENT)
            .accept_encoding("identity")
            .http_status_as_error(false)
            .max_redirects_will_error(false)
            .timeout_resolve(Some(CONNECT_TIMEOUT))
            .timeout_connect(Some(CONNECT_TIMEOUT))
            .timeout_recv_response(Some(STALL_TIMEOUT))
            .timeout_per_read(Some(STALL_TIMEOUT))
            .build()
            .new_agent();
        Self { agent, first_pause }
    }

    /// Leaves in `path` the complete file, verified. What `path` holds from an earlier attempt is
    /// continued, and it stays there when this one fails.
    pub(crate) fn fetch(
        &self,
        remote: &Remote<'_>,
        path: &Path,
        monitor: &dyn Monitor,
    ) -> Result<(), AssetError> {
        let mut partial = Partial::open(path, remote.size.most(), monitor)?;
        let mut failures = 0;
        let mut best = partial.length;
        loop {
            let all_bytes = matches!(remote.size, Size::Exactly(size) if size == partial.length);
            // Without an exact size, only the hash tells that an earlier run had finished.
            if !all_bytes && partial.hash() != remote.sha256 {
                match self.attempt(remote, &mut partial, monitor) {
                    Ok(()) => {}
                    Err(Failure::Final(error)) => return Err(error),
                    Err(Failure::Passing(error)) => {
                        if partial.length > best {
                            best = partial.length;
                            failures = 0;
                        }
                        failures += 1;
                        if failures == ATTEMPTS {
                            return Err(error);
                        }
                        tracing::debug!(%error, received = partial.length, "trying again");
                        pause(self.first_pause * 2_u32.pow(failures - 1), monitor)?;
                        continue;
                    }
                }
            }
            let actual = partial.hash();
            if actual == remote.sha256 {
                return partial.finish();
            }
            if !partial.inherited {
                partial.discard();
                return Err(AssetError::WrongHash {
                    url: remote.url.to_owned(),
                    expected: remote.sha256.to_owned(),
                    actual,
                });
            }
            // What an earlier run left may be damaged (a crash, a disk that filled up).
            partial.restart()?;
            best = 0;
        }
    }

    /// One request for whatever is missing.
    fn attempt(
        &self,
        remote: &Remote<'_>,
        partial: &mut Partial,
        monitor: &dyn Monitor,
    ) -> Result<(), Failure> {
        let url = remote.url;
        let mut response = self
            .get(url, partial.length, true, monitor)
            .map_err(connection_failure)?;
        match response.status {
            200 => partial.restart()?,
            206 if response.start == Some(partial.length) => {}
            // It cannot continue from where this stopped.
            206 | 416 if partial.length > 0 => {
                partial.restart()?;
                return Err(Failure::Passing(AssetError::Refused {
                    url: url.to_owned(),
                    status: response.status,
                }));
            }
            status => {
                let error = AssetError::Refused {
                    url: url.to_owned(),
                    status,
                };
                return Err(match status {
                    408 | 429 | 500..=599 => Failure::Passing(error),
                    _ => Failure::Final(error),
                });
            }
        }

        let wrong_size = |actual| {
            Failure::Final(AssetError::WrongSize {
                url: url.to_owned(),
                expected: remote.size.most(),
                actual,
            })
        };
        let total = match (remote.size, response.total) {
            (Size::Exactly(size), Some(total)) if total != size => return Err(wrong_size(total)),
            (Size::AtMost(most), Some(total)) if total > most => return Err(wrong_size(total)),
            (Size::Exactly(size), _) => Some(size),
            (Size::AtMost(_), total) => total,
        };
        loop {
            report(partial.length, total, monitor);
            let Some(chunk) = response.next(monitor).map_err(connection_failure)? else {
                break;
            };
            let length = partial.length + chunk.len() as u64;
            if length > remote.size.most() {
                return Err(wrong_size(length));
            }
            partial.append(&chunk)?;
        }
        if total.is_some_and(|total| partial.length < total) {
            return Err(Failure::Passing(AssetError::Connection {
                url: url.to_owned(),
                source: "the answer ended too early".into(),
            }));
        }
        Ok(())
    }

    /// A short file, which nothing says beforehand what it holds.
    pub(crate) fn small(
        &self,
        url: &str,
        most: usize,
        monitor: &dyn Monitor,
    ) -> Result<Vec<u8>, AssetError> {
        let mut response = self.get(url, 0, true, monitor)?;
        if response.status != 200 {
            return Err(AssetError::Refused {
                url: url.to_owned(),
                status: response.status,
            });
        }
        let mut body = Vec::new();
        while let Some(chunk) = response.next(monitor)? {
            body.extend_from_slice(&chunk);
            if body.len() > most {
                return Err(AssetError::WrongSize {
                    url: url.to_owned(),
                    expected: most as u64,
                    actual: body.len() as u64,
                });
            }
        }
        Ok(body)
    }

    /// Where `url` redirects to, without going there.
    pub(crate) fn redirection(
        &self,
        url: &str,
        monitor: &dyn Monitor,
    ) -> Result<String, AssetError> {
        let response = self.get(url, 0, false, monitor)?;
        response.location.ok_or_else(|| AssetError::Refused {
            url: url.to_owned(),
            status: response.status,
        })
    }

    /// Sends the request on a thread of its own, because nothing can interrupt a read that waits
    /// for the network. An abandoned thread ends with its next read, or when that times out.
    fn get(
        &self,
        url: &str,
        offset: u64,
        follow: bool,
        monitor: &dyn Monitor,
    ) -> Result<Response, AssetError> {
        let (sender, pieces) = sync_channel(4);
        let agent = self.agent.clone();
        let address = url.to_owned();
        thread::Builder::new()
            .name("asset-download".to_owned())
            .spawn(move || {
                if let Err(error) = transfer(&agent, &address, offset, follow, &sender) {
                    // Nobody is listening any more after a cancellation.
                    let _ = sender.send(Err(error));
                }
            })
            .map_err(|error| connection(url, error))?;
        let mut response = Response {
            url: url.to_owned(),
            pieces,
            status: 0,
            start: None,
            total: None,
            location: None,
        };
        match response.receive(monitor)? {
            Some(Piece::Head(head)) => {
                (response.status, response.start, response.total) =
                    (head.status, head.start, head.total);
                response.location = head.location;
                Ok(response)
            }
            _ => Err(connection(url, "there was no answer")),
        }
    }
}

enum Piece {
    Head(Head),
    Body(Vec<u8>),
}

struct Head {
    status: u16,
    /// The first byte the answer holds, when it is a part of the file.
    start: Option<u64>,
    /// Bytes of the whole file.
    total: Option<u64>,
    location: Option<String>,
}

struct Response {
    url: String,
    pieces: Receiver<Result<Piece, HttpError>>,
    status: u16,
    start: Option<u64>,
    total: Option<u64>,
    location: Option<String>,
}

impl Response {
    /// The next bytes, `None` at the end.
    fn next(&mut self, monitor: &dyn Monitor) -> Result<Option<Vec<u8>>, AssetError> {
        Ok(match self.receive(monitor)? {
            Some(Piece::Body(chunk)) => Some(chunk),
            _ => None,
        })
    }

    fn receive(&self, monitor: &dyn Monitor) -> Result<Option<Piece>, AssetError> {
        loop {
            checkpoint(monitor)?;
            match self.pieces.recv_timeout(CANCEL_POLL) {
                Ok(Ok(piece)) => return Ok(Some(piece)),
                Ok(Err(error)) => return Err(connection(&self.url, error)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
            }
        }
    }
}

fn transfer(
    agent: &Agent,
    url: &str,
    offset: u64,
    follow: bool,
    sender: &SyncSender<Result<Piece, HttpError>>,
) -> Result<(), HttpError> {
    let mut request = agent.get(url);
    if offset > 0 {
        request = request.header(header::RANGE, format!("bytes={offset}-"));
    }
    let response = if follow {
        request.call()?
    } else {
        request.config().max_redirects(0).build().call()?
    };
    let head = head(response.status().as_u16(), response.headers());
    if sender.send(Ok(Piece::Head(head))).is_err() {
        return Ok(());
    }
    let mut body = response.into_body().into_reader();
    loop {
        let mut chunk = vec![0; CHUNK_BYTES];
        let read = body.read(&mut chunk).map_err(HttpError::from)?;
        chunk.truncate(read);
        if read == 0 || sender.send(Ok(Piece::Body(chunk))).is_err() {
            return Ok(());
        }
    }
}

fn head(status: u16, headers: &HeaderMap) -> Head {
    let text = |name| headers.get(name).and_then(|value| value.to_str().ok());
    // `bytes 100-199/200`
    let range = text(header::CONTENT_RANGE)
        .and_then(|value| value.strip_prefix("bytes ")?.split_once('/'))
        .and_then(|(span, total)| {
            Some((span.split_once('-')?.0.parse().ok()?, total.parse().ok()))
        });
    let (start, total) = match range {
        Some((start, total)) => (Some(start), total),
        None => (
            None,
            text(header::CONTENT_LENGTH).and_then(|value| value.parse().ok()),
        ),
    };
    Head {
        status,
        start,
        total,
        location: text(header::LOCATION).map(str::to_owned),
    }
}

fn connection(
    url: &str,
    source: impl Into<Box<dyn std::error::Error + Send + Sync>>,
) -> AssetError {
    AssetError::Connection {
        url: url.to_owned(),
        source: source.into(),
    }
}

fn connection_failure(error: AssetError) -> Failure {
    let lasting = match &error {
        AssetError::Connection { source, .. } => matches!(
            source.downcast_ref::<HttpError>(),
            Some(
                HttpError::RequireHttpsOnly(_)
                    | HttpError::BadUri(_)
                    | HttpError::TooManyRedirects
                    | HttpError::Rustls(_)
            )
        ),
        _ => true,
    };
    if lasting {
        Failure::Final(error)
    } else {
        Failure::Passing(error)
    }
}

fn report(received: u64, total: Option<u64>, monitor: &dyn Monitor) {
    if let Some(total) = total.filter(|total| *total > 0) {
        monitor.progress((received as f64 / total as f64).min(1.0) as f32);
    }
}

fn pause(length: Duration, monitor: &dyn Monitor) -> Result<(), AssetError> {
    let end = Instant::now() + length;
    loop {
        checkpoint(monitor)?;
        let left = end.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(());
        }
        thread::sleep(left.min(CANCEL_POLL));
    }
}

/// A file being downloaded, and the hash of what it holds so far.
struct Partial {
    path: PathBuf,
    file: File,
    hasher: Sha256,
    length: u64,
    /// Some of it comes from an earlier run.
    inherited: bool,
}

impl Partial {
    fn open(path: &Path, most: u64, monitor: &dyn Monitor) -> Result<Self, AssetError> {
        let failed = |error| AssetError::file(path, error);
        let file = File::options()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
            .map_err(failed)?;
        let mut partial = Self {
            path: path.to_owned(),
            file,
            hasher: Sha256::new(),
            length: 0,
            inherited: false,
        };
        let mut buffer = vec![0; CHUNK_BYTES];
        loop {
            checkpoint(monitor)?;
            let read = partial.file.read(&mut buffer).map_err(failed)?;
            if read == 0 {
                break;
            }
            partial.hasher.update(&buffer[..read]);
            partial.length += read as u64;
        }
        partial.inherited = partial.length > 0;
        if partial.length > most {
            partial.restart()?;
        }
        Ok(partial)
    }

    fn append(&mut self, chunk: &[u8]) -> Result<(), AssetError> {
        write_all(&mut self.file, chunk, &self.path)?;
        self.hasher.update(chunk);
        self.length += chunk.len() as u64;
        Ok(())
    }

    fn restart(&mut self) -> Result<(), AssetError> {
        self.file
            .set_len(0)
            .and_then(|()| self.file.seek(SeekFrom::Start(0)))
            .map_err(|error| AssetError::file(&self.path, error))?;
        self.hasher = Sha256::new();
        self.length = 0;
        self.inherited = false;
        Ok(())
    }

    fn hash(&self) -> String {
        hex(&self.hasher.clone().finalize())
    }

    fn finish(self) -> Result<(), AssetError> {
        self.file
            .sync_all()
            .map_err(|error| AssetError::file(&self.path, error))
    }

    fn discard(self) {
        drop(self.file);
        if let Err(error) = fs::remove_file(&self.path) {
            tracing::warn!(%error, path = %self.path.display(), "cannot delete a bad download");
        }
    }
}

fn write_all(target: &mut impl Write, bytes: &[u8], path: &Path) -> Result<(), AssetError> {
    target
        .write_all(bytes)
        .map_err(|error| AssetError::file(path, error))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use std::{
        io,
        sync::{
            Mutex,
            atomic::{AtomicUsize, Ordering},
        },
    };

    use pt_domain::ports::Unmonitored;
    use tempfile::TempDir;

    use super::*;
    use crate::test_server::{Reply, Server, content, sha256};

    struct Case {
        folder: TempDir,
        content: Vec<u8>,
        sha256: String,
        server: Server,
    }

    impl Case {
        fn new(
            answer: impl Fn(&[u8], &crate::test_server::Request, usize) -> Reply + Send + Sync + 'static,
        ) -> Self {
            let content = content();
            let served = content.clone();
            Self {
                folder: tempfile::tempdir().unwrap(),
                sha256: sha256(&content),
                content,
                server: Server::start(move |request, before| answer(&served, request, before)),
            }
        }

        fn path(&self) -> PathBuf {
            self.folder.path().join("file.part")
        }

        fn fetch_with(&self, size: Size, monitor: &dyn Monitor) -> Result<(), AssetError> {
            let url = self.server.url("file");
            let remote = Remote {
                url: &url,
                sha256: &self.sha256,
                size,
            };
            Fetcher::for_tests().fetch(&remote, &self.path(), monitor)
        }

        fn fetch(&self) -> Result<(), AssetError> {
            self.fetch_with(Size::Exactly(self.content.len() as u64), &Unmonitored)
        }

        /// What each request asked to start from.
        fn starts(&self) -> Vec<Option<usize>> {
            self.server.requests().iter().map(|r| r.from).collect()
        }

        fn assert_complete(&self) {
            assert!(fs::read(self.path()).unwrap() == self.content);
        }
    }

    #[derive(Default)]
    struct Watcher {
        fractions: Mutex<Vec<f32>>,
        /// Cancels after being asked this many times; 0 never does.
        patience: usize,
        asked: AtomicUsize,
    }

    impl Monitor for Watcher {
        fn progress(&self, fraction: f32) {
            self.fractions.lock().unwrap().push(fraction);
        }

        fn is_cancelled(&self) -> bool {
            let asked = self.asked.fetch_add(1, Ordering::Relaxed);
            self.patience > 0 && asked >= self.patience
        }
    }

    #[test]
    fn a_file_arrives_whole_and_the_request_says_nothing_about_the_user() {
        let case = Case::new(|content, request, _| Reply::file(content, request));
        let watcher = Watcher::default();
        case.fetch_with(Size::Exactly(case.content.len() as u64), &watcher)
            .unwrap();
        case.assert_complete();
        let fractions = watcher.fractions.into_inner().unwrap();
        assert!(fractions.is_sorted() && fractions.first() == Some(&0.0));
        assert_eq!(fractions.last(), Some(&1.0));

        let mut headers = case.server.requests()[0].headers.clone();
        headers.retain(|header| !header.to_lowercase().starts_with("host:"));
        headers.sort();
        let headers: Vec<_> = headers.iter().map(|header| header.to_lowercase()).collect();
        assert_eq!(
            headers,
            [
                "accept-encoding: identity",
                "accept: */*",
                "user-agent: asset-fetcher"
            ]
        );
    }

    #[test]
    fn what_an_earlier_run_left_is_continued() {
        let case = Case::new(|content, request, _| Reply::file(content, request));
        fs::write(case.path(), &case.content[..250_000]).unwrap();
        case.fetch().unwrap();
        case.assert_complete();
        assert_eq!(case.starts(), [Some(250_000)]);

        // Complete but never moved to its place: there is nothing to ask for.
        case.fetch().unwrap();
        case.fetch_with(Size::AtMost(1_000_000), &Unmonitored)
            .unwrap();
        assert_eq!(case.starts().len(), 1);
    }

    #[test]
    fn a_cut_connection_is_continued() {
        let case = Case::new(|content, request, before| {
            let reply = Reply::file(content, request);
            if before < 8 {
                reply.cut_after(60_000)
            } else {
                reply
            }
        });
        // More cuts than failures in a row are allowed, but each one brought something.
        case.fetch().unwrap();
        case.assert_complete();
        let starts = case.starts();
        assert_eq!(starts.len(), 9);
        assert_eq!((starts[0], starts[1]), (None, Some(60_000)));
    }

    #[test]
    fn a_connection_that_never_gets_further_is_given_up() {
        let case = Case::new(|content, _, _| Reply::whole(content).cut_after(100_000));
        assert!(matches!(case.fetch(), Err(AssetError::Connection { .. })));
        // The first one advanced, so it does not count.
        assert_eq!(case.starts().len(), 1 + ATTEMPTS as usize - 1);
        assert_eq!(fs::metadata(case.path()).unwrap().len(), 100_000);
    }

    #[test]
    fn a_truncated_answer_without_a_length_is_noticed() {
        let case = Case::new(|content, request, before| {
            let reply = Reply::file(content, request);
            if before == 0 {
                reply.without_length().cut_after(1000)
            } else {
                reply
            }
        });
        case.fetch().unwrap();
        case.assert_complete();
        assert_eq!(case.starts(), [None, Some(1000)]);
    }

    #[test]
    fn a_server_that_cannot_continue_starts_again() {
        let ignores_ranges = Case::new(|content, _, _| Reply::whole(content));
        fs::write(ignores_ranges.path(), &ignores_ranges.content[..1000]).unwrap();
        ignores_ranges.fetch().unwrap();
        ignores_ranges.assert_complete();

        let refuses_ranges = Case::new(|content, request, _| match request.from {
            Some(_) => Reply::status(416),
            None => Reply::whole(content),
        });
        fs::write(refuses_ranges.path(), &refuses_ranges.content[..1000]).unwrap();
        refuses_ranges.fetch().unwrap();
        refuses_ranges.assert_complete();
        assert_eq!(refuses_ranges.starts(), [Some(1000), None]);
    }

    #[test]
    fn a_corrupted_file_is_refused_and_deleted() {
        let case = Case::new(|content, request, _| {
            let mut reply = Reply::file(content, request);
            reply.body[300_000] ^= 1;
            reply
        });
        let error = case.fetch().unwrap_err();
        assert!(
            matches!(&error, AssetError::WrongHash { expected, .. } if *expected == case.sha256),
            "{error:?}"
        );
        assert_eq!(case.starts().len(), 1);
        assert!(!case.path().exists());
    }

    #[test]
    fn a_damaged_start_is_downloaded_again() {
        let case = Case::new(|content, request, _| Reply::file(content, request));
        fs::write(case.path(), vec![0; 250_000]).unwrap();
        case.fetch().unwrap();
        case.assert_complete();
        assert_eq!(case.starts(), [Some(250_000), None]);

        // Longer than the file could be.
        fs::write(case.path(), vec![0; 700_000]).unwrap();
        case.fetch().unwrap();
        case.assert_complete();
    }

    #[test]
    fn another_size_is_refused_before_downloading_it() {
        let case = Case::new(|content, _, _| Reply::whole(&content[..599_999]));
        assert!(matches!(
            case.fetch(),
            Err(AssetError::WrongSize {
                expected: 600_000,
                actual: 599_999,
                ..
            })
        ));
        assert_eq!(fs::metadata(case.path()).unwrap().len(), 0);
        assert_eq!(case.starts().len(), 1);
    }

    #[test]
    fn an_answer_without_end_does_not_fill_the_disk() {
        let case = Case::new(|content, _, _| Reply::whole(content).without_length());
        let result = case.fetch_with(Size::AtMost(200_000), &Unmonitored);
        assert!(matches!(result, Err(AssetError::WrongSize { .. })));
        assert!(fs::metadata(case.path()).unwrap().len() <= 200_000);

        case.fetch_with(Size::AtMost(1_000_000), &Unmonitored)
            .unwrap();
        case.assert_complete();
    }

    #[test]
    fn a_missing_file_is_not_asked_for_again_and_a_busy_server_is() {
        let missing = Case::new(|_, _, _| Reply::status(404));
        assert!(matches!(
            missing.fetch(),
            Err(AssetError::Refused { status: 404, .. })
        ));
        assert_eq!(missing.starts().len(), 1);

        let busy = Case::new(|content, request, before| match before {
            0 | 1 => Reply::status(503),
            _ => Reply::file(content, request),
        });
        busy.fetch().unwrap();
        busy.assert_complete();
    }

    #[test]
    fn cancelling_does_not_wait_for_a_silent_server() {
        let case =
            Case::new(|content, request, _| Reply::file(content, request).stalled_after(100_000));
        let watcher = Watcher {
            patience: 15,
            ..Watcher::default()
        };
        let started = Instant::now();
        let result = case.fetch_with(Size::Exactly(600_000), &watcher);
        assert!(matches!(result, Err(AssetError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(5));
        // Kept for the next time.
        assert_eq!(fs::metadata(case.path()).unwrap().len(), 100_000);
    }

    #[test]
    fn only_https_is_spoken() {
        let case = Case::new(|content, request, _| Reply::file(content, request));
        let url = case.server.url("file");
        let remote = Remote {
            url: &url,
            sha256: &case.sha256,
            size: Size::Exactly(600_000),
        };
        let result = Fetcher::new().fetch(&remote, &case.path(), &Unmonitored);
        assert!(matches!(result, Err(AssetError::Connection { .. })));
        assert!(case.starts().is_empty());
    }

    #[test]
    fn a_full_disk_is_its_own_error() {
        struct Full;
        impl Write for Full {
            fn write(&mut self, _bytes: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::StorageFull.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let path = Path::new("model.part");
        assert!(matches!(
            write_all(&mut Full, b"bytes", path),
            Err(AssetError::DiskFull { .. })
        ));
        // As each system says it.
        let codes: &[i32] = if cfg!(windows) { &[112] } else { &[28] };
        for code in codes {
            let error = AssetError::file(path, io::Error::from_raw_os_error(*code));
            assert!(matches!(error, AssetError::DiskFull { .. }), "{error:?}");
        }
    }
}
