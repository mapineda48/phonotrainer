//! A computer with a library behind its link, that can be closed and started again.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, Weak},
    time::Duration,
};

use http_body_util::BodyExt as _;
use hyper::body::Incoming;
use pt_link::{Computer, Devices, LibraryRoutes, Link, Transport, WallClock};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncRead, AsyncReadExt as _, AsyncWrite, DuplexStream, copy, duplex, split},
    task::{AbortHandle, yield_now},
};

use super::{
    MemorySecrets, clock,
    library::{FakeLibrary, LIBRARY},
    phone::{Dial, Key, Reply, Sent, Session},
    write_devices,
};

pub const VERSION: &str = "2026.8.19";

pub struct Place {
    folder: tempfile::TempDir,
    secrets: Arc<MemorySecrets>,
    clock: WallClock,
    pub library: Arc<FakeLibrary>,
    pub link: Link,
    routes: Weak<LibraryRoutes>,
    served: Mutex<Vec<AbortHandle>>,
}

impl Place {
    pub async fn new(library: Arc<FakeLibrary>, phones: &[&Key]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        write_devices(&folder.path().join("devices.json"), phones);
        Self::open(folder, Arc::default(), clock(), library).await
    }

    async fn open(
        folder: tempfile::TempDir,
        secrets: Arc<MemorySecrets>,
        clock: WallClock,
        library: Arc<FakeLibrary>,
    ) -> Self {
        let path = folder.path().join("devices.json");
        let devices = Devices::open(&path, secrets.clone(), clock.clone()).unwrap();
        let of_the_phones = folder.path().join("library").join(".phone");
        let routes = LibraryRoutes::open(library.clone(), of_the_phones, clock.clone());
        let routes = Arc::new(routes.await.unwrap());
        let capabilities = json!({
            "link_downloads": true,
            "downloader": {"name": "yt-dlp", "version": VERSION},
            "dialogue_separation": true,
        });
        let computer = Computer {
            name: "Study desk".into(),
            library_id: LIBRARY.into(),
            capabilities: capabilities.as_object().unwrap().clone(),
            remote: None,
        };
        let known = Arc::downgrade(&routes);
        let link = Link::open(&*secrets, Arc::new(devices), computer, routes).unwrap();
        Self {
            folder,
            secrets,
            clock,
            library,
            link,
            routes: known,
            served: Mutex::default(),
        }
    }

    /// The application closes, whatever it was doing, and starts again.
    pub async fn restart(self) -> Self {
        for session in self.served.lock().unwrap().drain(..) {
            session.abort();
        }
        drop(self.link);
        while self.routes.strong_count() > 0 {
            yield_now().await;
        }
        Self::open(self.folder, self.secrets, self.clock, self.library).await
    }

    /// What is kept for the phones.
    pub fn kept(&self) -> PathBuf {
        self.folder.path().join("library").join(".phone")
    }

    pub fn uploads(&self) -> Vec<String> {
        let files = std::fs::read_dir(self.kept().join("uploads")).unwrap();
        let mut names: Vec<_> = files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    pub fn serve<S>(&self, stream: S)
    where
        S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        let link = self.link.clone();
        let session = tokio::spawn(async move { link.serve(stream, Transport::Usb).await });
        self.served.lock().unwrap().push(session.abort_handle());
    }

    pub async fn connect(&self, key: &Key) -> Session {
        let (phone, computer) = duplex(64 * 1024);
        self.serve(computer);
        Session::open(phone, &Dial::with(key)).await.unwrap()
    }
}

/// A cable that is unplugged when so many bytes have gone through it to the phone, and as many as
/// it wants to the computer.
pub fn cut_after(limit: u64) -> (DuplexStream, DuplexStream) {
    let (phone, near) = duplex(4096);
    let (computer, far) = duplex(4096);
    tokio::spawn(async move {
        let (mut from_phone, mut to_phone) = split(near);
        let (from_computer, mut to_computer) = split(far);
        let mut from_computer = from_computer.take(limit);
        tokio::select! {
            _ = copy(&mut from_phone, &mut to_computer) => {}
            _ = copy(&mut from_computer, &mut to_phone) => {}
        }
    });
    (phone, computer)
}

/// What the tests ask for most.
impl Session {
    pub async fn read(&mut self, path: &str) -> Value {
        let reply = self.fetch(path, &[]).await;
        assert_eq!(reply.status, 200, "{path}: {reply:?}");
        reply.json()
    }

    pub async fn fetch(&mut self, path: &str, headers: &[(&str, &str)]) -> Reply {
        self.ask("GET", &format!("/api/phone/{path}"), headers, "")
            .await
    }

    pub async fn order(&mut self, method: &str, path: &str, body: &Value) -> Reply {
        let body = match body {
            Value::Null => String::new(),
            body => body.to_string(),
        };
        self.ask(method, &format!("/api/phone/{path}"), &[], body)
            .await
    }

    pub async fn events(&mut self) -> Events {
        let answer = self
            .start("GET", "/api/phone/events", &[], Sent::default())
            .await
            .unwrap();
        assert_eq!(answer.status(), 200);
        assert_eq!(answer.headers()["content-type"], "application/x-ndjson");
        assert_eq!(answer.headers()["cache-control"], "no-store");
        Events {
            body: answer.into_body(),
            text: Vec::new(),
        }
    }

    /// Asks again until the answer is the one that is waited for. What computes checksums runs
    /// while the clock of the test stands still.
    pub async fn until(&mut self, path: &str, is_it: impl Fn(&Value) -> bool) -> Value {
        for _ in 0..10_000 {
            let answer = self.read(path).await;
            if is_it(&answer) {
                return answer;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        panic!("{path} never got there");
    }

    /// The listing, with the checksum of every file.
    pub async fn library(&mut self) -> Value {
        self.until("library", |library| {
            let jobs = library["jobs"].as_array().unwrap();
            let mut files = jobs
                .iter()
                .filter(|job| job["status"] == "done")
                .flat_map(|job| job["artifacts"].as_array().unwrap());
            files.all(|file| file["status"] != "preparing")
        })
        .await
    }
}

/// The lines of the job channel.
pub struct Events {
    body: Incoming,
    text: Vec<u8>,
}

impl Events {
    /// Nothing once it has ended.
    pub async fn line(&mut self) -> Option<Value> {
        loop {
            if let Some(end) = self.text.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.text.drain(..=end).collect();
                return Some(serde_json::from_slice(&line).unwrap());
            }
            let frame = self.body.frame().await?.ok()?;
            self.text.extend_from_slice(&frame.into_data().unwrap());
        }
    }

    /// The next one that says something. How many of the others there are before it depends on how
    /// long the threads of the computer take, for a clock that runs ahead whenever nobody works.
    pub async fn next(&mut self) -> Value {
        loop {
            let line = self.line().await.unwrap();
            if line["type"] != "alive" {
                return line;
            }
        }
    }
}
