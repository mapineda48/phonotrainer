//! What a phone can ask of the computer: the routes of `android/docs/server-contract.md`, with the
//! changes of `docs/phone-link.md`, 3.4, over any [`PhoneLibrary`].
//!
//! The session has already said which phone it is. The library says what is in it and does what
//! is asked; what is kept here is what the library does not know: checksums, files that are still
//! arriving, who listens, and how often something may be asked.

mod checksums;
mod events;
mod files;
mod orders;
mod refused;
mod rest;
mod shape;
mod uploads;

use std::{
    collections::HashSet,
    fmt, io,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{Arc, Weak},
    thread,
    time::Duration,
};

use hyper::{
    Request, StatusCode,
    body::{Body as _, Incoming},
    header::ETAG,
    http::request::Parts,
};
use pt_domain::{
    job::{JobEvent, JobId, JobStatus},
    ports::phone_library::{DeviceId, JobNews, PhoneError, PhoneJob, PhoneLibrary},
};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};
use tokio::{runtime::Handle, task::spawn_blocking, time::sleep};

use self::{
    checksums::Checksums,
    events::Hub,
    files::insert,
    orders::Deletions,
    refused::Refused,
    shape::{Job, Viewer, timestamp},
    uploads::Uploads,
};
use crate::{
    answer::{Answer, JSON_LIMIT, Refusal, json, read_json},
    devices::WallClock,
    link::{API_VERSION, Caller, Host, Routes},
};
pub(crate) use rest::leave;

/// Of an upload that comes in pieces.
const MAX_CHUNK: u64 = 8 << 20;
/// With less, `low_on_space`: 2 GiB more than what an upload has to leave.
const LOW_SPACE: u64 = 4 << 30;
/// The first version of the phone's application that understands this. The number is its own.
const MIN_APP_VERSION: u32 = 1;
const SWEEP_EVERY: Duration = Duration::from_secs(60 * 60);
/// How long the thread that listens to the library outlives the routes.
const LISTEN: Duration = Duration::from_secs(1);

/// Why a library cannot be offered to the phones.
#[derive(Debug, thiserror::Error)]
pub enum RoutesError {
    #[error("the folder for the phones cannot be used")]
    Folder(#[source] io::Error),
    #[error("nobody can listen to the library")]
    Listen(#[source] io::Error),
}

/// The library, for the phones that are paired. It is what [`Link::open`] takes.
///
/// [`Link::open`]: crate::Link::open
pub struct LibraryRoutes(Arc<Library>);

struct Library {
    port: Arc<dyn PhoneLibrary>,
    hub: Arc<Hub>,
    checksums: Arc<Checksums>,
    uploads: Arc<Uploads>,
    deletions: Deletions,
    clock: WallClock,
}

/// A request, and who makes it.
struct Visit {
    caller: Caller,
    /// The same phone, for the library.
    device: DeviceId,
    host: Host,
    head: Parts,
}

impl fmt::Debug for LibraryRoutes {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LibraryRoutes").finish_non_exhaustive()
    }
}

impl LibraryRoutes {
    /// `folder` is only for this, and it is made if it is not there. It has to be in the disk of
    /// the library, because a file that arrives whole is moved from one to the other, and it goes
    /// where the library goes.
    pub async fn open(
        library: Arc<dyn PhoneLibrary>,
        folder: PathBuf,
        clock: WallClock,
    ) -> Result<Self, RoutesError> {
        let runtime = Handle::current();
        let opening = spawn_blocking(move || Library::open(library, &folder, clock, runtime));
        let library = opening
            .await
            .map_err(|error| RoutesError::Folder(error.into()))??;
        tokio::spawn(sweep(Arc::downgrade(&library.uploads)));
        Ok(Self(library))
    }
}

impl Drop for LibraryRoutes {
    fn drop(&mut self) {
        self.0.checksums.close();
    }
}

impl Routes for LibraryRoutes {
    fn answer(
        &self,
        caller: Caller,
        request: Request<Incoming>,
    ) -> Pin<Box<dyn Future<Output = Answer> + Send + '_>> {
        Box::pin(async move {
            let (mut head, mut body) = request.into_parts();
            let visit = Visit {
                device: DeviceId::new(caller.device_id.as_str()),
                caller,
                host: head.extensions.remove().unwrap_or_default(),
                head,
            };
            let answer = self.0.answer(visit, &mut body).await;
            leave(body);
            answer.unwrap_or_else(Into::into)
        })
    }

    fn capabilities(&self) -> Pin<Box<dyn Future<Output = Map<String, Value>> + Send + '_>> {
        Box::pin(async {
            let library = Arc::clone(&self.0);
            let asked = spawn_blocking(move || library.capabilities()).await;
            asked.unwrap_or_default()
        })
    }
}

impl Library {
    fn open(
        port: Arc<dyn PhoneLibrary>,
        folder: &Path,
        clock: WallClock,
        runtime: Handle,
    ) -> Result<Arc<Self>, RoutesError> {
        let uploads = Uploads::open(folder.join("uploads"), Arc::clone(&port), clock.clone());
        // Before the jobs are read, so that nothing falls between the two.
        let news = port.subscribe();
        let jobs = port.jobs(&nobody());
        let ids: HashSet<JobId> = jobs.iter().map(|job| job.id.clone()).collect();
        let hub = Arc::<Hub>::default();
        let checksums = Arc::new(Checksums::open(
            folder.join("checksums.json"),
            &ids,
            Arc::clone(&port),
            Arc::clone(&hub),
            runtime,
        ));
        for mut job in jobs {
            checksums.describe(&mut job);
        }
        let this = Arc::new(Self {
            port,
            hub,
            checksums,
            uploads: Arc::new(uploads.map_err(RoutesError::Folder)?),
            deletions: Deletions::default(),
            clock,
        });
        let library = Arc::downgrade(&this);
        // It waits all the time: it is not for the threads of the runtime.
        thread::Builder::new()
            .name("phone-news".into())
            .spawn(move || listen(&library, &*news))
            .map_err(RoutesError::Listen)?;
        Ok(this)
    }

    async fn answer(
        self: &Arc<Self>,
        visit: Visit,
        body: &mut Incoming,
    ) -> Result<Answer, Refused> {
        let path = visit.head.uri.path().to_owned();
        let Some(path) = path.strip_prefix("/api/phone/") else {
            return Err(Refusal::UnknownRoute.into());
        };
        let path: Vec<_> = path.split('/').collect();
        let method = visit.head.method.clone();
        if let ("GET", ["events"]) = (method.as_str(), &*path) {
            return events::events(self, visit);
        }
        let visit = &Arc::new(visit);
        match (method.as_str(), &*path) {
            ("GET", ["health"]) => self.health(visit).await,
            ("GET", ["library"]) => self.list(visit).await,
            ("GET", ["reference"]) => self.reference().await,
            ("GET", ["jobs", id]) => self.job(visit, id).await,
            ("GET", ["requests", key]) => self.requested(visit, key).await,
            ("GET", ["jobs", id, "artifacts", name]) => {
                files::artifact(self, visit, id, name).await
            }
            ("POST", ["jobs", "link"]) => orders::add_link(self, visit, body).await,
            ("POST", ["jobs", id, "cancel"]) => orders::cancel(self, visit, id).await,
            ("POST", ["jobs", id, "rerun"]) => orders::rerun(self, visit, id, body).await,
            ("DELETE", ["jobs", id]) => orders::delete(self, visit, id).await,
            ("POST", ["jobs", id, "delete-finished"]) => {
                orders::delete_finished(self, visit, id, body).await
            }
            ("POST", ["uploads"]) => uploads::declare(self, visit, body).await,
            ("GET", ["uploads", key]) => uploads::show(self, visit, key).await,
            ("PUT", ["uploads", key]) => uploads::put(self, visit, key, body).await,
            ("PATCH", ["uploads", key]) => uploads::patch(self, visit, key, body).await,
            ("DELETE", ["uploads", key]) => uploads::abandon(self, visit, key).await,
            _ => Err(Refusal::UnknownRoute.into()),
        }
    }

    /// Asks the library something, which may touch the disk.
    async fn ask<T: Send + 'static>(
        &self,
        question: impl FnOnce(&dyn PhoneLibrary) -> T + Send + 'static,
    ) -> Result<T, Refused> {
        let port = Arc::clone(&self.port);
        Ok(spawn_blocking(move || question(&*port)).await?)
    }

    fn capabilities(&self) -> Map<String, Value> {
        let limits = self.port.limits();
        let capabilities = json!({
            "resumable_uploads": true,
            "delete_finished": true,
            "renditions": false,
            "phone_video": false,
            "record_compare": false,
            "shared_progress": false,
            "max_upload_bytes": limits.max_bytes,
            "max_chunk_bytes": MAX_CHUNK,
            "max_link_duration_s": limits.max_link_duration.as_secs(),
            "free_bytes": self.free_bytes(),
        });
        match capabilities {
            Value::Object(capabilities) => capabilities,
            _ => Map::new(),
        }
    }

    /// What is left for something new. Where the system does not say, nobody will refuse an
    /// upload for it, so the phone gets a number that lets it try.
    fn free_bytes(&self) -> u64 {
        let free = self
            .port
            .free_bytes()
            .map(|free| free.saturating_sub(self.uploads.reserved()));
        free.unwrap_or_else(|| {
            let limits = self.port.limits();
            LOW_SPACE.max(limits.max_bytes + limits.min_free_bytes)
        })
    }

    async fn health(self: &Arc<Self>, visit: &Visit) -> Result<Answer, Refused> {
        let library = Arc::clone(self);
        let (capabilities, jobs, id) = spawn_blocking(move || {
            let jobs = library.port.jobs(&nobody());
            let id = library.port.library_id().to_owned();
            (library.capabilities(), jobs, id)
        })
        .await?;
        let analyzing = jobs.iter().filter(|job| job.status == JobStatus::Running);
        let in_line = jobs.iter().filter(|job| job.queue_position.is_some());
        let free = capabilities["free_bytes"].as_u64();
        let computer = &visit.host.computer;
        let health = json!({
            "server_id": visit.host.computer_id,
            "name": computer.name,
            "library_id": id,
            "api_version": API_VERSION,
            "min_app_version": MIN_APP_VERSION,
            "version": env!("CARGO_PKG_VERSION"),
            "server_time": self.clock.now(),
            "device": {"device_id": visit.caller.device_id, "name": visit.caller.name},
            "queue": {"analyzing": analyzing.count(), "in_line": in_line.count()},
            "low_on_space": free.is_some_and(|free| free < LOW_SPACE),
            "capabilities": computer.capabilities_with(capabilities),
        });
        Ok(json(StatusCode::OK, &health))
    }

    async fn list(self: &Arc<Self>, visit: &Arc<Visit>) -> Result<Answer, Refused> {
        let (library, visit) = (Arc::clone(self), Arc::clone(visit));
        let list = spawn_blocking(move || {
            let jobs = library.port.jobs(&visit.device).into_iter();
            let jobs: Vec<_> = jobs.map(|job| library.shown(&visit, job)).collect();
            let list = json!({
                "api_version": API_VERSION,
                "server_id": visit.host.computer_id,
                "library_id": library.port.library_id(),
                "generated_at": timestamp(library.clock.now()),
                "complete": true,
                "jobs": jobs,
            });
            json(StatusCode::OK, &list)
        });
        Ok(list.await?)
    }

    async fn job(self: &Arc<Self>, visit: &Visit, id: &str) -> Result<Answer, Refused> {
        let id: JobId = id.parse().map_err(|_| PhoneError::UnknownJob)?;
        let device = visit.device.clone();
        let job = self.ask(move |port| port.job(&device, &id)).await??;
        Ok(json(StatusCode::OK, &self.shown(visit, job)))
    }

    async fn requested(self: &Arc<Self>, visit: &Visit, id: &str) -> Result<Answer, Refused> {
        let id = id.parse().map_err(|_| PhoneError::UnknownRequest)?;
        let request = visit.request(id);
        let job = self.ask(move |port| port.requested(&request)).await??;
        let content = json!({"job": self.shown(visit, job)});
        Ok(json(StatusCode::OK, &content))
    }

    async fn reference(&self) -> Result<Answer, Refused> {
        let text = self.ask(|port| port.reference()).await??;
        let texts: Map<String, Value> = serde_json::from_str(&text).map_err(|error| {
            tracing::error!(%error, "the reference texts are not what they should be");
            PhoneError::ServerError
        })?;
        let mut reference = Map::from_iter([("api_version".into(), API_VERSION.into())]);
        reference.extend(texts);
        let mut answer = json(StatusCode::OK, &reference);
        insert(&mut answer, ETAG, &format!("\"api-{API_VERSION}\""));
        Ok(answer)
    }

    /// A job with its files.
    fn shown(self: &Arc<Self>, visit: &Visit, job: PhoneJob) -> Value {
        self.shape(visit, job, |job| job)
    }

    /// A job without them.
    fn lean(self: &Arc<Self>, visit: &Visit, job: PhoneJob) -> Value {
        self.shape(visit, job, |job| job.lean())
    }

    fn shape(
        &self,
        visit: &Visit,
        mut job: PhoneJob,
        change: impl FnOnce(Job<'_>) -> Job<'_>,
    ) -> Value {
        let checksums = self.checksums.describe(&mut job);
        let downloader = visit.host.computer.capabilities.get("downloader");
        let version = downloader.and_then(|downloader| downloader["version"].as_str());
        let viewer = Viewer {
            device_id: visit.device.as_str(),
            downloader_version: version,
        };
        serde_json::to_value(change(Job::new(&viewer, &job, &checksums))).unwrap_or_default()
    }
}

/// For what the computer looks at on its own account.
fn nobody() -> DeviceId {
    DeviceId::new("")
}

/// Tells the phones what happens in the library, and computes the checksums of what is new, until
/// the library is closed or the routes are gone.
fn listen(library: &Weak<Library>, news: &dyn JobNews) {
    loop {
        let events = news.wait(LISTEN);
        let Some(library) = library.upgrade() else {
            return;
        };
        let Some(events) = events else {
            library.hub.close();
            return;
        };
        for event in events {
            let id = match event {
                JobEvent::Changed(id) => {
                    if let Ok(mut job) = library.port.job(&nobody(), &id) {
                        library.checksums.describe(&mut job);
                    }
                    id
                }
                JobEvent::Deleted(id) => {
                    library.checksums.forget(&id);
                    id
                }
            };
            library.hub.changed(&id);
        }
    }
}

async fn sweep(uploads: Weak<Uploads>) {
    loop {
        sleep(SWEEP_EVERY).await;
        let Some(uploads) = uploads.upgrade() else {
            return;
        };
        let _ = spawn_blocking(move || uploads.sweep()).await;
    }
}

/// The body of an order, in JSON.
async fn read_order<T: DeserializeOwned>(body: &mut Incoming) -> Result<T, Refused> {
    match body.size_hint().exact() {
        None => Err(Refusal::LengthRequired.into()),
        Some(length) if length > JSON_LIMIT as u64 => Err(Refusal::TooLarge.into()),
        Some(_) => Ok(read_json(body).await?),
    }
}
