//! The application behind the window: the open library, the components and what the user chose.

use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError},
    thread,
    time::Duration,
};

use pt_app::{
    corpus::Corpus,
    library::{Equipment, JobEvent, Library, accepts},
};
use pt_assets::Store;
use pt_domain::job::{JobId, JobStatus};

use crate::{
    components::{Change, Components},
    error::{CommandError, ErrorCode},
    events::{Announcement, JobsMessage},
    jobs::JobView,
    library_info::LibraryInfo,
    media::{MediaLibrary, Track},
    picked::Picks,
    settings::{Folders, Settings},
};

/// The list is not redrawn more often than this, however fast an engine reports.
const PAUSE_BETWEEN_CHANGES: Duration = Duration::from_millis(50);

type Announcer = Box<dyn Fn(Announcement) + Send + Sync>;

/// A library and its index.
#[derive(Clone, Debug)]
pub(crate) struct OpenLibrary {
    pub(crate) library: Arc<Library>,
    /// Its file is opened when it is first needed, so there is always one, even if it can only
    /// answer that something is wrong with it.
    pub(crate) corpus: Arc<Corpus>,
}

pub(crate) struct AppState {
    pub(crate) folders: Folders,
    pub(crate) components: Arc<Components>,
    pub(crate) picks: Picks,
    equipment: Arc<dyn Equipment>,
    /// Locked for as long as it takes to change of library.
    settings: Mutex<Settings>,
    library: Mutex<Result<OpenLibrary, CommandError>>,
    /// Held from reading something to sending it, so that what is sent last is what is true.
    sending: Mutex<()>,
    announcer: OnceLock<Announcer>,
}

impl AppState {
    /// Opens the library the user had. If that cannot be, the application starts without one and
    /// says why.
    pub(crate) fn new(folders: Folders, store: Store, equipment: Arc<dyn Equipment>) -> Self {
        let settings = Settings::read(&folders.settings());
        let library = open(&folders, &settings, &equipment);
        Self {
            folders,
            components: Arc::new(Components::new(store)),
            picks: Picks::default(),
            equipment,
            settings: Mutex::new(settings),
            library: Mutex::new(library),
            sending: Mutex::default(),
            announcer: OnceLock::new(),
        }
    }

    /// From now on `announcer` hears what changes.
    pub(crate) fn start(self: &Arc<Self>, announcer: Announcer) {
        if self.announcer.set(announcer).is_err() {
            return;
        }
        if let Ok(library) = self.library() {
            self.follow(&library);
        }
    }

    pub(crate) fn announce(&self, news: Announcement) {
        if let Some(announcer) = self.announcer.get() {
            announcer(news);
        }
    }

    pub(crate) fn library(&self) -> Result<Arc<Library>, CommandError> {
        Ok(self.open_library()?.library)
    }

    pub(crate) fn open_library(&self) -> Result<OpenLibrary, CommandError> {
        lock(&self.library).clone()
    }

    pub(crate) fn library_info(&self) -> LibraryInfo {
        // Not while it is being changed.
        let settings = lock(&self.settings);
        self.info(&settings)
    }

    fn info(&self, settings: &Settings) -> LibraryInfo {
        let path = settings.library.clone();
        LibraryInfo {
            is_usual: path.is_none(),
            path: path
                .unwrap_or_else(|| self.folders.library())
                .to_string_lossy()
                .into_owned(),
            problem: self.library().err(),
        }
    }

    /// Sends the whole list of jobs.
    pub(crate) fn send_jobs(&self) {
        let _sending = lock(&self.sending);
        let jobs = match self.library() {
            Ok(library) => {
                let jobs = library.list().into_iter();
                jobs.map(|job| JobView::new(&library, job)).collect()
            }
            Err(_) => Vec::new(),
        };
        self.announce(Announcement::Jobs(JobsMessage::Snapshot { jobs }));
    }

    /// Changes to the library of another folder, or to the usual one, and remembers it. If it
    /// cannot be opened, everything stays as it was.
    pub(crate) fn change_library(
        self: &Arc<Self>,
        folder: Option<PathBuf>,
    ) -> Result<LibraryInfo, CommandError> {
        let mut settings = lock(&self.settings);
        let folder = folder.filter(|folder| !is_same(folder, &self.folders.library()));
        if let Ok(library) = self.library() {
            let wanted = folder.clone().unwrap_or_else(|| self.folders.library());
            if is_same(&wanted, library.root()) {
                return Ok(self.info(&settings));
            }
            let is_active = |status| matches!(status, JobStatus::Queued | JobStatus::Running);
            if library.list().iter().any(|job| is_active(job.status())) {
                return Err(CommandError::new(
                    ErrorCode::Busy,
                    "An analysis is running or waiting. Let it finish, or cancel it, and try again.",
                ));
            }
        }
        if let Some(folder) = &folder {
            let accepted = accepts(folder)
                .map_err(|error| CommandError::storage("That folder cannot be read.", &error))?;
            if !accepted {
                return Err(CommandError::new(
                    ErrorCode::NotALibrary,
                    "That folder has other things in it. Choose an empty one, or one that already \
                     holds a PhonoTrainer library.",
                ));
            }
        }
        let mut wanted = settings.clone();
        wanted.library = folder;
        let open = open(&self.folders, &wanted, &self.equipment)?;
        let library = Arc::clone(&open.library);
        wanted
            .write(&self.folders.settings())
            .map_err(|error| CommandError::storage("The settings could not be saved.", &error))?;
        *settings = wanted;
        // The one that was open closes at the end, once nobody uses it.
        let _before = std::mem::replace(&mut *lock(&self.library), Ok(open));
        let info = self.info(&settings);
        self.announce(Announcement::Library(info.clone()));
        self.send_jobs();
        self.follow(&library);
        Ok(info)
    }

    /// Tries again to open the library, if it is not open.
    pub(crate) fn reopen_library(self: &Arc<Self>) -> LibraryInfo {
        let settings = lock(&self.settings);
        if self.library().is_err() {
            *lock(&self.library) = open(&self.folders, &settings, &self.equipment);
            if let Ok(library) = self.library() {
                self.follow(&library);
            }
            self.announce(Announcement::Library(self.info(&settings)));
            self.send_jobs();
        }
        self.info(&settings)
    }

    /// Before the process ends, which it does without dropping anything: the engines, and the
    /// libraries of the system they loaded, have to go in their order.
    pub(crate) fn close(&self) {
        if let Ok(library) = self.library() {
            library.close();
        }
    }

    /// Installs components, telling how it goes.
    pub(crate) fn install(self: &Arc<Self>, ids: &[String]) -> Result<(), CommandError> {
        self.components
            .install(ids, self.tell_changes())
            .map_err(|error| CommandError::storage("The download could not start.", &error))
    }

    /// Looks for a later yt-dlp and installs it, telling how it goes.
    pub(crate) fn update_yt_dlp(self: &Arc<Self>) -> Result<(), CommandError> {
        self.components
            .update_yt_dlp(self.tell_changes())
            .map_err(|error| CommandError::storage("The download could not start.", &error))
    }

    fn tell_changes(self: &Arc<Self>) -> impl Fn(Change) + Send + Sync + 'static {
        let state = Arc::clone(self);
        move |change| {
            if change == Change::Installed
                && let Ok(library) = state.library()
            {
                library.equipment_changed();
            }
            state.send_components();
        }
    }

    pub(crate) fn send_components(&self) {
        let _sending = lock(&self.sending);
        self.announce(Announcement::Components(self.components.list()));
    }

    /// Sends what happens in a library until it closes or another takes its place.
    fn follow(self: &Arc<Self>, library: &Arc<Library>) {
        let changes = library.subscribe();
        // Weak, or this thread would keep open the library whose end it waits for.
        let (state, library) = (Arc::downgrade(self), Arc::downgrade(library));
        let started = thread::Builder::new()
            .name("changes".to_owned())
            .spawn(move || {
                while let Some(events) = changes.wait() {
                    let (Some(state), Some(library)) = (state.upgrade(), library.upgrade()) else {
                        return;
                    };
                    if !state.forward(&library, events) {
                        return;
                    }
                    drop((state, library));
                    thread::sleep(PAUSE_BETWEEN_CHANGES);
                }
            });
        if let Err(error) = started {
            tracing::error!(%error, "the interface will not hear about the jobs");
        }
    }

    /// False once another library has taken the place of this one.
    fn forward(&self, library: &Arc<Library>, events: Vec<JobEvent>) -> bool {
        let _sending = lock(&self.sending);
        if !self.library().is_ok_and(|now| Arc::ptr_eq(&now, library)) {
            return false;
        }
        for event in events {
            let message = match event {
                JobEvent::Deleted(id) => JobsMessage::Deleted { id },
                JobEvent::Changed(id) => match library.get(&id) {
                    Some(job) => JobsMessage::Job {
                        job: Box::new(JobView::new(library, job)),
                    },
                    // Its deletion is on its way.
                    None => continue,
                },
            };
            self.announce(Announcement::Jobs(message));
        }
        true
    }
}

fn open(
    folders: &Folders,
    settings: &Settings,
    equipment: &Arc<dyn Equipment>,
) -> Result<OpenLibrary, CommandError> {
    let folder = match &settings.library {
        // Making it would hide that a disk is not connected.
        Some(folder) if !folder.is_dir() => {
            return Err(CommandError::new(
                ErrorCode::LibraryMissing,
                "The folder of your library is not there. Is it on a disk that is not connected?",
            ));
        }
        Some(folder) => folder.clone(),
        None => folders.library(),
    };
    let library = Library::open(&folder, Arc::clone(equipment))?;
    // After it: whoever has the library open is the only one who uses its index.
    let corpus = Arc::new(Corpus::new(
        folders.corpus(library.id()),
        library.index_checker(),
    ));
    library.set_index(Arc::clone(&corpus) as _);
    Ok(OpenLibrary {
        library: Arc::new(library),
        corpus,
    })
}

fn is_same(one: &Path, other: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    real(one) == real(other)
}

/// Before there is a library, there are no tracks.
impl MediaLibrary for Arc<OnceLock<Arc<AppState>>> {
    fn locate(&self, job: &JobId, track: Track) -> Option<PathBuf> {
        self.get()?.locate(job, track)
    }
}

/// The tracks the player can ask for.
impl MediaLibrary for Arc<AppState> {
    fn locate(&self, job: &JobId, track: Track) -> Option<PathBuf> {
        use pt_app::store;

        let library = self.library().ok()?;
        match track {
            Track::Mix => Some(library.analysis(job)?.track(store::Track::Mix)),
            Track::Dialogue if library.get(job)?.has_dialogue => {
                Some(library.analysis(job)?.track(store::Track::Dialogue))
            }
            Track::Dialogue => None,
            // Only for its picture. The clock of the player is the audio that was analyzed: times
            // in an MP3 are an estimate, which drifts from what the analysis measured.
            Track::Original => {
                let media = library.media(job)?;
                media.is_video.then_some(media.path)
            }
        }
    }
}

/// What the locks protect is never left half changed, so a panic elsewhere does not spoil it.
pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        sync::mpsc::{self, Receiver},
        time::Instant,
    };

    use pt_app::{
        corpus::CorpusError,
        library::{Analyze, Needs, NotReady},
    };
    use pt_domain::ports::{MediaDownloader, PortError};
    use serde_json::json;
    use tempfile::TempDir;

    use super::*;

    /// Lets jobs into the queue, where they fail.
    struct Nothing;

    impl Equipment for Nothing {
        fn check(&self, _: &Needs<'_>) -> Result<(), NotReady> {
            Ok(())
        }

        fn analyzer(&self) -> Result<Box<dyn Analyze>, PortError> {
            Err(PortError::BadInput("there is none".into()))
        }

        fn downloader(&self) -> Result<Box<dyn MediaDownloader>, PortError> {
            Err(PortError::BadInput("there is none".into()))
        }
    }

    fn state_in(folder: &TempDir) -> (Arc<AppState>, Receiver<Announcement>) {
        let folders = Folders::new(folder.path().join("data"));
        let store = Store::new(folders.components());
        let state = Arc::new(AppState::new(folders, store, Arc::new(Nothing)));
        let (sender, announced) = mpsc::channel();
        let sender = Mutex::new(sender);
        state.start(Box::new(move |news| drop(lock(&sender).send(news))));
        (state, announced)
    }

    /// The folder of an analysis with both tracks and nothing in it.
    fn an_analysis(folder: &TempDir, name: &str) -> PathBuf {
        let folder = folder.path().join(name);
        fs::create_dir(&folder).unwrap();
        let document = json!({
            "meta": {
                "source": "clip.mp4", "duration": 1.0, "language": "en",
                "phonotrainer_version": "0.1.0",
                "models": {"asr": "", "phones": "", "alignment": ""},
                "dialogue_separation": {"applied": true},
            },
            "summary": {"phenomena_counts": {}},
            "segments": [],
        });
        fs::write(folder.join("analysis.json"), document.to_string()).unwrap();
        fs::write(folder.join("audio.wav"), "").unwrap();
        fs::write(folder.join("audio_dialogue.wav"), "").unwrap();
        folder
    }

    fn next_jobs(announced: &Receiver<Announcement>) -> JobsMessage {
        let patience = Instant::now() + Duration::from_secs(20);
        while let Ok(news) =
            announced.recv_timeout(patience.saturating_duration_since(Instant::now()))
        {
            if let Announcement::Jobs(message) = news {
                return message;
            }
        }
        panic!("nothing about jobs");
    }

    #[test]
    fn the_interface_hears_what_happens_in_the_library() {
        let folder = tempfile::tempdir().unwrap();
        let (state, announced) = state_in(&folder);
        state.send_jobs();
        assert_eq!(
            next_jobs(&announced),
            JobsMessage::Snapshot { jobs: vec![] }
        );

        let library = state.library().unwrap();
        let id = library.import(&an_analysis(&folder, "out")).unwrap().id;
        let JobsMessage::Job { job } = next_jobs(&announced) else {
            panic!("a new job is told as a job");
        };
        let job = serde_json::to_value(job).unwrap();
        assert_eq!(job["id"], json!(id));
        for (key, value) in [
            ("status", json!("done")),
            ("percent", json!(100)),
            ("imported", json!(true)),
            ("has_audio", json!(true)),
            ("has_dialogue_audio", json!(true)),
            ("has_video", json!(false)),
            ("has_review", json!(false)),
            ("can_rerun", json!(false)),
        ] {
            assert_eq!(job[key], value, "{key}");
        }

        fs::write(library.analysis(&id).unwrap().review(), "{}").unwrap();
        library.touch(&id);
        let JobsMessage::Job { job } = next_jobs(&announced) else {
            panic!("a review changes a job");
        };
        assert_eq!(serde_json::to_value(job).unwrap()["has_review"], true);

        library.delete(&id).unwrap();
        assert_eq!(next_jobs(&announced), JobsMessage::Deleted { id });
    }

    #[test]
    fn a_player_gets_the_tracks_there_are() {
        let folder = tempfile::tempdir().unwrap();
        let (state, _announced) = state_in(&folder);
        let out = an_analysis(&folder, "out");
        let id = state.library().unwrap().import(&out).unwrap().id;
        assert_eq!(state.locate(&id, Track::Mix), Some(out.join("audio.wav")));
        assert_eq!(
            state.locate(&id, Track::Dialogue),
            Some(out.join("audio_dialogue.wav"))
        );
        assert_eq!(state.locate(&id, Track::Original), None);
        let unknown = JobId::new(20_261_224, 0, 0);
        assert_eq!(state.locate(&unknown, Track::Mix), None);
    }

    #[test]
    fn another_library_is_opened_only_when_it_is_one_and_is_remembered() {
        let folder = tempfile::tempdir().unwrap();
        let (state, announced) = state_in(&folder);
        let usual = state.library_info();
        assert!(usual.is_usual && usual.problem.is_none());

        let out = an_analysis(&folder, "out");
        let error = state.change_library(Some(out)).unwrap_err();
        assert_eq!(error.code, ErrorCode::NotALibrary);
        assert_eq!(state.library_info(), usual);

        let other = folder.path().join("other");
        fs::create_dir(&other).unwrap();
        let info = state.change_library(Some(other.clone())).unwrap();
        assert!(!info.is_usual);
        assert!(
            announced
                .try_iter()
                .any(|news| news == Announcement::Library(info.clone()))
        );
        assert_eq!(state.library().unwrap().root(), other);
        // Nobody holds the first one: another process could open it.
        assert!(Library::open(&state.folders.library(), Arc::new(Nothing)).is_ok());

        // Another PhonoTrainer has it.
        drop(announced);
        let (second, _) = state_in(&folder);
        let problem = second.library_info().problem.unwrap();
        assert_eq!(problem.code, ErrorCode::LibraryInUse);
        assert_eq!(second.library().unwrap_err(), problem);
        drop(second);

        let info = state.change_library(None).unwrap();
        assert!(info.is_usual);
        assert!(
            !fs::read_to_string(state.folders.settings())
                .unwrap()
                .contains("other")
        );
    }

    /// The analyses in the corpus of the open library, once it has them all.
    fn indexed(state: &AppState) -> Vec<JobId> {
        let OpenLibrary { library, corpus } = state.open_library().unwrap();
        let patience = Instant::now() + Duration::from_secs(20);
        while library.unindexed() > 0 {
            assert!(Instant::now() < patience, "never indexed");
            thread::sleep(Duration::from_millis(5));
        }
        let items = corpus.analyses().unwrap().items.into_iter();
        items.map(|analysis| analysis.job_id).collect()
    }

    #[test]
    fn each_library_has_its_own_corpus() {
        let folder = tempfile::tempdir().unwrap();
        let (state, _announced) = state_in(&folder);
        let import = |name| {
            let analysis = an_analysis(&folder, name);
            state.library().unwrap().import(&analysis).unwrap().id
        };
        let first = import("first");
        assert_eq!(indexed(&state), std::slice::from_ref(&first));

        let other = folder.path().join("other");
        fs::create_dir(&other).unwrap();
        state.change_library(Some(other)).unwrap();
        assert!(indexed(&state).is_empty());
        let second = import("second");
        assert_eq!(indexed(&state), [second]);

        state.change_library(None).unwrap();
        assert_eq!(indexed(&state), [first]);
    }

    #[test]
    fn a_library_opens_even_if_its_corpus_cannot() {
        let folder = tempfile::tempdir().unwrap();
        let data = folder.path().join("data");
        fs::create_dir(&data).unwrap();
        // Where the folder of the corpus should be.
        fs::write(data.join("corpus"), "").unwrap();
        let (state, _announced) = state_in(&folder);
        let OpenLibrary { library, corpus } = state.open_library().unwrap();
        let id = library.import(&an_analysis(&folder, "out")).unwrap().id;
        let stats = corpus.stats();
        assert!(
            matches!(stats, Err(CorpusError::Unavailable(_))),
            "{stats:?}"
        );
        fs::remove_file(data.join("corpus")).unwrap();
        corpus.stats().unwrap();
        assert_eq!(indexed(&state), [id]);
    }

    #[test]
    fn a_library_on_a_missing_disk_is_not_made_again() {
        let folder = tempfile::tempdir().unwrap();
        let other = folder.path().join("disk");
        fs::create_dir(&other).unwrap();
        let (state, _) = state_in(&folder);
        state.change_library(Some(other.clone())).unwrap();
        drop(state);
        let away = folder.path().join("away");
        let mut tries = 0;
        // The threads of the first one end on their own.
        while fs::rename(&other, &away).is_err() {
            tries += 1;
            assert!(tries < 500, "the library stays open");
            thread::sleep(Duration::from_millis(10));
        }

        let (state, _) = state_in(&folder);
        let problem = state.library_info().problem.unwrap();
        assert_eq!(problem.code, ErrorCode::LibraryMissing);
        assert!(!other.exists());
        fs::rename(&away, &other).unwrap();
        assert_eq!(state.reopen_library().problem, None);
        assert!(state.library().is_ok());
    }

    #[test]
    fn the_library_does_not_change_under_an_analysis() {
        let folder = tempfile::tempdir().unwrap();
        let (state, _announced) = state_in(&folder);
        let library = state.library().unwrap();
        let clip = folder.path().join("clip.mp4");
        fs::write(&clip, "").unwrap();
        let other = folder.path().join("other");
        fs::create_dir(&other).unwrap();
        // One after another, until one is caught before it fails.
        let caught = (0..200).any(|_| {
            library
                .create(pt_app::library::NewJob {
                    media: pt_app::library::NewMedia::File(clip.clone()),
                    options: Default::default(),
                    request: Default::default(),
                })
                .unwrap();
            let changed = state.change_library(Some(other.clone()));
            changed.is_err_and(|error| error.code == ErrorCode::Busy)
        });
        assert!(caught);
    }
}
