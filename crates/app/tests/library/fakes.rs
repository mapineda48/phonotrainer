//! A library in a temporary folder, and equipment whose behavior is in the name of what it gets:
//!
//! | The name has | It |
//! |---|---|
//! | `slow` | goes on until [`Fake::release`], or until it is cancelled |
//! | `broken` | fails |
//! | `panics` | panics |
//!
//! A link may also have the reason why its download is refused, as [`Fake::download`] reads it.

use std::{
    collections::BTreeSet,
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use pt_app::{
    index::{IndexError, LibraryIndex},
    library::{
        Analyze, Component, Equipment, Job, JobState, Library, Needs, NewJob, NewMedia, NotReady,
        Request,
    },
    pipeline::{AnalysisMonitor, AnalyzeError, Failure},
    store::{AnalysisFolder, Track},
};
use pt_domain::{
    Analysis,
    job::{AnalysisOptions, JobId, JobStatus, Progress, Stage},
    ports::{DownloadError, DownloadRequest, MediaDownloader, Monitor, PhoneLimits, PortError},
};
use serde_json::json;
use tempfile::TempDir;

const PATIENCE: Duration = Duration::from_secs(20);

#[derive(Clone, Debug, Default)]
pub(crate) struct Fake(Arc<Inner>);

#[derive(Debug, Default)]
struct Inner {
    released: AtomicBool,
    missing: AtomicBool,
    analyzers: AtomicUsize,
    downloads: AtomicUsize,
    /// The names of what was analyzed, in order.
    analyzed: Mutex<Vec<String>>,
    /// Of each download, in order.
    limits: Mutex<Vec<Option<PhoneLimits>>>,
}

impl Fake {
    pub(crate) fn release(&self) {
        self.0.released.store(true, Ordering::Relaxed);
    }

    /// A tool is missing, or no longer.
    pub(crate) fn lack(&self, missing: bool) {
        self.0.missing.store(missing, Ordering::Relaxed);
    }

    /// How many times the engines were loaded.
    pub(crate) fn analyzers(&self) -> usize {
        self.0.analyzers.load(Ordering::Relaxed)
    }

    pub(crate) fn downloads(&self) -> usize {
        self.0.downloads.load(Ordering::Relaxed)
    }

    /// Whether each download had limits, in order.
    pub(crate) fn limited(&self) -> Vec<bool> {
        let limits = self.0.limits.lock().unwrap();
        limits.iter().map(Option::is_some).collect()
    }

    pub(crate) fn analyzed(&self) -> Vec<String> {
        self.0.analyzed.lock().unwrap().clone()
    }

    /// Goes on while the name says so.
    fn go_on(&self, name: &str, is_cancelled: &dyn Fn() -> bool) -> Result<(), PortError> {
        loop {
            if is_cancelled() {
                return Err(PortError::Cancelled);
            }
            if !name.contains("slow") || self.0.released.load(Ordering::Relaxed) {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(5));
        }
    }
}

impl Equipment for Fake {
    fn check(&self, _: &Needs<'_>) -> Result<(), NotReady> {
        if self.0.missing.load(Ordering::Relaxed) {
            return Err(NotReady::Missing(vec![Component {
                id: "ffmpeg".into(),
                name: "FFmpeg".into(),
                size: 90_000_000,
            }]));
        }
        Ok(())
    }

    fn analyzer(&self) -> Result<Box<dyn Analyze>, PortError> {
        self.0.analyzers.fetch_add(1, Ordering::Relaxed);
        Ok(Box::new(self.clone()))
    }

    fn downloader(&self) -> Result<Box<dyn MediaDownloader>, PortError> {
        Ok(Box::new(self.clone()))
    }
}

impl Analyze for Fake {
    fn analyze(
        &mut self,
        source: &Path,
        options: &AnalysisOptions,
        folder: &AnalysisFolder,
        monitor: &dyn AnalysisMonitor,
    ) -> Result<Analysis, AnalyzeError> {
        let name = source.file_name().unwrap().to_str().unwrap();
        self.0.analyzed.lock().unwrap().push(name.to_owned());
        let step = |stage, fraction| monitor.progress(Progress { stage, fraction });
        let failed = |stage, reason: PortError| match reason {
            PortError::Cancelled => AnalyzeError::Cancelled,
            reason => AnalyzeError::Failed {
                stage,
                reason: Failure::Engine(reason),
            },
        };
        step(Stage::ExtractAudio, None);
        // What a real analysis leaves behind when its process ends.
        let partial = folder.document().with_file_name("audio.wav.x1.partial");
        fs::write(&partial, "half a sound").unwrap();
        step(Stage::Transcribe, None);
        step(Stage::Transcribe, Some(0.5));
        self.go_on(name, &|| monitor.is_cancelled())
            .map_err(|error| failed(Stage::Transcribe, error))?;
        if name.contains("broken") {
            let secret = PortError::failed("whisper: C:\\Users\\somebody", "exit code 3"); // hygiene: test-vector
            return Err(failed(Stage::Transcribe, secret));
        }
        assert!(!name.contains("panics"), "as it was told");
        step(Stage::Save, None);
        fs::remove_file(partial).unwrap();
        Ok(write_analysis(folder, name, options.separate_dialogue))
    }
}

impl MediaDownloader for Fake {
    fn download(
        &self,
        request: &DownloadRequest<'_>,
        monitor: &dyn Monitor,
    ) -> Result<PathBuf, DownloadError> {
        fs::create_dir_all(request.directory).unwrap();
        self.0.limits.lock().unwrap().push(request.limits);
        monitor.progress(0.25);
        let reason = || PortError::failed("yt-dlp did not finish", "C:\\Users\\somebody"); // hygiene: test-vector
        for (sign, error) in [
            ("refused", DownloadError::RefusedAddress),
            ("too-long", DownloadError::TooLong),
            ("no-space", DownloadError::NoSpace),
            ("unsupported", DownloadError::UnsupportedSite(reason())),
            ("private", DownloadError::VideoUnavailable(reason())),
            ("unreachable", DownloadError::Network(reason())),
            ("live", DownloadError::LiveStream),
        ] {
            if request.url.contains(sign) {
                return Err(error);
            }
        }
        if request.url.contains("playlist") {
            return Err(DownloadError::Playlist);
        }
        if request.url.contains("broken") {
            return Err(PortError::failed("yt-dlp did not finish", "HTTP 403").into());
        }
        if request.url.contains("changed") {
            let reason = PortError::failed("yt-dlp did not finish", "HTTP 403");
            return Err(DownloadError::SiteChanged(reason));
        }
        let piece = request.directory.join("A title.mp4.part");
        fs::write(piece, "a piece").unwrap();
        self.go_on(request.url, &|| monitor.is_cancelled())?;
        self.0.downloads.fetch_add(1, Ordering::Relaxed);
        let last = request.url.rsplit('/').next().unwrap();
        let file = request.directory.join(format!("A title {last}.mp4"));
        fs::write(&file, "a video").unwrap();
        Ok(file)
    }
}

/// Two phrases of five words, and the audio they were in.
pub(crate) fn write_analysis(folder: &AnalysisFolder, source: &str, dialogue: bool) -> Analysis {
    let word = json!({"word": "that", "start": 0.0, "end": 0.2});
    let document = json!({
        "meta": {
            "source": source,
            "duration": 3.0,
            "language": "en",
            "phonotrainer_version": "0.2.0",
            "rules_version": 7,
            "phone_engine": "timit61",
            "models": {"asr": "whisper", "phones": "timit61", "alignment": "ctc"},
            "dialogue_separation": {"applied": dialogue},
        },
        "summary": {"phenomena_counts": {"flapping": 2}},
        "segments": [],
        "words_of_this_test": [word],
    });
    let analysis: Analysis = serde_json::from_value(document.clone()).unwrap();
    fs::write(folder.document(), document.to_string()).unwrap();
    fs::write(folder.track(Track::Mix), "sound").unwrap();
    if dialogue {
        fs::write(folder.track(Track::Dialogue), "speech").unwrap();
    }
    analysis
}

/// An index in memory that can be told to fail.
#[derive(Clone, Debug, Default)]
pub(crate) struct FakeIndex(Arc<InnerIndex>);

#[derive(Debug, Default)]
struct InnerIndex {
    jobs: Mutex<BTreeSet<JobId>>,
    calls: AtomicUsize,
    broken: AtomicBool,
    panics: AtomicBool,
}

impl FakeIndex {
    pub(crate) fn breaks(&self) {
        self.0.broken.store(true, Ordering::Relaxed);
    }

    pub(crate) fn panics(&self) {
        self.0.panics.store(true, Ordering::Relaxed);
    }

    pub(crate) fn loses_everything(&self) {
        self.0.jobs.lock().unwrap().clear();
    }

    pub(crate) fn holds(&self) -> Vec<JobId> {
        self.0.jobs.lock().unwrap().iter().cloned().collect()
    }

    /// How many analyses it was given, repeated ones included.
    pub(crate) fn calls(&self) -> usize {
        self.0.calls.load(Ordering::Relaxed)
    }

    fn answer(&self) -> Result<(), IndexError> {
        assert!(!self.0.panics.load(Ordering::Relaxed), "as it was told");
        match self.0.broken.load(Ordering::Relaxed) {
            true => Err(IndexError("the disk is full".into())),
            false => Ok(()),
        }
    }
}

impl LibraryIndex for FakeIndex {
    fn index(&self, job: &JobId, _: &AnalysisFolder, _: &Analysis) -> Result<(), IndexError> {
        self.0.calls.fetch_add(1, Ordering::Relaxed);
        self.answer()?;
        self.0.jobs.lock().unwrap().insert(job.clone());
        Ok(())
    }

    fn forget(&self, job: &JobId) -> Result<(), IndexError> {
        self.answer()?;
        self.0.jobs.lock().unwrap().remove(job);
        Ok(())
    }

    fn jobs(&self) -> Result<BTreeSet<JobId>, IndexError> {
        self.answer()?;
        Ok(self.0.jobs.lock().unwrap().clone())
    }
}

/// A folder with a library in `library` and some media next to it.
pub(crate) struct Place {
    folder: TempDir,
    pub(crate) fake: Fake,
    pub(crate) index: FakeIndex,
}

impl Place {
    pub(crate) fn new() -> Self {
        Self {
            folder: tempfile::tempdir().unwrap(),
            fake: Fake::default(),
            index: FakeIndex::default(),
        }
    }

    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub(crate) fn root(&self) -> PathBuf {
        self.path("library")
    }

    pub(crate) fn open(&self) -> Library {
        open(&self.root(), &self.fake, &self.index)
    }

    /// A media file, which is made here if it is missing.
    pub(crate) fn file(&self, name: &str) -> NewJob {
        let path = self.path(name);
        fs::write(&path, "media").unwrap();
        a_file(&path)
    }

    /// The folder of an analysis made elsewhere.
    pub(crate) fn analysis(&self, name: &str) -> PathBuf {
        let folder = self.path(name);
        fs::create_dir_all(&folder).unwrap();
        write_analysis(&AnalysisFolder::new(&folder), "clip.mp4", true);
        folder
    }
}

pub(crate) fn open(root: &Path, fake: &Fake, index: &FakeIndex) -> Library {
    let library = Library::open(root, Arc::new(fake.clone())).unwrap();
    library.set_index(Arc::new(index.clone()));
    library
}

pub(crate) fn a_file(path: &Path) -> NewJob {
    NewJob {
        media: NewMedia::File(path.to_owned()),
        options: AnalysisOptions::default(),
        request: Request::default(),
    }
}

pub(crate) fn a_link(url: &str) -> NewJob {
    NewJob {
        media: NewMedia::Link {
            url: url.to_owned(),
            audio_only: false,
        },
        options: AnalysisOptions::default(),
        request: Request::default(),
    }
}

/// Waits for something that another thread does.
pub(crate) fn until(what: &str, mut happens: impl FnMut() -> bool) {
    let start = Instant::now();
    while !happens() {
        assert!(start.elapsed() < PATIENCE, "never: {what}");
        thread::sleep(Duration::from_millis(5));
    }
}

/// Waits until a job is as said.
pub(crate) fn wait_for(library: &Library, id: &JobId, is: impl Fn(&JobState) -> bool) -> Job {
    let start = Instant::now();
    loop {
        let job = library.get(id).unwrap();
        if is(&job.state) {
            return job;
        }
        assert!(start.elapsed() < PATIENCE, "still {:?}", job.state);
        thread::sleep(Duration::from_millis(5));
    }
}

/// Waits until a job ends, well or badly.
pub(crate) fn finished(library: &Library, id: &JobId) -> Job {
    wait_for(library, id, |state| {
        !matches!(state.status(), JobStatus::Queued | JobStatus::Running)
    })
}

/// Waits until a slow job is where it stays.
pub(crate) fn at_work(library: &Library, id: &JobId) -> Job {
    wait_for(library, id, |state| match state {
        JobState::Running { progress, .. } => progress.fraction.is_some(),
        _ => false,
    })
}
