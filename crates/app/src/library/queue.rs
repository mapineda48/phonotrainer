//! The thread that runs the jobs, one at a time.

use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
    sync::{Arc, PoisonError, atomic::Ordering},
    time::{Duration, Instant},
};

use pt_domain::{
    Analysis,
    job::{JobId, Progress, Stage},
    ports::{DownloadError, DownloadRequest, Monitor, PhoneLimits, PortError},
};
use time::OffsetDateTime;

use super::{
    equipment::{Analyze, Needs},
    job::{FailureCode, Source},
    lock,
    record::MEDIA,
    shared::{Running, Shared, chain, guarded},
    workspace::timestamp,
};
use crate::{
    index::{IndexError, LibraryIndex},
    pipeline::{AnalysisMonitor, AnalyzeError, Failure},
    store::AnalysisFolder,
};

/// The engines take more than 1 GB of memory: they are let go after a while without work.
const KEEP_ENGINES: Duration = Duration::from_secs(5 * 60);
/// How often the files of a deleted job that were in use are tried again.
const BURY_PAUSE: Duration = Duration::from_secs(2);

enum Task {
    Run(Running),
    CheckIndex(Arc<dyn LibraryIndex>),
    Index(JobId),
    Bury(Vec<JobId>),
    RestEngines,
    Close,
}

enum Stopped {
    Cancelled,
    Failed(FailureCode),
}

/// The engines in memory.
#[derive(Default)]
struct Bench {
    analyzer: Option<Box<dyn Analyze>>,
    version: u64,
    used: Option<Instant>,
}

/// Until the library closes.
pub(super) fn work(shared: &Shared) {
    let mut bench = Bench::default();
    loop {
        match next(shared, &mut bench) {
            Task::Run(job) => run(shared, &job, &mut bench),
            Task::CheckIndex(index) => check_index(shared, &*index),
            Task::Index(id) => {
                if let Some(folder) = shared.analysis_folder(&id) {
                    match folder.read() {
                        Ok(analysis) => shared.index_analysis(&id, &folder, &analysis),
                        Err(error) => tracing::debug!(%id, error = chain(&error), "not indexed"),
                    }
                }
                lock(&shared.state).to_index.pop_front();
            }
            Task::Bury(ids) => ids.iter().for_each(|id| shared.bury(id)),
            Task::RestEngines => bench.analyzer = None,
            Task::Close => return,
        }
    }
}

/// The documents are the truth: the index forgets what is not here and receives what it lacks.
fn check_index(shared: &Shared, index: &dyn LibraryIndex) {
    let check = lock(&shared.state).index_check;
    let answer = guarded(|| index.jobs()).unwrap_or_else(|| Err(IndexError("it panicked".into())));
    let indexed = match answer {
        Ok(indexed) => indexed,
        Err(error) => {
            tracing::warn!(error = chain(&error), "the index cannot be read");
            lock(&shared.state).index_checked = check;
            return;
        }
    };
    let done: BTreeSet<JobId> = lock(&shared.state).finished().cloned().collect();
    for id in indexed.difference(&done) {
        // It may have been finished, and indexed, since `done` was made.
        if !shared.contains(id) {
            shared.forget(id);
        }
    }
    let mut state = lock(&shared.state);
    state.to_index = done.difference(&indexed).cloned().collect();
    state.index_checked = check;
}

/// What the index lacks comes first: each takes some milliseconds, and a job minutes. Then the
/// jobs, then the rest.
fn next(shared: &Shared, bench: &mut Bench) -> Task {
    // Files that were in use a moment ago probably still are.
    let mut waited = false;
    let mut state = lock(&shared.state);
    loop {
        if shared.closing.load(Ordering::Relaxed) {
            return Task::Close;
        }
        if bench.version != state.equipment_version {
            bench.version = state.equipment_version;
            return Task::RestEngines;
        }
        if state.index_checked != state.index_check
            && let Some(index) = &state.index
        {
            return Task::CheckIndex(Arc::clone(index));
        }
        if let Some(id) = state.to_index.front() {
            return Task::Index(id.clone());
        }
        if let Some(id) = state.queue.pop_front() {
            let job = Running {
                id,
                stop: Arc::default(),
            };
            state.running = Some(job.clone());
            if let Some(entry) = state.jobs.get_mut(&job.id) {
                entry.record.start(&timestamp(OffsetDateTime::now_utc()));
            }
            return Task::Run(job);
        }
        if waited && !state.to_bury.is_empty() {
            return Task::Bury(std::mem::take(&mut state.to_bury));
        }
        let idle = bench.used.map_or(Duration::ZERO, |used| used.elapsed());
        if bench.analyzer.is_some() && idle >= KEEP_ENGINES {
            return Task::RestEngines;
        }

        let pause = match (state.to_bury.is_empty(), &bench.analyzer) {
            (false, _) => Some(BURY_PAUSE),
            (true, Some(_)) => Some(KEEP_ENGINES.saturating_sub(idle)),
            (true, None) => None,
        };
        state = match pause {
            Some(pause) => {
                let (state, timeout) = shared
                    .work
                    .wait_timeout(state, pause)
                    .unwrap_or_else(PoisonError::into_inner);
                waited = timeout.timed_out();
                state
            }
            None => shared
                .work
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner),
        };
    }
}

fn run(shared: &Shared, job: &Running, bench: &mut Bench) {
    let outcome = guarded(|| analyze(shared, job, bench)).unwrap_or_else(|| {
        tracing::error!(id = %job.id, "the analysis panicked");
        // Whatever it was doing is half done.
        bench.analyzer = None;
        Err(Stopped::Failed(FailureCode::Internal))
    });
    bench.used = Some(Instant::now());
    finish(shared, job, &outcome);
}

fn analyze(shared: &Shared, job: &Running, bench: &mut Bench) -> Result<Analysis, Stopped> {
    let id = &job.id;
    let folder = shared.workspace.folder(id);
    let (options, source, media, limits, waiting) = {
        let state = lock(&shared.state);
        // Deleted between its turn and here.
        let entry = state.jobs.get(id).ok_or(Stopped::Cancelled)?;
        let record = &entry.record;
        let waiting = state.queue.clone();
        (
            record.options(),
            record.source(),
            record.media(&folder),
            record.is_from_phone().then(PhoneLimits::default),
            waiting,
        )
    };
    let download = media.is_none() && matches!(source, Source::Link { .. });
    let monitor = Watch {
        shared,
        job,
        first: match download {
            true => Stage::Download,
            false => Stage::ExtractAudio,
        },
    };
    monitor.enter(monitor.first);
    shared.moved_up(&waiting);

    let needs = Needs {
        options: &options,
        download,
    };
    shared.equipment.check(&needs).map_err(|error| {
        tracing::warn!(%id, %error, "not ready");
        Stopped::Failed(FailureCode::Unavailable)
    })?;
    let media = match (media, source) {
        (Some(media), _) => media,
        (None, Source::Link { url, audio_only }) => {
            let request = DownloadRequest {
                url: &url,
                audio_only,
                directory: &folder.join(MEDIA),
                limits,
            };
            fetch(shared, id, &request, &monitor)?
        }
        (None, _) => return Err(Stopped::Failed(FailureCode::SourceMissing)),
    };

    let analyzer = match &mut bench.analyzer {
        Some(analyzer) => analyzer,
        none => none.insert(shared.equipment.analyzer().map_err(|error| {
            tracing::error!(%id, error = chain(&error), "the engines did not load");
            engine_failure(&error, FailureCode::AnalysisFailed)
        })?),
    };
    analyzer
        .analyze(&media, &options, &AnalysisFolder::new(&folder), &monitor)
        .map_err(|error| match error {
            AnalyzeError::Cancelled => Stopped::Cancelled,
            AnalyzeError::Failed { stage, ref reason } => {
                tracing::error!(%id, error = chain(&error), "failed");
                let bad_input = match stage {
                    Stage::ExtractAudio if media.is_file() => FailureCode::BadMedia,
                    Stage::ExtractAudio => FailureCode::SourceMissing,
                    _ => FailureCode::AnalysisFailed,
                };
                match reason {
                    Failure::Engine(PortError::BadInput(_)) => Stopped::Failed(bad_input),
                    Failure::Engine(_) if !media.is_file() => {
                        Stopped::Failed(FailureCode::SourceMissing)
                    }
                    Failure::Engine(error) => engine_failure(error, FailureCode::AnalysisFailed),
                    Failure::Store(_) => Stopped::Failed(FailureCode::Storage),
                    Failure::Emissions(_) | Failure::Prosody(_) => {
                        Stopped::Failed(FailureCode::AnalysisFailed)
                    }
                }
            }
        })
}

fn engine_failure(error: &PortError, otherwise: FailureCode) -> Stopped {
    Stopped::Failed(match error {
        PortError::Cancelled => return Stopped::Cancelled,
        PortError::Unavailable { .. } => FailureCode::Unavailable,
        PortError::Blocked { .. } => FailureCode::Blocked,
        PortError::BadInput(_) | PortError::Failed { .. } => otherwise,
    })
}

/// Downloads the video of a job, which takes its title as a name.
fn fetch(
    shared: &Shared,
    id: &JobId,
    request: &DownloadRequest<'_>,
    monitor: &Watch<'_>,
) -> Result<PathBuf, Stopped> {
    let media = shared
        .equipment
        .downloader()
        .map_err(DownloadError::from)
        .and_then(|downloader| downloader.download(request, monitor))
        .map_err(|error| {
            let failure = match &error {
                DownloadError::Playlist => Stopped::Failed(FailureCode::Playlist),
                DownloadError::LiveStream => Stopped::Failed(FailureCode::LiveStream),
                DownloadError::SiteChanged(_) => Stopped::Failed(FailureCode::SiteChanged),
                DownloadError::RefusedAddress => Stopped::Failed(FailureCode::RefusedAddress),
                DownloadError::TooLong => Stopped::Failed(FailureCode::TooLong),
                DownloadError::NoSpace => Stopped::Failed(FailureCode::NoSpace),
                DownloadError::UnsupportedSite(_) => Stopped::Failed(FailureCode::UnsupportedSite),
                DownloadError::VideoUnavailable(_) => {
                    Stopped::Failed(FailureCode::VideoUnavailable)
                }
                DownloadError::Network(_) => Stopped::Failed(FailureCode::Network),
                DownloadError::Port(error) => engine_failure(error, FailureCode::DownloadFailed),
            };
            if matches!(failure, Stopped::Failed(_)) {
                tracing::error!(%id, error = chain(&error), "not downloaded");
            }
            failure
        })?;
    let file_name = file_name(&media);
    if let Some(entry) = lock(&shared.state).jobs.get_mut(id) {
        entry.record.set_name(&file_name);
        entry.record.set_own_media(&file_name);
    }
    shared.save(id);
    shared.subscribers.changed(id);
    Ok(media)
}

fn file_name(path: &Path) -> String {
    let name = path.file_name().unwrap_or_default();
    name.to_string_lossy().into_owned()
}

fn finish(shared: &Shared, job: &Running, outcome: &Result<Analysis, Stopped>) {
    let id = &job.id;
    // Before anybody hears that it is done, so that they find it in the statistics.
    if let Ok(analysis) = outcome {
        let folder = AnalysisFolder::new(shared.workspace.folder(id));
        shared.index_analysis(id, &folder, analysis);
    }
    let now = timestamp(OffsetDateTime::now_utc());
    {
        let mut state = lock(&shared.state);
        state.running = None;
        let Some(entry) = state.jobs.get_mut(id) else {
            drop(state);
            return shared.bury(id);
        };
        match outcome {
            Ok(analysis) => entry.record.finish(analysis, &now),
            Err(Stopped::Failed(code)) => entry.record.fail(*code, &now),
            Err(Stopped::Cancelled) if job.stop.load(Ordering::Relaxed) => {
                entry.record.cancel(&now);
            }
            // The library is closing and nobody cancelled the job. Its record goes on saying that
            // it runs, and whoever opens the library next finds it interrupted.
            Err(Stopped::Cancelled) => return,
        }
    }
    shared.save(id);
    shared.subscribers.changed(id);
}

/// What the engines report to while a job runs.
struct Watch<'a> {
    shared: &'a Shared,
    job: &'a Running,
    first: Stage,
}

impl Watch<'_> {
    /// Also keeps the stage in the record: it says how far a job got if the process ends here.
    fn enter(&self, stage: Stage) {
        if let Some(entry) = lock(&self.shared.state).jobs.get_mut(&self.job.id) {
            entry.progress = Progress {
                stage,
                fraction: None,
            };
            entry.record.set_stage(stage);
        }
        self.shared.save(&self.job.id);
        self.shared.subscribers.changed(&self.job.id);
    }

    fn advance(&self, progress: Progress) {
        {
            let mut state = lock(&self.shared.state);
            let Some(entry) = state.jobs.get_mut(&self.job.id) else {
                return;
            };
            if entry.progress.stage == progress.stage {
                // Engines report far more often than there is something new to show.
                if progress.percent() > entry.progress.percent() {
                    entry.progress = progress;
                    drop(state);
                    self.shared.subscribers.changed(&self.job.id);
                }
                return;
            }
        }
        self.enter(progress.stage);
    }

    fn should_stop(&self) -> bool {
        self.job.stop.load(Ordering::Relaxed) || self.shared.closing.load(Ordering::Relaxed)
    }
}

impl AnalysisMonitor for Watch<'_> {
    fn progress(&self, progress: Progress) {
        self.advance(progress);
    }

    fn is_cancelled(&self) -> bool {
        self.should_stop()
    }
}

/// Of the download, which is the only engine the queue uses itself.
impl Monitor for Watch<'_> {
    fn progress(&self, fraction: f32) {
        self.advance(Progress {
            stage: Stage::Download,
            fraction: Some(fraction),
        });
    }

    fn is_cancelled(&self) -> bool {
        self.should_stop()
    }
}
