//! A computer with a link, and a phone at the other end of a pipe in memory.

// Each file of tests uses a part, and none exports anything.
#![allow(dead_code, unreachable_pub, clippy::unwrap_used)]

pub mod ceremony;
pub mod library;
mod memory_secrets;
pub mod middle;
pub mod phone;
pub mod place;

use std::{
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Mutex},
    time::{Duration, SystemTime},
};

use hyper::{Request, StatusCode, body::Incoming};
use pt_link::{
    Answer, Caller, Computer, Devices, Link, Refusal, Routes, Secret, SecretError, SecretStore,
    SessionError, Transport, WallClock, json,
};
use serde_json::{Value, json};
use tokio::{
    io::{DuplexStream, copy_bidirectional, duplex},
    sync::oneshot,
    task::JoinHandle,
    time::Instant,
};

use self::phone::{Dial, Key, Session};
pub use memory_secrets::MemorySecrets;

pub const START: u64 = 1_798_200_000;
pub const MINUTE: Duration = Duration::from_secs(60);
pub const DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// The time of day goes with the clock of the test.
pub fn clock() -> WallClock {
    let began = Instant::now();
    WallClock::new(move || SystemTime::UNIX_EPOCH + Duration::from_secs(START) + began.elapsed())
}

/// What will be behind the port of the library.
#[derive(Default)]
pub struct FakeRoutes {
    pub callers: Mutex<Vec<Caller>>,
    /// Told when a request to `/api/phone/slow` is no longer attended.
    abandoned: Mutex<Option<oneshot::Sender<()>>>,
}

impl FakeRoutes {
    pub fn abandoned(&self) -> oneshot::Receiver<()> {
        let (sender, receiver) = oneshot::channel();
        *self.abandoned.lock().unwrap() = Some(sender);
        receiver
    }
}

impl Routes for FakeRoutes {
    fn answer(
        &self,
        caller: Caller,
        request: Request<Incoming>,
    ) -> Pin<Box<dyn Future<Output = Answer> + Send + '_>> {
        Box::pin(async move {
            self.callers.lock().unwrap().push(caller);
            match request.uri().path() {
                "/api/phone/jobs" => json(StatusCode::OK, &json!([])),
                // As long as an upload may take.
                "/api/phone/long" => {
                    tokio::time::sleep(Duration::from_secs(9)).await;
                    json(StatusCode::OK, &json!("done"))
                }
                "/api/phone/slow" => {
                    let _abandoned = self.abandoned.lock().unwrap().take();
                    std::future::pending().await
                }
                _ => Refusal::UnknownRoute.into(),
            }
        })
    }
}

pub struct Desk {
    folder: tempfile::TempDir,
    pub secrets: Arc<MemorySecrets>,
    pub routes: Arc<FakeRoutes>,
    pub devices: Arc<Devices>,
    pub link: Link,
}

impl Desk {
    pub fn new() -> Self {
        Self::with(&[])
    }

    /// As if these phones had been paired a while ago.
    pub fn with(phones: &[&Key]) -> Self {
        let folder = tempfile::tempdir().unwrap();
        write_devices(&folder.path().join("devices.json"), phones);

        let secrets = Arc::new(MemorySecrets::default());
        let routes = Arc::new(FakeRoutes::default());
        let path = folder.path().join("devices.json");
        let devices = Arc::new(Devices::open(&path, secrets.clone(), clock()).unwrap());
        let computer = Computer {
            name: "Study desk".into(),
            library_id: "lib_example1".into(),
            capabilities: json!({"link_downloads": true}).as_object().unwrap().clone(),
            remote: None,
        };
        let link = Link::open(&*secrets, devices.clone(), computer, routes.clone()).unwrap();
        Self {
            folder,
            secrets,
            routes,
            devices,
            link,
        }
    }

    pub fn file(&self) -> PathBuf {
        self.folder.path().join("devices.json")
    }

    /// Hands one end of a pipe to the computer. The other is for a phone.
    pub fn offer(&self, transport: Transport) -> (DuplexStream, Served) {
        let (phone, computer) = duplex(64 * 1024);
        (phone, self.serve(computer, transport))
    }

    pub fn serve(&self, stream: DuplexStream, transport: Transport) -> Served {
        let link = self.link.clone();
        tokio::spawn(async move { link.serve(stream, transport).await })
    }

    /// A session that works.
    pub async fn connect(&self, key: &Key, transport: Transport) -> (Session, Served) {
        let (stream, served) = self.offer(transport);
        let mut phone = Session::open(stream, &Dial::with(key)).await.unwrap();
        let (status, hello) = phone.get("/api/phone/hello").await.unwrap();
        assert_eq!(status, StatusCode::OK, "{hello}");
        (phone, served)
    }

    /// The same, over a cable that can be pulled.
    pub async fn connect_by_cable(
        &self,
        key: &Key,
        transport: Transport,
    ) -> (Session, Served, Cable) {
        let (phone, computer, cable) = Cable::new();
        let served = self.serve(computer, transport);
        let mut phone = Session::open(phone, &Dial::with(key)).await.unwrap();
        phone.get("/api/phone/hello").await.unwrap();
        (phone, served, cable)
    }
}

/// The list of a computer that paired these phones a while ago.
fn write_devices(path: &Path, phones: &[&Key]) {
    let phones = phones.iter().enumerate();
    let devices: Vec<Value> = phones
        .map(|(number, key)| {
            json!({
                "device_id": format!("dev_{number}"),
                "name": format!("Phone {number}"),
                "pin": key.pin,
                "paired_at": START - 1000,
                "last_seen_at": START - 500,
                "removed_at": null,
            })
        })
        .collect();
    let list = json!({"version": 1, "devices": devices}).to_string();
    std::fs::write(path, list).unwrap();
}

/// How a session ended for the computer.
pub type Served = JoinHandle<Result<(), SessionError>>;

/// Pulled, it says nothing to either side: what they send is lost.
pub struct Cable(oneshot::Sender<()>);

impl Cable {
    pub fn new() -> (DuplexStream, DuplexStream, Self) {
        let (phone, mut near) = duplex(64 * 1024);
        let (computer, mut far) = duplex(64 * 1024);
        let (pull, pulled) = oneshot::channel();
        tokio::spawn(async move {
            tokio::select! {
                _ = copy_bidirectional(&mut near, &mut far) => {}
                Ok(()) = pulled => std::future::pending().await,
            }
        });
        (phone, computer, Self(pull))
    }

    pub fn pull(self) {
        self.0.send(()).unwrap();
    }
}
