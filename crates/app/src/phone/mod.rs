//! The library, for the phones paired with this computer: [`PhoneLibrary`] over [`Library`].
//!
//! What a phone may do is decided here and in no other place. [`Library`] does what it is told by
//! whoever is at the computer; this asks first whose the job is and in what state.

mod document;
mod job;
mod names;

use std::{
    fmt,
    fs::File,
    io,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use pt_domain::{
    job::{AnalysisOptions, JobEvent, JobId, JobStatus},
    ports::{
        MediaInspector, NameResolver, PhoneLibrary, PhoneLimits,
        phone_library::{
            ArtifactFile, ArtifactName, Deletion, DeviceId, FileOffer, JobNews, Made, MediaFacts,
            NewLink, PhoneError, PhoneJob, ReceivedFile, RequestKey,
        },
    },
    web::{LinkError, WebLink},
};

use crate::{
    library::{
        Job, KnownMedia, Library, LibraryError, NewJob, NewMedia, Request, Source, Subscription,
    },
    reference::reference,
};

pub struct PhoneAccess {
    library: Arc<Library>,
    names: Arc<dyn NameResolver>,
    inspector: Arc<dyn MediaInspector>,
    limits: PhoneLimits,
    /// Between looking for the job of a request and making it, or taking one away.
    changing: Mutex<()>,
}

impl fmt::Debug for PhoneAccess {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PhoneAccess")
            .field("limits", &self.limits)
            .finish_non_exhaustive()
    }
}

impl PhoneAccess {
    pub fn new(
        library: Arc<Library>,
        names: Arc<dyn NameResolver>,
        inspector: Arc<dyn MediaInspector>,
    ) -> Self {
        Self {
            library,
            names,
            inspector,
            // Those that the queue gives to the downloads of phones.
            limits: PhoneLimits::default(),
            changing: Mutex::default(),
        }
    }

    fn changing(&self) -> MutexGuard<'_, ()> {
        // It protects no data that a panic could leave half changed.
        self.changing.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn get(&self, id: &JobId) -> Result<Job, PhoneError> {
        self.library.get(id).ok_or(PhoneError::UnknownJob)
    }

    fn own(&self, device: &DeviceId, id: &JobId) -> Result<Job, PhoneError> {
        let job = self.get(id)?;
        match job::is_own(device, &job) {
            true => Ok(job),
            false => Err(PhoneError::NotOwnJob),
        }
    }

    fn seen(&self, device: &DeviceId, job: Job) -> PhoneJob {
        job::seen_by(device, &self.library, job)
    }

    /// The job that a request made, if it is what is asked for now.
    fn made_before(
        &self,
        request: &RequestKey,
        is_the_same: impl FnOnce(&Job) -> bool,
    ) -> Result<Option<Made>, PhoneError> {
        match self.library.made_by(&to_library(request)) {
            None => Ok(None),
            Some(job) if is_the_same(&job) => Ok(Some(Made {
                job: self.seen(&request.device, job),
                is_new: false,
            })),
            Some(_) => Err(PhoneError::KeyConflict),
        }
    }

    fn made_now(
        &self,
        request: &RequestKey,
        made: Result<Job, LibraryError>,
    ) -> Result<Made, PhoneError> {
        made.map(|job| Made {
            job: self.seen(&request.device, job),
            is_new: true,
        })
        .map_err(refusal)
    }

    fn check(&self, link: &WebLink) -> Result<(), PhoneError> {
        link.check(&*self.names).map_err(|error| match error {
            LinkError::Invalid => PhoneError::InvalidUrl,
            LinkError::Refused => PhoneError::RefusedAddress,
            LinkError::Unresolved => PhoneError::CannotCheckLink,
        })
    }
}

impl PhoneLibrary for PhoneAccess {
    fn library_id(&self) -> &str {
        self.library.id()
    }

    fn limits(&self) -> PhoneLimits {
        self.limits
    }

    fn free_bytes(&self) -> Option<u64> {
        fs4::available_space(self.library.root())
            .inspect_err(|error| tracing::warn!(%error, "the free space is not known"))
            .ok()
    }

    fn jobs(&self, device: &DeviceId) -> Vec<PhoneJob> {
        let mut jobs = self.library.list();
        jobs.sort_by(|a, b| a.id.cmp(&b.id));
        jobs.into_iter().map(|job| self.seen(device, job)).collect()
    }

    fn job(&self, device: &DeviceId, id: &JobId) -> Result<PhoneJob, PhoneError> {
        Ok(self.seen(device, self.get(id)?))
    }

    fn requested(&self, request: &RequestKey) -> Result<PhoneJob, PhoneError> {
        let made = self.made_before(request, |_| true)?;
        Ok(made.ok_or(PhoneError::UnknownRequest)?.job)
    }

    fn open(&self, id: &JobId, name: ArtifactName) -> Result<ArtifactFile, PhoneError> {
        let job = self.get(id)?;
        if job.status() != JobStatus::Done {
            return Err(PhoneError::ArtifactNotReady);
        }
        let (_, path) = job::artifacts(&self.library, &job)
            .into_iter()
            .find(|(listed, _)| *listed == name)
            .ok_or(PhoneError::UnknownArtifact)?;
        let path = path.ok_or(PhoneError::ArtifactNotReady)?;
        // Of the open file and not of its name, which may be of another by now.
        let opened = File::open(path).and_then(|file| Ok((file.metadata()?, file)));
        let (metadata, file) = opened.map_err(|error| {
            // It may have been deleted since the first line.
            if self.library.get(id).is_none() {
                return PhoneError::UnknownJob;
            }
            tracing::warn!(%id, %error, "a phone could not have a file");
            PhoneError::ArtifactNotReady
        })?;
        let content = match name {
            ArtifactName::Analysis => document::cleaned(file).map_err(|error| {
                tracing::warn!(%id, %error, "a phone could not have an analysis");
                PhoneError::ArtifactNotReady
            })?,
            _ => Box::new(file),
        };
        Ok(ArtifactFile {
            media_type: job::media_type(name, &job),
            stamp: job::stamp(&metadata).ok_or(PhoneError::ArtifactNotReady)?,
            content,
        })
    }

    fn examine(&self, id: &JobId) -> Result<MediaFacts, PhoneError> {
        let job = self.get(id)?;
        if job.status() != JobStatus::Done {
            return Err(PhoneError::NotFinished);
        }
        if let Some(facts) = job::known_facts(&self.library, &job) {
            return Ok(facts);
        }
        let otherwise = MediaFacts::unknown(job::kind_by_name(&job));
        let Some(media) = self.library.media(id) else {
            return Ok(otherwise);
        };
        let examined = std::fs::metadata(&media.path)
            .map(|file| file.len())
            .map_err(|error| error.to_string())
            .and_then(|bytes| {
                let facts = self.inspector.inspect(&media.path);
                facts
                    .map(|facts| KnownMedia { bytes, facts })
                    .map_err(|error| error.to_string())
            });
        match examined {
            Ok(known) => {
                self.library.keep_facts(id, &known);
                Ok(known.facts)
            }
            // Not kept: it can be asked again once there is something to look with.
            Err(error) => {
                tracing::warn!(%id, error, "the media of a job was not examined");
                Ok(otherwise)
            }
        }
    }

    fn offer(
        &self,
        request: &RequestKey,
        file: &FileOffer,
        reserved: u64,
    ) -> Result<Option<PhoneJob>, PhoneError> {
        let name = names::kept(&file.name)?;
        if let Some(made) = self.made_before(request, |job| is_upload_of(job, &name, file))? {
            return Ok(Some(made.job));
        }
        match file.bytes {
            0 => return Err(PhoneError::InvalidRequest),
            bytes if bytes > self.limits.max_bytes => return Err(PhoneError::TooLarge),
            _ => {}
        }
        let needed = [reserved, file.bytes, self.limits.min_free_bytes]
            .into_iter()
            .fold(0, u64::saturating_add);
        match self.free_bytes() {
            Some(free) if free < needed => Err(PhoneError::NoSpace),
            _ => Ok(None),
        }
    }

    fn add_file(&self, request: &RequestKey, file: ReceivedFile) -> Result<Made, PhoneError> {
        let name = names::kept(&file.offer.name)?;
        let _changing = self.changing();
        let made = self.made_before(request, |job| is_upload_of(job, &name, &file.offer))?;
        if let Some(made) = made {
            return Ok(made);
        }
        let new = NewJob {
            media: NewMedia::Received {
                path: file.path,
                name,
                bytes: file.offer.bytes,
                sha256: hexadecimal(&file.offer.sha256),
            },
            options: options(file.separate_dialogue),
            request: to_library(request),
        };
        self.made_now(request, self.library.create(new))
    }

    fn add_link(&self, request: &RequestKey, link: &NewLink) -> Result<Made, PhoneError> {
        let url = link.url.trim();
        let is_the_same = |job: &Job| {
            job.rerun_of.is_none()
                && matches!(&job.source, Source::Link { url: its, .. } if its == url)
        };
        if let Some(made) = self.made_before(request, is_the_same)? {
            return Ok(made);
        }
        // It may take seconds, in which other phones can go on.
        self.check(&WebLink::parse(url).map_err(|_| PhoneError::InvalidUrl)?)?;
        let _changing = self.changing();
        if let Some(made) = self.made_before(request, is_the_same)? {
            return Ok(made);
        }
        let new = NewJob {
            media: NewMedia::Link {
                url: url.to_owned(),
                audio_only: link.audio_only,
            },
            options: options(link.separate_dialogue),
            request: to_library(request),
        };
        self.made_now(request, self.library.create(new))
    }

    fn rerun(
        &self,
        request: &RequestKey,
        id: &JobId,
        audio_only: Option<bool>,
    ) -> Result<Made, PhoneError> {
        // First: the answer that a phone lost took the old job away.
        let is_the_same = |job: &Job| job.rerun_of.as_ref() == Some(id);
        if let Some(made) = self.made_before(request, is_the_same)? {
            return Ok(made);
        }
        let old = self.own(&request.device, id)?;
        if !job::is_stopped(old.status()) {
            return Err(PhoneError::NotRerunnable);
        }
        match &old.source {
            Source::Link { url, .. } => {
                // It was accepted once, by the rules of then.
                let link = WebLink::parse(url).map_err(|_| PhoneError::RefusedAddress)?;
                self.check(&link)?;
            }
            _ if audio_only.is_some() => return Err(PhoneError::InvalidOption),
            _ => {}
        }
        let _changing = self.changing();
        if let Some(made) = self.made_before(request, is_the_same)? {
            return Ok(made);
        }
        let made = self
            .library
            .rerun_with(id, &to_library(request), audio_only);
        self.made_now(request, made)
    }

    fn cancel(&self, device: &DeviceId, id: &JobId) -> Result<PhoneJob, PhoneError> {
        let mut job = self.own(device, id)?;
        if matches!(job.status(), JobStatus::Queued | JobStatus::Running) {
            job = self.library.cancel(id).map_err(refusal)?;
        }
        // It may have finished just before being told.
        match job.status() {
            JobStatus::Done => Err(PhoneError::AlreadyFinished),
            _ => Ok(self.seen(device, job)),
        }
    }

    fn delete(&self, device: &DeviceId, id: &JobId) -> Result<(), PhoneError> {
        let _changing = self.changing();
        match self.own(device, id)?.status() {
            status if job::is_stopped(status) => self.library.delete(id).map_err(refusal),
            _ => Err(PhoneError::NotDeletable),
        }
    }

    fn delete_finished(&self, library: &str, id: &JobId) -> Result<Deletion, PhoneError> {
        if library != self.library.id() {
            return Err(PhoneError::LibraryChanged);
        }
        let Some(job) = self.library.get(id) else {
            return Ok(Deletion::AlreadyGone);
        };
        if job.status() != JobStatus::Done {
            return Err(PhoneError::NotFinished);
        }
        match self.library.delete(id) {
            Ok(()) if matches!(job.source, Source::Folder(_)) => Ok(Deletion::LeftTheList),
            Ok(()) => Ok(Deletion::Deleted),
            Err(LibraryError::NotFound) => Ok(Deletion::AlreadyGone),
            Err(error) => Err(refusal(error)),
        }
    }

    fn subscribe(&self) -> Box<dyn JobNews> {
        Box::new(self.library.subscribe())
    }

    fn reference(&self) -> Result<String, PhoneError> {
        serde_json::to_string(&reference()).map_err(|error| {
            tracing::error!(%error, "the reference texts could not be written");
            PhoneError::ServerError
        })
    }
}

impl JobNews for Subscription {
    fn wait(&self, timeout: Duration) -> Option<Vec<JobEvent>> {
        self.wait_timeout(timeout)
    }
}

fn to_library(request: &RequestKey) -> Request {
    Request {
        device_id: Some(request.device.as_str().to_owned()),
        client_request_id: Some(request.id.as_str().to_owned()),
    }
}

fn options(separate_dialogue: Option<bool>) -> AnalysisOptions {
    let defaults = AnalysisOptions::default();
    AnalysisOptions {
        separate_dialogue: separate_dialogue.unwrap_or(defaults.separate_dialogue),
        ..defaults
    }
}

fn is_upload_of(job: &Job, name: &str, file: &FileOffer) -> bool {
    let Source::Upload { bytes, sha256 } = &job.source else {
        return false;
    };
    let hash = hexadecimal(&file.sha256);
    job.rerun_of.is_none()
        && job.name == name
        && bytes.is_none_or(|bytes| bytes == file.bytes)
        && sha256
            .as_ref()
            .is_none_or(|its| its.eq_ignore_ascii_case(&hash))
}

fn hexadecimal(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn refusal(error: LibraryError) -> PhoneError {
    match error {
        LibraryError::NotFound => PhoneError::UnknownJob,
        LibraryError::SourceGone => PhoneError::SourceGone,
        LibraryError::NotRerunnable => PhoneError::NotRerunnable,
        LibraryError::NotALink => PhoneError::InvalidUrl,
        LibraryError::NotMedia => PhoneError::UnsupportedType,
        LibraryError::Storage(error) if is_full(&error) => PhoneError::NoSpace,
        LibraryError::SourceMissing
        | LibraryError::NotAnAnalysis
        | LibraryError::NotReady(_)
        | LibraryError::Storage(_) => {
            tracing::error!(%error, "what a phone asked for could not be done");
            PhoneError::ServerError
        }
    }
}

fn is_full(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::StorageFull | io::ErrorKind::QuotaExceeded
    )
}
