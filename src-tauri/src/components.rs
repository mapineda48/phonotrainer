//! The tools and models the analyses need: which are here, and installing the others.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use pt_app::library::Needs;
use pt_assets::{
    Asset, AssetError, Before, Platform, Store, Update,
    catalog::{self, MODELS, TOOLS, YT_DLP},
};
use pt_domain::{job::AnalysisOptions, ports::Monitor};
use pt_engines::Installed;
use serde::Serialize;

use crate::state::lock;

/// One component, for the interface to explain and offer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[cfg_attr(test, ts(rename = "Component"))]
pub(crate) struct ComponentView {
    id: &'static str,
    name: &'static str,
    /// What it is for, in one sentence.
    purpose: &'static str,
    /// Bytes to download.
    size: u64,
    version: &'static str,
    license: &'static str,
    /// Where it comes from, for whoever wants to know more.
    source: &'static str,
    /// An analysis with the usual options cannot be made without it. There are models that only
    /// other options use.
    needed: bool,
    state: ComponentState,
    /// Only of a component that can be brought up to date from here, once it is there.
    updates: Option<Updates>,
}

/// yt-dlp follows sites that change every few weeks, which the versions of PhonoTrainer cannot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
pub(crate) struct Updates {
    /// The one in use. Nothing is known of a copy of the user.
    version: Option<String>,
    /// What there was before the last update, to go back to.
    before: Option<BeforeUpdate>,
    last: UpdateState,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum BeforeUpdate {
    Version { version: String },
    Own,
}

/// How the last search for a later version went. Whatever it says, the component can be used.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum UpdateState {
    /// Nobody looked since PhonoTrainer started.
    #[default]
    NotAsked,
    Waiting,
    Updating {
        percent: u8,
    },
    /// There is none.
    Current,
    Updated,
    Failed {
        code: InstallFailure,
        message: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(tag = "is", rename_all = "snake_case")]
pub(crate) enum ComponentState {
    Missing,
    Installed,
    /// The user has a copy of their own, which is used.
    Own,
    /// Another one is being installed first.
    Waiting,
    Installing {
        percent: u8,
    },
    Failed {
        code: InstallFailure,
        message: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub(crate) enum InstallFailure {
    Connection,
    DiskFull,
    /// What arrived is not what was expected, or could not be put in its place.
    Damaged,
    File,
    /// An update that yt-dlp did not sign.
    NotSigned,
    /// An update that this computer does not run.
    DoesNotRun,
}

impl InstallFailure {
    /// `None` when it was cancelled.
    fn of(error: &AssetError) -> Option<Self> {
        Some(match error {
            AssetError::Cancelled => return None,
            AssetError::Connection { .. } | AssetError::Refused { .. } => Self::Connection,
            AssetError::DiskFull { .. } => Self::DiskFull,
            AssetError::File { .. } => Self::File,
            AssetError::NotSigned(_) => Self::NotSigned,
            AssetError::DoesNotRun { .. } => Self::DoesNotRun,
            AssetError::WrongSize { .. }
            | AssetError::WrongHash { .. }
            | AssetError::MissingMember { .. }
            | AssetError::BadArchive(_)
            | AssetError::BadRelease(_)
            | AssetError::UnsupportedPlatform(_) => Self::Damaged,
        })
    }

    const fn message(self) -> &'static str {
        match self {
            Self::Connection => {
                "The download was cut. What arrived is kept: try again to go on from there."
            }
            Self::DiskFull => "There is not enough space on the disk.",
            Self::Damaged => "What was downloaded is not what was expected, so it was not used.",
            Self::File => "It could not be put in its place. Is something else using it?",
            Self::NotSigned => {
                "The new version does not carry the signature of its makers, so it was not used. \
                 A later version of PhonoTrainer may be needed."
            }
            Self::DoesNotRun => {
                "The new version does not run on this computer, so the one you had stays."
            }
        }
    }
}

/// Installs one component at a time.
#[derive(Debug)]
pub(crate) struct Components {
    store: Store,
    work: Mutex<Work>,
}

#[derive(Debug, Default)]
struct Work {
    queue: VecDeque<Task>,
    /// The last thing known of those that were asked for and are not installed.
    states: HashMap<&'static str, ComponentState>,
    update: UpdateState,
    current: Option<(&'static str, Arc<AtomicBool>)>,
}

#[derive(Clone, Copy, Debug)]
enum Task {
    Install(&'static Asset),
    /// Looking for a later yt-dlp.
    Update,
}

impl Task {
    const fn component(self) -> &'static str {
        match self {
            Self::Install(asset) => asset.id,
            Self::Update => YT_DLP,
        }
    }
}

impl Work {
    fn advance(&mut self, task: Task, percent: u8) -> bool {
        match task {
            Task::Install(asset) => {
                let now = ComponentState::Installing { percent };
                self.states.insert(asset.id, now) != Some(now)
            }
            Task::Update => {
                let now = UpdateState::Updating { percent };
                std::mem::replace(&mut self.update, now) != now
            }
        }
    }

    const fn is_updating(&self) -> bool {
        matches!(
            self.update,
            UpdateState::Waiting | UpdateState::Updating { .. }
        )
    }
}

/// Something about the components is different.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Progress,
    /// The engines may find something new.
    Installed,
}

impl Components {
    pub(crate) fn new(store: Store) -> Self {
        Self {
            store,
            work: Mutex::default(),
        }
    }

    /// Those that exist for this computer.
    pub(crate) fn list(&self) -> Vec<ComponentView> {
        let (states, update) = {
            let work = lock(&self.work);
            (work.states.clone(), work.update)
        };
        let usual = Needs {
            options: &AnalysisOptions::default(),
            download: true,
        };
        let installed = Installed::new(self.store.clone());
        let needed = installed.missing(&usual);
        TOOLS
            .iter()
            .chain(MODELS)
            .filter(|asset| asset.platform.is_none() || asset.platform == Platform::current())
            .map(|asset| {
                let yt_dlp = (asset.id == YT_DLP).then(|| self.store.yt_dlp()).flatten();
                let is_here = yt_dlp.is_some() || self.store.installed(asset).is_some();
                let state = match states.get(asset.id) {
                    Some(state) => *state,
                    None if is_here => ComponentState::Installed,
                    None if installed.has(asset) => ComponentState::Own,
                    None => ComponentState::Missing,
                };
                let can_be_updated = asset.id == YT_DLP
                    && matches!(state, ComponentState::Installed | ComponentState::Own);
                ComponentView {
                    id: asset.id,
                    name: asset.name,
                    purpose: asset.purpose,
                    size: asset.size,
                    version: asset.version,
                    license: asset.license,
                    source: asset.source,
                    needed: needed.iter().any(|component| component.id == asset.id),
                    state,
                    updates: can_be_updated.then(|| Updates {
                        version: yt_dlp.as_ref().map(|yt_dlp| yt_dlp.version.clone()),
                        before: yt_dlp.and_then(|yt_dlp| yt_dlp.before).map(|it| match it {
                            Before::Version(version) => BeforeUpdate::Version { version },
                            Before::Own => BeforeUpdate::Own,
                        }),
                        last: update,
                    }),
                }
            })
            .collect()
    }

    /// Installs these after the ones already asked for, and tells `changed` how it goes. Unknown
    /// ids and components that are there are left out.
    pub(crate) fn install(
        self: &Arc<Self>,
        ids: &[String],
        changed: impl Fn(Change) + Send + Sync + 'static,
    ) -> std::io::Result<()> {
        let mut work = lock(&self.work);
        for asset in ids.iter().filter_map(|id| catalog::find(id)) {
            let asked_for = matches!(
                work.states.get(asset.id),
                Some(ComponentState::Waiting | ComponentState::Installing { .. })
            );
            if !asked_for && self.store.installed(asset).is_none() {
                work.states.insert(asset.id, ComponentState::Waiting);
                work.queue.push_back(Task::Install(asset));
            }
        }
        self.start(work, changed)
    }

    /// Looks for a later yt-dlp, after what was already asked for.
    pub(crate) fn update_yt_dlp(
        self: &Arc<Self>,
        changed: impl Fn(Change) + Send + Sync + 'static,
    ) -> std::io::Result<()> {
        let mut work = lock(&self.work);
        if !work.is_updating() {
            work.update = UpdateState::Waiting;
            work.queue.push_back(Task::Update);
        }
        self.start(work, changed)
    }

    /// Goes back to the yt-dlp there was before the last update.
    pub(crate) fn undo_yt_dlp_update(&self) -> Result<(), AssetError> {
        // Held to the end, so that no update starts meanwhile.
        let mut work = lock(&self.work);
        if !work.is_updating() {
            self.store.undo_yt_dlp_update()?;
            work.update = UpdateState::NotAsked;
        }
        Ok(())
    }

    fn start(
        self: &Arc<Self>,
        mut work: MutexGuard<'_, Work>,
        changed: impl Fn(Change) + Send + Sync + 'static,
    ) -> std::io::Result<()> {
        if work.current.is_some() || work.queue.is_empty() {
            drop(work);
            changed(Change::Progress);
            return Ok(());
        }
        let components = Arc::clone(self);
        // Taken now, so that a second call before the thread starts does not start another.
        work.current = Some(("", Arc::default()));
        let started = thread::Builder::new()
            .name("components".to_owned())
            .spawn(move || components.work_until_done(&changed));
        if let Err(error) = started {
            *work = Work::default();
            return Err(error);
        }
        Ok(())
    }

    /// Stops installing or updating a component. What was downloaded of it is kept.
    pub(crate) fn cancel(&self, id: &str) {
        let mut work = lock(&self.work);
        work.queue.retain(|task| task.component() != id);
        match &work.current {
            Some((current, stop)) if *current == id => stop.store(true, Ordering::Relaxed),
            _ => {
                work.states.remove(id);
                if id == YT_DLP {
                    work.update = UpdateState::NotAsked;
                }
            }
        }
    }

    fn work_until_done(&self, changed: &(dyn Fn(Change) + Sync)) {
        loop {
            let (task, stop) = {
                let mut work = lock(&self.work);
                let Some(task) = work.queue.pop_front() else {
                    work.current = None;
                    break;
                };
                let stop = Arc::<AtomicBool>::default();
                work.current = Some((task.component(), Arc::clone(&stop)));
                work.advance(task, 0);
                (task, stop)
            };
            changed(Change::Progress);
            let monitor = Working {
                components: self,
                task,
                stop: &stop,
                changed,
            };
            let news = match task {
                Task::Install(asset) => self.install_one(asset, &monitor),
                Task::Update => self.update_one(&monitor),
            };
            changed(news);
        }
    }

    fn install_one(&self, asset: &'static Asset, monitor: &dyn Monitor) -> Change {
        let outcome = self.store.install(asset, monitor);
        let failure = outcome.as_ref().err().and_then(|error| {
            let code = InstallFailure::of(error)?;
            tracing::error!(asset = asset.id, %error, ?error, "not installed");
            Some(ComponentState::Failed {
                code,
                message: code.message(),
            })
        });
        let mut work = lock(&self.work);
        match failure {
            Some(state) => work.states.insert(asset.id, state),
            None => work.states.remove(asset.id),
        };
        match outcome {
            Ok(_) => Change::Installed,
            Err(_) => Change::Progress,
        }
    }

    fn update_one(&self, monitor: &dyn Monitor) -> Change {
        let outcome = Installed::new(self.store.clone()).update_yt_dlp(monitor);
        let (state, news) = match &outcome {
            Ok(Update::Installed { version, .. }) => {
                tracing::info!(version, "yt-dlp was updated");
                (UpdateState::Updated, Change::Installed)
            }
            Ok(Update::AlreadyCurrent { .. }) => (UpdateState::Current, Change::Progress),
            Err(error) => {
                let state = InstallFailure::of(error).map_or(UpdateState::NotAsked, |code| {
                    tracing::error!(%error, ?error, "yt-dlp was not updated");
                    UpdateState::Failed {
                        code,
                        message: code.message(),
                    }
                });
                (state, Change::Progress)
            }
        };
        lock(&self.work).update = state;
        news
    }
}

struct Working<'a> {
    components: &'a Components,
    task: Task,
    stop: &'a AtomicBool,
    changed: &'a (dyn Fn(Change) + Sync),
}

impl Monitor for Working<'_> {
    fn progress(&self, fraction: f32) {
        let percent = (fraction.clamp(0.0, 1.0) * 100.0) as u8;
        let is_news = lock(&self.components.work).advance(self.task, percent);
        if is_news {
            (self.changed)(Change::Progress);
        }
    }

    fn is_cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use pt_assets::catalog::WHISPER_VAD;

    use super::*;

    fn components() -> (tempfile::TempDir, Arc<Components>) {
        let folder = tempfile::tempdir().unwrap();
        let components = Components::new(Store::new(folder.path()));
        (folder, Arc::new(components))
    }

    fn state(components: &Components, id: &str) -> ComponentState {
        let list = components.list();
        list.iter()
            .find(|component| component.id == id)
            .unwrap()
            .state
    }

    #[test]
    fn the_list_says_what_is_here() {
        let (folder, components) = components();
        assert_eq!(state(&components, WHISPER_VAD), ComponentState::Missing);
        let asset = catalog::find(WHISPER_VAD).unwrap();
        let path = Store::new(folder.path()).path(asset);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let file = std::fs::File::create(path).unwrap();
        file.set_len(asset.size).unwrap();
        assert_eq!(state(&components, WHISPER_VAD), ComponentState::Installed);
        // One entry per component, whatever the systems it exists for.
        let ids: Vec<_> = components.list().iter().map(|c| c.id).collect();
        assert_eq!(ids.iter().filter(|id| **id == YT_DLP).count(), 1);
    }

    /// Nothing is downloaded: the folder where the components go cannot be made.
    #[test]
    fn a_failure_is_told_and_does_not_stop_the_next() {
        let folder = tempfile::tempdir().unwrap();
        let in_the_way = folder.path().join("components");
        std::fs::write(&in_the_way, "").unwrap();
        let components = Arc::new(Components::new(Store::new(&in_the_way)));
        let (sender, changes) = mpsc::channel();
        let ids = [WHISPER_VAD, "whisper-tiny", "invented"].map(str::to_owned);
        let changed = move |change| sender.send(change).unwrap();
        components.install(&ids, changed).unwrap();
        // The sender goes away with the thread.
        assert!(changes.iter().all(|change| change == Change::Progress));
        for id in &ids[..2] {
            let ComponentState::Failed { code, .. } = state(&components, id) else {
                panic!("{:?}", state(&components, id));
            };
            assert_eq!(code, InstallFailure::File);
        }
        components.cancel(WHISPER_VAD);
        assert_eq!(state(&components, WHISPER_VAD), ComponentState::Missing);
    }

    fn updates(components: &Components) -> Option<Updates> {
        let list = components.list();
        let yt_dlp = list.into_iter().find(|component| component.id == YT_DLP);
        yt_dlp.unwrap().updates
    }

    #[test]
    fn an_update_can_be_undone_and_is_no_other_component() {
        let (folder, components) = components();
        let pinned = catalog::find(YT_DLP).unwrap().version;
        for version in [pinned, "2099.01.05"] {
            let folder = folder.path().join("tools/yt-dlp").join(version);
            std::fs::create_dir_all(&folder).unwrap();
            let program = format!("yt-dlp{}", std::env::consts::EXE_SUFFIX);
            std::fs::write(folder.join(program), "").unwrap();
        }
        assert_eq!(state(&components, YT_DLP), ComponentState::Installed);
        assert_eq!(
            updates(&components),
            Some(Updates {
                version: Some("2099.01.05".into()),
                before: Some(BeforeUpdate::Version {
                    version: pinned.into()
                }),
                last: UpdateState::NotAsked,
            })
        );
        components.undo_yt_dlp_update().unwrap();
        let now = updates(&components).unwrap();
        assert_eq!((now.version.as_deref(), now.before), (Some(pinned), None));
        let others = components.list().into_iter().filter(|c| c.id != YT_DLP);
        assert!(others.into_iter().all(|other| other.updates.is_none()));
    }

    /// What it finds, or that it finds nothing, depends on the network: it is cancelled before.
    #[test]
    fn an_update_waits_for_its_turn_and_can_be_cancelled() {
        let (_folder, components) = components();
        // As if something else was being installed.
        lock(&components.work).current = Some((WHISPER_VAD, Arc::default()));
        components.update_yt_dlp(|_| ()).unwrap();
        components.update_yt_dlp(|_| ()).unwrap();
        {
            let work = lock(&components.work);
            assert_eq!(work.update, UpdateState::Waiting);
            assert_eq!(work.queue.len(), 1);
        }
        components.cancel(YT_DLP);
        let work = lock(&components.work);
        assert_eq!(work.update, UpdateState::NotAsked);
        assert!(work.queue.is_empty());
    }
}
