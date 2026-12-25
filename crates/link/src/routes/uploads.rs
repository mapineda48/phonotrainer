//! The files that phones send (`android/docs/server-contract.md`, 6.6).
//!
//! What has arrived of each one is in a folder of the library, next to what the phone declared, so
//! that an upload goes on after the connection is lost, and also after this application is closed.
//! Once it is whole it is handed to the library, which only has to rename it.

use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    fs::{self, File, OpenOptions},
    io::{self, Read as _, Seek as _, SeekFrom, Write as _},
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use aws_lc_rs::digest::{self, SHA256};
use data_encoding::{HEXLOWER, HEXLOWER_PERMISSIVE};
use http_body_util::BodyExt as _;
use hyper::{
    StatusCode,
    body::{Body as _, Bytes, Incoming},
    header::CONTENT_TYPE,
};
use pt_domain::ports::phone_library::{
    DeviceId, FileOffer, Made, PhoneError, PhoneJob, PhoneLibrary, ReceivedFile, RequestId,
    RequestKey,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::{
    sync::OwnedMutexGuard,
    task::spawn_blocking,
    time::{Instant, timeout},
};
use tokio_util::sync::CancellationToken;

use super::{
    Library, MAX_CHUNK, Visit,
    files::insert,
    orders::{request_id, status_of},
    read_order,
    refused::Refused,
    shape::timestamp,
};
use crate::{
    answer::{Answer, Refusal, empty, json},
    devices::{WallClock, write},
};

const FORMAT: u32 = 1;
/// Unfinished, of one phone.
const MOST: usize = 4;
/// Without a byte, an upload is forgotten.
const EXPIRES: Duration = Duration::from_secs(48 * 60 * 60);
/// Of a body. The bytes that arrived stay.
const SILENCE: Duration = Duration::from_secs(30);
/// After it, a phone that lost its connection and came back takes the place of what it left.
const REPLACED_AFTER: Duration = Duration::from_secs(10);
/// How much is gathered before going to the disk.
const PIECE: usize = 256 * 1024;

pub(super) struct Uploads {
    folder: PathBuf,
    port: Arc<dyn PhoneLibrary>,
    clock: WallClock,
    /// By the key alone, which is how the files are called.
    open: Mutex<HashMap<RequestId, Arc<Upload>>>,
    /// Each one that is accepted leaves less space for the next.
    declaring: Mutex<()>,
    bodies: Mutex<HashMap<DeviceId, Arc<Arriving>>>,
}

struct Upload {
    key: RequestKey,
    offer: FileOffer,
    separate_dialogue: Option<bool>,
    /// In the disk.
    received: AtomicU64,
    touched_at: AtomicU64,
    turn: Arc<tokio::sync::Mutex<Stage>>,
}

/// Whoever has it is the only one that touches the files of an upload.
type Turn = OwnedMutexGuard<Stage>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    Open,
    /// It is a job, or the phone does not want it.
    Over,
}

/// The one body that a phone may be sending.
struct Arriving {
    of: RequestId,
    heard: Mutex<Instant>,
    stop: CancellationToken,
}

impl Arriving {
    fn heard(&self) -> MutexGuard<'_, Instant> {
        self.heard.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What a phone declared, as it is written.
#[derive(Serialize, Deserialize)]
struct Record {
    version: u32,
    device_id: String,
    client_request_id: String,
    file_name: String,
    bytes: u64,
    sha256: String,
    separate_dialogue: Option<bool>,
    /// Seconds since 1970.
    touched_at: u64,
}

impl Upload {
    fn new(key: RequestKey, offer: FileOffer, separate_dialogue: Option<bool>, now: u64) -> Self {
        Self {
            key,
            offer,
            separate_dialogue,
            received: AtomicU64::new(0),
            touched_at: AtomicU64::new(now),
            turn: Arc::new(tokio::sync::Mutex::new(Stage::Open)),
        }
    }

    fn restore(record: Record) -> Option<Self> {
        let key = RequestKey {
            device: DeviceId::new(record.device_id),
            id: record.client_request_id.parse().ok()?,
        };
        let offer = FileOffer {
            name: record.file_name,
            bytes: record.bytes,
            sha256: checksum(&record.sha256)?,
        };
        (record.version == FORMAT)
            .then(|| Self::new(key, offer, record.separate_dialogue, record.touched_at))
    }

    fn received(&self) -> u64 {
        self.received.load(Ordering::Acquire)
    }

    fn is_whole(&self) -> bool {
        self.received() == self.offer.bytes
    }

    fn left(&self) -> u64 {
        self.offer.bytes.saturating_sub(self.received())
    }

    fn expires_at(&self) -> u64 {
        self.touched_at.load(Ordering::Relaxed) + EXPIRES.as_secs()
    }

    fn shape(&self) -> Value {
        json!({
            "client_request_id": self.key.id.as_str(),
            "offset": self.received(),
            "bytes": self.offer.bytes,
            "expires_at": timestamp(self.expires_at()),
            "max_chunk_bytes": MAX_CHUNK,
            "resumable": true,
        })
    }
}

impl Uploads {
    /// With those that the application left unfinished when it closed.
    pub(super) fn open(
        folder: PathBuf,
        port: Arc<dyn PhoneLibrary>,
        clock: WallClock,
    ) -> io::Result<Self> {
        fs::create_dir_all(&folder)?;
        let this = Self {
            folder,
            port,
            clock,
            open: Mutex::default(),
            declaring: Mutex::default(),
            bodies: Mutex::default(),
        };
        this.restore()?;
        this.sweep();
        Ok(this)
    }

    fn restore(&self) -> io::Result<()> {
        let mut kept = HashSet::new();
        let mut names = Vec::new();
        for entry in fs::read_dir(&self.folder)? {
            names.push(entry?.file_name());
        }
        for name in &names {
            let Some(id) = name.to_str().and_then(|name| name.strip_suffix(".json")) else {
                continue;
            };
            let Ok(id) = id.parse::<RequestId>() else {
                continue;
            };
            let files = [self.record(&id), self.part(&id)];
            let files = files.iter().filter_map(|file| file.file_name());
            let files = files.map(OsString::from);
            let Ok(text) = fs::read(self.record(&id)) else {
                // Another program may be reading it. The next start will tell.
                kept.extend(files);
                continue;
            };
            let record = serde_json::from_slice(&text).ok();
            let upload = record.and_then(Upload::restore);
            // The application may have closed between making the job and forgetting the upload.
            let upload = upload
                .filter(|upload| upload.key.id == id && self.port.requested(&upload.key).is_err());
            if let Some(upload) = upload {
                // A file is written from its beginning to its end, so all that there is of it is
                // good. If the power went and it is not, its checksum will tell.
                let received = fs::metadata(self.part(&id)).map_or(0, |part| part.len());
                if received <= upload.offer.bytes {
                    upload.received.store(received, Ordering::Release);
                }
                kept.extend(files);
                self.uploads().insert(id, Arc::new(upload));
            }
        }
        for name in names.iter().filter(|name| !kept.contains(*name)) {
            remove(&self.folder.join(name));
        }
        Ok(())
    }

    fn uploads(&self) -> MutexGuard<'_, HashMap<RequestId, Arc<Upload>>> {
        self.open.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn bodies(&self) -> MutexGuard<'_, HashMap<DeviceId, Arc<Arriving>>> {
        self.bodies.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn part(&self, id: &RequestId) -> PathBuf {
        self.folder.join(format!("{id}.part"))
    }

    fn record(&self, id: &RequestId) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }

    /// Whether some phone is sending a file with this key.
    pub(super) fn is_open(&self, id: &RequestId) -> bool {
        self.uploads().contains_key(id)
    }

    /// What the disk still has to receive.
    pub(super) fn reserved(&self) -> u64 {
        self.uploads().values().map(|upload| upload.left()).sum()
    }

    fn find(&self, key: &RequestKey) -> Option<Arc<Upload>> {
        let upload = self.uploads().get(&key.id).cloned()?;
        (upload.key == *key && self.clock.now() < upload.expires_at()).then_some(upload)
    }

    /// Forgets those that expired.
    pub(super) fn sweep(&self) {
        let now = self.clock.now();
        let all: Vec<_> = self.uploads().values().cloned().collect();
        for upload in all {
            if now >= upload.expires_at()
                && let Ok(turn) = Arc::clone(&upload.turn).try_lock_owned()
            {
                self.end(&upload, turn);
            }
        }
    }

    fn end(&self, upload: &Upload, mut turn: Turn) {
        if *turn == Stage::Open {
            *turn = Stage::Over;
            // Without the first, the other is nothing.
            remove(&self.record(&upload.key.id));
            remove(&self.part(&upload.key.id));
            self.uploads().remove(&upload.key.id);
        }
    }

    fn touch(&self, upload: &Upload) -> io::Result<()> {
        let now = self.clock.now();
        upload.touched_at.store(now, Ordering::Relaxed);
        let record = Record {
            version: FORMAT,
            device_id: upload.key.device.as_str().into(),
            client_request_id: upload.key.id.as_str().into(),
            file_name: upload.offer.name.clone(),
            bytes: upload.offer.bytes,
            sha256: HEXLOWER.encode(&upload.offer.sha256),
            separate_dialogue: upload.separate_dialogue,
            touched_at: now,
        };
        write(&self.record(&upload.key.id), &serde_json::to_vec(&record)?)
    }

    fn declare(
        &self,
        key: RequestKey,
        offer: FileOffer,
        separate_dialogue: Option<bool>,
    ) -> Result<Declared, Refused> {
        let _declaring = self
            .declaring
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        self.sweep();
        let before = self.uploads().get(&key.id).cloned();
        if let Some(upload) = before {
            if upload.key != key || upload.offer != offer {
                return Err(PhoneError::KeyConflict.into());
            }
            self.touch(&upload).map_err(not_stored)?;
            return Ok(Declared::Open(upload, false));
        }
        if let Some(job) = self.port.offer(&key, &offer, self.reserved())? {
            return Ok(Declared::Done(Box::new(job)));
        }
        let uploads = self.uploads();
        let of_the_phone = uploads.values().filter(|its| its.key.device == key.device);
        if of_the_phone.count() >= MOST {
            return Err(Refused::from(Refusal::UploadBusy)
                .saying("Too many unfinished uploads from this phone."));
        }
        drop(uploads);
        let now = self.clock.now();
        let upload = Arc::new(Upload::new(key, offer, separate_dialogue, now));
        self.touch(&upload).map_err(not_stored)?;
        self.uploads()
            .insert(upload.key.id.clone(), Arc::clone(&upload));
        Ok(Declared::Open(upload, true))
    }

    /// Hands a file that has arrived whole to the library. Nothing if it is not whole.
    fn finish(&self, upload: &Upload, turn: Turn) -> Result<Option<Made>, Refused> {
        if *turn == Stage::Over {
            // Whoever had the turn before did it, or the phone abandoned it.
            return match self.port.requested(&upload.key) {
                Ok(job) => Ok(Some(Made { job, is_new: false })),
                Err(PhoneError::UnknownRequest) => Err(Refusal::UnknownUpload.into()),
                Err(error) => Err(error.into()),
            };
        }
        if !upload.is_whole() {
            return Ok(None);
        }
        let path = self.part(&upload.key.id);
        // From the disk: some of it may have arrived before the application was closed.
        if hash(&path).map_err(not_stored)? != upload.offer.sha256 {
            remove(&path);
            upload.received.store(0, Ordering::Release);
            return Err(Refusal::ChecksumMismatch.into());
        }
        let file = ReceivedFile {
            offer: upload.offer.clone(),
            path,
            separate_dialogue: upload.separate_dialogue,
        };
        let made = self.port.add_file(&upload.key, file)?;
        self.end(upload, turn);
        Ok(Some(made))
    }

    /// Lets a body in, if the phone is not sending another.
    fn enter(self: &Arc<Self>, key: &RequestKey) -> Result<Seat, Refused> {
        let mut bodies = self.bodies();
        if let Some(other) = bodies.get(&key.device) {
            // The phone went away without this computer noticing, and here it is again.
            let is_left = other.of == key.id && other.heard().elapsed() >= REPLACED_AFTER;
            if !is_left {
                return Err(Refusal::UploadBusy.into());
            }
            other.stop.cancel();
        }
        let body = Arc::new(Arriving {
            of: key.id.clone(),
            heard: Mutex::new(Instant::now()),
            stop: CancellationToken::new(),
        });
        bodies.insert(key.device.clone(), Arc::clone(&body));
        Ok(Seat {
            uploads: Arc::clone(self),
            device: key.device.clone(),
            body,
        })
    }

    async fn abandon(self: &Arc<Self>, key: &RequestKey) -> Result<(), Refused> {
        let upload = self.uploads().get(&key.id).cloned();
        let Some(upload) = upload.filter(|upload| upload.key == *key) else {
            return Ok(());
        };
        if let Some(body) = self.bodies().get(&key.device)
            && body.of == key.id
        {
            body.stop.cancel();
        }
        let turn = Arc::clone(&upload.turn).lock_owned().await;
        let this = Arc::clone(self);
        Ok(spawn_blocking(move || this.end(&upload, turn)).await?)
    }
}

enum Declared {
    Open(Arc<Upload>, bool),
    /// The answer to a file that had already arrived was lost.
    Done(Box<PhoneJob>),
}

/// The place of a body, until it is dropped.
struct Seat {
    uploads: Arc<Uploads>,
    device: DeviceId,
    body: Arc<Arriving>,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut bodies = self.uploads.bodies();
        let its = bodies.get(&self.device);
        // Another one may have taken its place.
        if its.is_some_and(|its| Arc::ptr_eq(its, &self.body)) {
            bodies.remove(&self.device);
        }
    }
}

/// The file of an upload, open to write. It goes from thread to thread with the right to touch it,
/// so what a phone left half way is written before anybody else opens it.
struct Part {
    // The first to be dropped: Windows does not delete a file that is open.
    file: File,
    turn: Turn,
    upload: Arc<Upload>,
}

impl Part {
    fn open(uploads: &Uploads, upload: Arc<Upload>, turn: Turn, from: u64) -> io::Result<Self> {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(uploads.part(&upload.key.id))?;
        // Also takes away what a write that failed left behind.
        file.set_len(from)?;
        upload.received.store(from, Ordering::Release);
        file.seek(SeekFrom::Start(from))?;
        uploads.touch(&upload)?;
        Ok(Self { file, turn, upload })
    }

    fn write(mut self, pieces: &[Bytes]) -> io::Result<Self> {
        for piece in pieces {
            self.file.write_all(piece)?;
            let received = &self.upload.received;
            received.fetch_add(piece.len() as u64, Ordering::Release);
        }
        Ok(self)
    }
}

#[derive(Deserialize)]
struct Declaration {
    client_request_id: String,
    file_name: String,
    bytes: u64,
    sha256: String,
    #[serde(default)]
    separate_dialogue: Option<bool>,
}

/// `POST /api/phone/uploads`
pub(super) async fn declare(
    library: &Arc<Library>,
    visit: &Visit,
    body: &mut Incoming,
) -> Result<Answer, Refused> {
    let declaration: Declaration = read_order(body).await?;
    let key = visit.request(request_id(&declaration.client_request_id)?);
    let offer = FileOffer {
        name: declaration.file_name,
        bytes: declaration.bytes,
        sha256: checksum(&declaration.sha256).ok_or(PhoneError::InvalidRequest)?,
    };
    let declared = {
        let (uploads, key) = (Arc::clone(&library.uploads), key.clone());
        let separate_dialogue = declaration.separate_dialogue;
        spawn_blocking(move || uploads.declare(key, offer, separate_dialogue)).await??
    };
    match declared {
        // It could not be handed to the library when it arrived.
        Declared::Open(upload, _) if upload.is_whole() => state(library, visit, key).await,
        Declared::Open(upload, is_new) => {
            let content = json!({"state": "open", "upload": upload.shape()});
            Ok(json(status_of(is_new), &content))
        }
        Declared::Done(job) => Ok(done(library, visit, *job)),
    }
}

/// `GET /api/phone/uploads/{key}`
pub(super) async fn show(
    library: &Arc<Library>,
    visit: &Visit,
    id: &str,
) -> Result<Answer, Refused> {
    let id = id.parse().map_err(|_| Refusal::UnknownUpload)?;
    state(library, visit, visit.request(id)).await
}

async fn state(library: &Arc<Library>, visit: &Visit, key: RequestKey) -> Result<Answer, Refused> {
    let Some(upload) = library.uploads.find(&key) else {
        return Ok(done(library, visit, requested(library, key).await?));
    };
    if upload.is_whole()
        && let Some(made) = finish(library, &upload).await?
    {
        return Ok(done(library, visit, made.job));
    }
    let content = json!({"state": "open", "upload": upload.shape()});
    Ok(json(StatusCode::OK, &content))
}

fn done(library: &Arc<Library>, visit: &Visit, job: PhoneJob) -> Answer {
    let content = json!({"state": "done", "job": library.shown(visit, job)});
    json(StatusCode::OK, &content)
}

/// The job of a file that arrived some time ago.
async fn requested(library: &Arc<Library>, key: RequestKey) -> Result<PhoneJob, Refused> {
    let port = Arc::clone(&library.port);
    let job = spawn_blocking(move || port.requested(&key)).await?;
    job.map_err(|error| match error {
        PhoneError::UnknownRequest => Refusal::UnknownUpload.into(),
        error => error.into(),
    })
}

/// It goes on to its end even if the phone does not wait for it.
async fn finish(library: &Arc<Library>, upload: &Arc<Upload>) -> Result<Option<Made>, Refused> {
    let turn = Arc::clone(&upload.turn).lock_owned().await;
    let (uploads, upload) = (Arc::clone(&library.uploads), Arc::clone(upload));
    spawn_blocking(move || uploads.finish(&upload, turn)).await?
}

/// `PUT /api/phone/uploads/{key}`: the whole file.
pub(super) async fn put(
    library: &Arc<Library>,
    visit: &Visit,
    id: &str,
    body: &mut Incoming,
) -> Result<Answer, Refused> {
    let length = body.size_hint().exact().ok_or(Refusal::LengthRequired)?;
    let key = visit.request(id.parse().map_err(|_| Refusal::UnknownUpload)?);
    let Some(upload) = library.uploads.find(&key) else {
        let job = requested(library, key).await?;
        return Ok(made(library, visit, job, false));
    };
    if length != upload.offer.bytes {
        return Err(Refusal::LengthMismatch.into());
    }
    receive(library, visit, upload, None, length, body).await
}

/// `PATCH /api/phone/uploads/{key}`: what follows.
pub(super) async fn patch(
    library: &Arc<Library>,
    visit: &Visit,
    id: &str,
    body: &mut Incoming,
) -> Result<Answer, Refused> {
    let length = body.size_hint().exact().ok_or(Refusal::LengthRequired)?;
    let key = visit.request(id.parse().map_err(|_| Refusal::UnknownUpload)?);
    let Some(upload) = library.uploads.find(&key) else {
        let job = requested(library, key).await?;
        return Ok(made(library, visit, job, false));
    };
    let header = |name| visit.head.headers.get(name)?.to_str().ok();
    if header(CONTENT_TYPE.as_str()) != Some("application/offset+octet-stream") {
        return Err(PhoneError::InvalidRequest.into());
    }
    let offset = header("upload-offset").and_then(|offset| offset.parse().ok());
    let offset = offset.ok_or(PhoneError::InvalidRequest)?;
    match length {
        0 => Err(PhoneError::InvalidRequest.into()),
        1..=MAX_CHUNK => receive(library, visit, upload, Some(offset), length, body).await,
        _ => Err(Refusal::ChunkTooLarge.into()),
    }
}

/// `DELETE /api/phone/uploads/{key}`
pub(super) async fn abandon(
    library: &Arc<Library>,
    visit: &Visit,
    id: &str,
) -> Result<Answer, Refused> {
    if let Ok(id) = id.parse() {
        library.uploads.abandon(&visit.request(id)).await?;
    }
    Ok(empty(StatusCode::NO_CONTENT))
}

fn made(library: &Arc<Library>, visit: &Visit, job: PhoneJob, is_new: bool) -> Answer {
    let content = json!({"job": library.shown(visit, job)});
    json(status_of(is_new), &content)
}

/// A body of so many bytes that go after the `offset` that the phone believes, or that are the
/// whole file.
async fn receive(
    library: &Arc<Library>,
    visit: &Visit,
    upload: Arc<Upload>,
    offset: Option<u64>,
    length: u64,
    body: &mut Incoming,
) -> Result<Answer, Refused> {
    let seat = library.uploads.enter(&upload.key)?;
    // The one that it replaces, if any, writes what it had and leaves.
    let turn = Arc::clone(&upload.turn).lock_owned().await;
    if *turn == Stage::Over {
        drop(turn);
        let job = requested(library, upload.key.clone()).await?;
        return Ok(made(library, visit, job, false));
    }
    let from = offset.unwrap_or(0);
    if offset.is_some() {
        let received = upload.received();
        if from != received {
            return Err(Refused::from(Refusal::OffsetMismatch).with("offset", received));
        }
        if length > upload.left() {
            return Err(Refusal::LengthMismatch.into());
        }
    }
    let part = {
        let (uploads, upload) = (Arc::clone(&library.uploads), Arc::clone(&upload));
        spawn_blocking(move || {
            let part = Part::open(&uploads, upload, turn, from).map_err(not_stored)?;
            // What this one lacks is among what is reserved.
            let needed = uploads.reserved() + uploads.port.limits().min_free_bytes;
            match uploads.port.free_bytes() {
                Some(free) if free < needed => Err(PhoneError::NoSpace.into()),
                _ => Ok::<_, Refused>(part),
            }
        })
        .await??
    };
    let part = store(&seat, part, length, body).await?;
    let now = library.uploads.clock.now();
    upload.touched_at.store(now, Ordering::Relaxed);
    if !upload.is_whole() {
        let mut answer = empty(StatusCode::NO_CONTENT);
        insert(
            &mut answer,
            hyper::header::HeaderName::from_static("upload-offset"),
            &upload.received().to_string(),
        );
        return Ok(answer);
    }
    let uploads = Arc::clone(&library.uploads);
    let finished = spawn_blocking(move || {
        // Windows does not rename a file that is open.
        let Part { file, turn, upload } = part;
        drop(file);
        uploads.finish(&upload, turn)
    });
    match finished.await?? {
        Some(Made { job, is_new }) => Ok(made(library, visit, job, is_new)),
        None => Err(Refusal::ServerError.into()),
    }
}

/// Writes a body as it arrives. Whatever ends it, what arrived is written.
async fn store(
    seat: &Seat,
    mut part: Part,
    length: u64,
    body: &mut Incoming,
) -> Result<Part, Refused> {
    let mut left = length;
    let mut pieces = Vec::new();
    let mut gathered = 0;
    let ended = loop {
        let frame = tokio::select! {
            biased;
            () = seat.body.stop.cancelled() => break Err(Refusal::UploadBusy),
            frame = timeout(SILENCE, body.frame()) => frame,
        };
        let piece = match frame {
            Ok(Some(Ok(frame))) => frame.into_data().unwrap_or_default(),
            Ok(None) if left == 0 => break Ok(()),
            // It is silent, or its connection was lost, or it sent less than it said.
            _ => break Err(Refusal::LengthMismatch),
        };
        *seat.body.heard() = Instant::now();
        let Some(rest) = left.checked_sub(piece.len() as u64) else {
            break Err(Refusal::LengthMismatch);
        };
        left = rest;
        gathered += piece.len();
        pieces.push(piece);
        if gathered >= PIECE {
            gathered = 0;
            let pieces = std::mem::take(&mut pieces);
            part = spawn_blocking(move || part.write(&pieces))
                .await?
                .map_err(not_stored)?;
        }
    };
    let part = spawn_blocking(move || part.write(&pieces))
        .await?
        .map_err(not_stored)?;
    ended?;
    Ok(part)
}

fn checksum(text: &str) -> Option<[u8; 32]> {
    let hash = HEXLOWER_PERMISSIVE.decode(text.as_bytes()).ok()?;
    hash.try_into().ok()
}

fn hash(path: &Path) -> io::Result<[u8; 32]> {
    let mut file = File::open(path)?;
    let mut context = digest::Context::new(&SHA256);
    let mut piece = vec![0; 1 << 20];
    loop {
        match file.read(&mut piece) {
            Ok(0) => break,
            Ok(read) => context.update(&piece[..read]),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    let mut hash = [0; 32];
    hash.copy_from_slice(context.finish().as_ref());
    Ok(hash)
}

fn remove(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != io::ErrorKind::NotFound
    {
        // The next start tries again.
        let reason = error.kind();
        tracing::warn!(?reason, "a file of an upload could not be deleted");
    }
}

fn not_stored(error: io::Error) -> Refused {
    let reason = error.kind();
    tracing::warn!(?reason, "a file of a phone could not be stored");
    match reason {
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded => PhoneError::NoSpace.into(),
        _ => Refusal::ServerError.into(),
    }
}
