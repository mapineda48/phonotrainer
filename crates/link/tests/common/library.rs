//! A library in memory, with made-up jobs. It follows the rules of the port and no more, and the
//! tests can look behind it. `examples/fake_computer.rs` serves it too.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, Cursor, Read, Seek, SeekFrom},
    sync::{
        Arc, Condvar, Mutex, MutexGuard,
        atomic::{AtomicU64, Ordering},
        mpsc::{Receiver, RecvTimeoutError, Sender, channel},
    },
    time::{Duration, SystemTime},
};

use pt_domain::{
    job::{JobEvent, JobId, JobStatus, JobSummary, Progress, Stage},
    ports::phone_library::{
        Allowed, AnalysisFacts, Artifact, ArtifactFile, ArtifactName, Deletion, DeviceId,
        FileOffer, FileStamp, JobNews, Made, MediaFacts, MediaKind, NewLink, PhoneError, PhoneJob,
        PhoneLibrary, PhoneLimits, PhoneSource, Problem, ProblemCode, ReceivedFile, RequestId,
        RequestKey, Site,
    },
};

pub const LIBRARY: &str = "lib_example1";
const CREATED: &str = "2026-10-10T09:15:03+00:00";
/// Of the files, unless a test changes one.
const WRITTEN: Duration = Duration::from_nanos(1_791_623_703_123_456_700);

/// A job, and what the library does not tell about it.
#[derive(Clone)]
pub struct FakeJob {
    pub job: PhoneJob,
    pub device: Option<DeviceId>,
    pub request: Option<RequestId>,
    pub offer: Option<FileOffer>,
    pub files: Vec<FakeFile>,
    /// What there is to find out about the original.
    pub media: MediaFacts,
}

#[derive(Clone)]
pub struct FakeFile {
    pub name: ArtifactName,
    pub media_type: &'static str,
    pub modified: SystemTime,
    /// `None` when it is no longer there.
    pub content: Option<Arc<Vec<u8>>>,
}

impl FakeFile {
    pub fn new(name: ArtifactName, media_type: &'static str, content: Vec<u8>) -> Self {
        Self {
            name,
            media_type,
            modified: SystemTime::UNIX_EPOCH + WRITTEN,
            content: Some(Arc::new(content)),
        }
    }

    fn stamp(&self) -> Option<FileStamp> {
        self.content.as_ref().map(|content| FileStamp {
            bytes: content.len() as u64,
            modified: self.modified,
        })
    }
}

/// Bytes that are not the same in any two places.
pub fn noise(length: usize) -> Vec<u8> {
    let mut state = 0x2026_1010_u64;
    let mut bytes = Vec::with_capacity(length + 8);
    while bytes.len() < length {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        bytes.extend_from_slice(&(state >> 16).to_le_bytes()[..6]);
    }
    bytes.truncate(length);
    bytes
}

impl FakeJob {
    pub fn queued(id: &str, source: PhoneSource) -> Self {
        let job = PhoneJob {
            id: id.parse().unwrap(),
            status: JobStatus::Queued,
            queue_position: Some(1),
            progress: None,
            percent: 0,
            title: None,
            source,
            separate_dialogue: true,
            own: false,
            client_request_id: None,
            rerun_of: None,
            created: CREATED.into(),
            started: None,
            finished: None,
            problem: None,
            summary: None,
            analysis: None,
            media: None,
            artifacts: Vec::new(),
            allowed: Allowed::default(),
        };
        Self {
            job,
            device: None,
            request: None,
            offer: None,
            files: Vec::new(),
            media: MediaFacts::unknown(MediaKind::None),
        }
    }

    pub fn link(id: &str) -> Self {
        let source = PhoneSource::Link {
            url: "https://youtu.be/abc123def45".into(),
            site: Site::Youtube,
            audio_only: false,
        };
        Self::queued(id, source)
    }

    pub fn of(mut self, device: &str, request: &str) -> Self {
        self.device = Some(DeviceId::new(device));
        self.request = Some(request.parse().unwrap());
        self
    }

    pub fn running(mut self, stage: Stage, fraction: Option<f32>) -> Self {
        let progress = Progress { stage, fraction };
        self.job.status = JobStatus::Running;
        self.job.queue_position = None;
        self.job.started = Some("2026-10-10T09:15:04+00:00".into());
        self.job.progress = Some(progress);
        self.job.percent = progress.percent();
        self
    }

    /// With the example of 6.3 of the contract, and an original of `bytes`.
    pub fn done(mut self, bytes: usize) -> Self {
        self.job.status = JobStatus::Done;
        self.job.queue_position = None;
        self.job.progress = None;
        self.job.percent = 100;
        self.job.title = Some("Ordering coffee".into());
        self.job.started = Some("2026-10-10T09:15:04+00:00".into());
        self.job.finished = Some("2026-10-10T09:19:31+00:00".into());
        self.job.summary = Some(JobSummary {
            segments: 87,
            words: 691,
            duration: Some(260.5),
            phenomena_counts: [("flapping".into(), 12), ("linking".into(), 30)].into(),
        });
        self.job.analysis = Some(AnalysisFacts {
            rules_version: Some(3),
            phone_engine: Some("timit61".into()),
            dialogue_separation: true,
            phonotrainer_version: Some("0.1.0".into()),
        });
        self.media = MediaFacts {
            kind: MediaKind::Video,
            codec: Some("h264".into()),
            width: Some(1280),
            height: Some(720),
            rotation: 0,
            start_offset_ms: 0,
            duration_s: Some(260.6),
        };
        let document = br#"{"segments": [], "meta": {"rules_version": 3}}"#.to_vec();
        self.files = vec![
            FakeFile::new(ArtifactName::Analysis, "application/json", document),
            FakeFile::new(ArtifactName::AudioMix, "audio/wav", noise(9_001)),
            FakeFile::new(ArtifactName::AudioDialogue, "audio/wav", noise(9_002)),
            FakeFile::new(ArtifactName::Original, "video/mp4", noise(bytes)),
        ];
        self
    }

    pub fn failed(mut self, code: ProblemCode, message: &'static str) -> Self {
        self.job.status = match code {
            ProblemCode::Cancelled => JobStatus::Cancelled,
            _ => JobStatus::Error,
        };
        self.job.queue_position = None;
        self.job.finished = Some("2026-10-10T09:30:03+00:00".into());
        self.job.problem = Some(Problem { code, message });
        self
    }

    pub fn file(&mut self, name: ArtifactName) -> &mut FakeFile {
        let mut files = self.files.iter_mut();
        files.find(|file| file.name == name).unwrap()
    }

    fn seen_by(&self, device: &DeviceId) -> PhoneJob {
        let own = self.device.as_ref() == Some(device);
        let files = self.files.iter().map(|file| Artifact {
            name: file.name,
            media_type: file.media_type,
            file: file.stamp(),
        });
        PhoneJob {
            own,
            client_request_id: self.request.clone().filter(|_| own),
            artifacts: files.collect(),
            ..self.job.clone()
        }
    }

    fn is_stopped(&self) -> bool {
        matches!(self.job.status, JobStatus::Error | JobStatus::Cancelled)
    }
}

pub struct FakeLibrary {
    state: Mutex<State>,
    /// Closed while a test wants the originals not to be read.
    gate: (Mutex<bool>, Condvar),
    /// Of every file.
    bytes_read: Arc<AtomicU64>,
}

struct Counted {
    content: Cursor<Shared>,
    bytes_read: Arc<AtomicU64>,
}

struct Shared(Arc<Vec<u8>>);

impl AsRef<[u8]> for Shared {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Read for Counted {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let read = self.content.read(buffer)?;
        self.bytes_read.fetch_add(read as u64, Ordering::Relaxed);
        Ok(read)
    }
}

impl Seek for Counted {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        self.content.seek(to)
    }
}

struct State {
    jobs: BTreeMap<JobId, FakeJob>,
    listeners: Vec<Sender<JobEvent>>,
    limits: PhoneLimits,
    free: Option<u64>,
    /// The next job is of this minute.
    next: u32,
    opened: Vec<(JobId, ArtifactName)>,
    examined: Vec<JobId>,
    received: Vec<Vec<u8>>,
    /// How many times somebody asked for every job.
    listed: usize,
    refuse_files: Option<PhoneError>,
}

impl FakeLibrary {
    pub fn new(jobs: impl IntoIterator<Item = FakeJob>) -> Arc<Self> {
        let jobs = jobs.into_iter().map(|job| (job.job.id.clone(), job));
        Arc::new(Self {
            state: Mutex::new(State {
                jobs: jobs.collect(),
                listeners: Vec::new(),
                limits: PhoneLimits::default(),
                free: Some(50 << 30),
                next: 0,
                opened: Vec::new(),
                examined: Vec::new(),
                received: Vec::new(),
                listed: 0,
                refuse_files: None,
            }),
            gate: (Mutex::new(true), Condvar::new()),
            bytes_read: Arc::default(),
        })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap()
    }

    pub fn free(&self, bytes: Option<u64>) {
        self.state().free = bytes;
    }

    pub fn limit(&self, limits: PhoneLimits) {
        self.state().limits = limits;
    }

    /// Of every file that arrives from now on.
    pub fn refuse_files(&self, error: Option<PhoneError>) {
        self.state().refuse_files = error;
    }

    /// Whether the originals can be read. Whoever opens one meanwhile waits.
    pub fn gate(&self, is_open: bool) {
        *self.gate.0.lock().unwrap() = is_open;
        self.gate.1.notify_all();
    }

    /// Which files were opened, in order.
    pub fn opened(&self) -> Vec<(JobId, ArtifactName)> {
        self.state().opened.clone()
    }

    pub fn bytes_read(&self) -> u64 {
        self.bytes_read.load(Ordering::Relaxed)
    }

    pub fn examined(&self) -> Vec<JobId> {
        self.state().examined.clone()
    }

    pub fn listed(&self) -> usize {
        self.state().listed
    }

    /// The content of the files that arrived.
    pub fn received(&self) -> Vec<Vec<u8>> {
        self.state().received.clone()
    }

    pub fn ids(&self) -> Vec<JobId> {
        self.state().jobs.keys().cloned().collect()
    }

    /// As if it had been done at the computer.
    pub fn put(&self, job: FakeJob) {
        let id = job.job.id.clone();
        let mut state = self.state();
        state.jobs.insert(id.clone(), job);
        state.tell(&JobEvent::Changed(id));
    }

    pub fn change(&self, id: &str, change: impl FnOnce(FakeJob) -> FakeJob) {
        let id: JobId = id.parse().unwrap();
        let job = self.state().jobs[&id].clone();
        self.put(change(job));
    }

    pub fn remove(&self, id: &str) {
        let id: JobId = id.parse().unwrap();
        let mut state = self.state();
        state.jobs.remove(&id).unwrap();
        state.tell(&JobEvent::Deleted(id));
    }

    /// Nobody will hear anything else.
    pub fn close(&self) {
        self.state().listeners.clear();
    }
}

impl State {
    fn tell(&mut self, event: &JobEvent) {
        self.listeners
            .retain(|listener| listener.send(event.clone()).is_ok());
    }

    fn own(&self, device: &DeviceId, id: &JobId) -> Result<&FakeJob, PhoneError> {
        let job = self.jobs.get(id).ok_or(PhoneError::UnknownJob)?;
        match job.device.as_ref() == Some(device) {
            true => Ok(job),
            false => Err(PhoneError::NotOwnJob),
        }
    }

    fn made_by(&self, request: &RequestKey) -> Option<&FakeJob> {
        self.jobs.values().find(|job| {
            job.device.as_ref() == Some(&request.device)
                && job.request.as_ref() == Some(&request.id)
        })
    }

    fn make(&mut self, request: &RequestKey, change: impl FnOnce(&mut FakeJob)) -> Made {
        self.next += 1;
        let id = JobId::new(20_261_010, 100_000 + 100 * self.next, 0xabcd);
        let mut job = FakeJob::link(id.as_str()).of(request.device.as_str(), request.id.as_str());
        change(&mut job);
        let shown = job.seen_by(&request.device);
        self.jobs.insert(id.clone(), job);
        self.tell(&JobEvent::Changed(id));
        Made {
            job: shown,
            is_new: true,
        }
    }
}

struct FakeNews(Receiver<JobEvent>);

impl JobNews for FakeNews {
    fn wait(&self, timeout: Duration) -> Option<Vec<JobEvent>> {
        match self.0.recv_timeout(timeout) {
            Ok(event) => Some([event].into_iter().chain(self.0.try_iter()).collect()),
            Err(RecvTimeoutError::Timeout) => Some(Vec::new()),
            Err(RecvTimeoutError::Disconnected) => None,
        }
    }
}

impl PhoneLibrary for FakeLibrary {
    fn library_id(&self) -> &str {
        LIBRARY
    }

    fn limits(&self) -> PhoneLimits {
        self.state().limits
    }

    fn free_bytes(&self) -> Option<u64> {
        self.state().free
    }

    fn jobs(&self, device: &DeviceId) -> Vec<PhoneJob> {
        let mut state = self.state();
        state.listed += 1;
        state.jobs.values().map(|job| job.seen_by(device)).collect()
    }

    fn job(&self, device: &DeviceId, id: &JobId) -> Result<PhoneJob, PhoneError> {
        let state = self.state();
        let job = state.jobs.get(id).ok_or(PhoneError::UnknownJob)?;
        Ok(job.seen_by(device))
    }

    fn requested(&self, request: &RequestKey) -> Result<PhoneJob, PhoneError> {
        let state = self.state();
        let job = state.made_by(request).ok_or(PhoneError::UnknownRequest)?;
        Ok(job.seen_by(&request.device))
    }

    fn open(&self, id: &JobId, name: ArtifactName) -> Result<ArtifactFile, PhoneError> {
        if name == ArtifactName::Original {
            let (is_open, changed) = &self.gate;
            let is_open = is_open.lock().unwrap();
            drop(changed.wait_while(is_open, |is_open| !*is_open).unwrap());
        }
        let mut state = self.state();
        state.opened.push((id.clone(), name));
        let job = state.jobs.get(id).ok_or(PhoneError::UnknownJob)?;
        if job.job.status != JobStatus::Done {
            return Err(PhoneError::ArtifactNotReady);
        }
        let mut files = job.files.iter();
        let file = files.find(|file| file.name == name);
        let file = file.ok_or(PhoneError::UnknownArtifact)?;
        let content = file.content.clone().ok_or(PhoneError::ArtifactNotReady)?;
        Ok(ArtifactFile {
            media_type: file.media_type,
            stamp: file.stamp().ok_or(PhoneError::ArtifactNotReady)?,
            content: Box::new(Counted {
                content: Cursor::new(Shared(content)),
                bytes_read: Arc::clone(&self.bytes_read),
            }),
        })
    }

    fn examine(&self, id: &JobId) -> Result<MediaFacts, PhoneError> {
        let mut state = self.state();
        state.examined.push(id.clone());
        let job = state.jobs.get_mut(id).ok_or(PhoneError::UnknownJob)?;
        let media = job.media.clone();
        if media.kind != MediaKind::None {
            job.job.media = Some(media.clone());
            state.tell(&JobEvent::Changed(id.clone()));
        }
        Ok(media)
    }

    fn offer(
        &self,
        request: &RequestKey,
        file: &FileOffer,
        reserved: u64,
    ) -> Result<Option<PhoneJob>, PhoneError> {
        let state = self.state();
        if file.name.contains(['/', '\\']) {
            return Err(PhoneError::InvalidRequest);
        }
        if !file.name.ends_with(".mp4") {
            return Err(PhoneError::UnsupportedType);
        }
        if let Some(job) = state.made_by(request) {
            return match job.offer.as_ref() == Some(file) {
                true => Ok(Some(job.seen_by(&request.device))),
                false => Err(PhoneError::KeyConflict),
            };
        }
        match (file.bytes, state.free) {
            (0, _) => Err(PhoneError::InvalidRequest),
            (bytes, _) if bytes > state.limits.max_bytes => Err(PhoneError::TooLarge),
            (bytes, Some(free)) if free < reserved + bytes + state.limits.min_free_bytes => {
                Err(PhoneError::NoSpace)
            }
            _ => Ok(None),
        }
    }

    fn add_file(&self, request: &RequestKey, file: ReceivedFile) -> Result<Made, PhoneError> {
        let mut state = self.state();
        if let Some(error) = state.refuse_files {
            return Err(error);
        }
        if let Some(job) = state.made_by(request) {
            return match job.offer.as_ref() == Some(&file.offer) {
                true => Ok(Made {
                    job: job.seen_by(&request.device),
                    is_new: false,
                }),
                false => Err(PhoneError::KeyConflict),
            };
        }
        // Moved and not copied, as the library does.
        let taken = file.path.with_extension("taken");
        fs::rename(&file.path, &taken).map_err(|_| PhoneError::ServerError)?;
        let content = fs::read(&taken).map_err(|_| PhoneError::ServerError)?;
        fs::remove_file(&taken).map_err(|_| PhoneError::ServerError)?;
        state.received.push(content);
        Ok(state.make(request, |job| {
            job.job.source = PhoneSource::Upload {
                file_name: file.offer.name.clone(),
            };
            job.job.title = Some(file.offer.name.trim_end_matches(".mp4").into());
            job.job.separate_dialogue = file.separate_dialogue.unwrap_or(true);
            job.offer = Some(file.offer);
        }))
    }

    fn add_link(&self, request: &RequestKey, link: &NewLink) -> Result<Made, PhoneError> {
        let mut state = self.state();
        let is_the_same = |job: &FakeJob| matches!(&job.job.source, PhoneSource::Link { url, .. } if *url == link.url);
        if let Some(job) = state.made_by(request) {
            return match is_the_same(job) {
                true => Ok(Made {
                    job: job.seen_by(&request.device),
                    is_new: false,
                }),
                false => Err(PhoneError::KeyConflict),
            };
        }
        let host = link.url.strip_prefix("https://");
        match host.ok_or(PhoneError::InvalidUrl)?.split('/').next() {
            Some("localhost") => return Err(PhoneError::RefusedAddress),
            Some("nowhere.example") => return Err(PhoneError::CannotCheckLink),
            _ => {}
        }
        Ok(state.make(request, |job| {
            job.job.source = PhoneSource::Link {
                url: link.url.clone(),
                site: Site::Other,
                audio_only: link.audio_only,
            };
            job.job.separate_dialogue = link.separate_dialogue.unwrap_or(true);
        }))
    }

    fn rerun(
        &self,
        request: &RequestKey,
        id: &JobId,
        audio_only: Option<bool>,
    ) -> Result<Made, PhoneError> {
        let mut state = self.state();
        if let Some(job) = state.made_by(request) {
            return match job.job.rerun_of.as_ref() == Some(id) {
                true => Ok(Made {
                    job: job.seen_by(&request.device),
                    is_new: false,
                }),
                false => Err(PhoneError::KeyConflict),
            };
        }
        let old = state.own(&request.device, id)?;
        if !old.is_stopped() {
            return Err(PhoneError::NotRerunnable);
        }
        let mut source = old.job.source.clone();
        match (&mut source, audio_only) {
            (_, None) => {}
            (PhoneSource::Link { audio_only, .. }, Some(wanted)) => *audio_only = wanted,
            _ => return Err(PhoneError::InvalidOption),
        }
        let made = state.make(request, |job| {
            job.job.source = source;
            job.job.rerun_of = Some(id.clone());
        });
        state.jobs.remove(id);
        state.tell(&JobEvent::Deleted(id.clone()));
        Ok(made)
    }

    fn cancel(&self, device: &DeviceId, id: &JobId) -> Result<PhoneJob, PhoneError> {
        let mut state = self.state();
        let job = state.own(device, id)?.clone();
        match job.job.status {
            JobStatus::Done => return Err(PhoneError::AlreadyFinished),
            JobStatus::Error | JobStatus::Cancelled => return Ok(job.seen_by(device)),
            JobStatus::Queued | JobStatus::Running => {}
        }
        let job = job.failed(ProblemCode::Cancelled, "The analysis was cancelled.");
        let shown = job.seen_by(device);
        state.jobs.insert(id.clone(), job);
        state.tell(&JobEvent::Changed(id.clone()));
        Ok(shown)
    }

    fn delete(&self, device: &DeviceId, id: &JobId) -> Result<(), PhoneError> {
        let mut state = self.state();
        if !state.own(device, id)?.is_stopped() {
            return Err(PhoneError::NotDeletable);
        }
        state.jobs.remove(id);
        state.tell(&JobEvent::Deleted(id.clone()));
        Ok(())
    }

    fn delete_finished(&self, library: &str, id: &JobId) -> Result<Deletion, PhoneError> {
        let mut state = self.state();
        if library != LIBRARY {
            return Err(PhoneError::LibraryChanged);
        }
        let Some(job) = state.jobs.get(id) else {
            return Ok(Deletion::AlreadyGone);
        };
        if job.job.status != JobStatus::Done {
            return Err(PhoneError::NotFinished);
        }
        let is_import = job.job.source == PhoneSource::Import;
        state.jobs.remove(id);
        state.tell(&JobEvent::Deleted(id.clone()));
        Ok(match is_import {
            true => Deletion::LeftTheList,
            false => Deletion::Deleted,
        })
    }

    fn subscribe(&self) -> Box<dyn JobNews> {
        let (sender, receiver) = channel();
        self.state().listeners.push(sender);
        Box::new(FakeNews(receiver))
    }

    fn reference(&self) -> Result<String, PhoneError> {
        Ok(r#"{"phenomena": [{"key": "flapping"}], "languages": ["en"]}"#.into())
    }
}
