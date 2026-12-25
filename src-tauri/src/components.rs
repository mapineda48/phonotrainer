//! The tools and models the analyses need: which are here, and installing the others.

use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use pt_app::library::Needs;
use pt_assets::{
    Asset, AssetError, Platform, Store,
    catalog::{self, MODELS, TOOLS},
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
}

impl InstallFailure {
    /// `None` when it was cancelled.
    fn of(error: &AssetError) -> Option<Self> {
        Some(match error {
            AssetError::Cancelled => return None,
            AssetError::Connection { .. } | AssetError::Refused { .. } => Self::Connection,
            AssetError::DiskFull { .. } => Self::DiskFull,
            AssetError::File { .. } => Self::File,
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
    queue: VecDeque<&'static Asset>,
    /// The last thing known of those that were asked for and are not installed.
    states: HashMap<&'static str, ComponentState>,
    current: Option<(&'static str, Arc<AtomicBool>)>,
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
        let states = lock(&self.work).states.clone();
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
            .map(|asset| ComponentView {
                id: asset.id,
                name: asset.name,
                purpose: asset.purpose,
                size: asset.size,
                version: asset.version,
                license: asset.license,
                source: asset.source,
                needed: needed.iter().any(|component| component.id == asset.id),
                state: match states.get(asset.id) {
                    Some(state) => *state,
                    None if self.store.installed(asset).is_some() => ComponentState::Installed,
                    None if installed.has(asset) => ComponentState::Own,
                    None => ComponentState::Missing,
                },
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
                work.queue.push_back(asset);
            }
        }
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

    /// Stops installing a component. What was downloaded of it is kept.
    pub(crate) fn cancel(&self, id: &str) {
        let mut work = lock(&self.work);
        work.queue.retain(|asset| asset.id != id);
        match &work.current {
            Some((current, stop)) if *current == id => stop.store(true, Ordering::Relaxed),
            _ => drop(work.states.remove(id)),
        }
    }

    fn work_until_done(&self, changed: &(dyn Fn(Change) + Sync)) {
        loop {
            let (asset, stop) = {
                let mut work = lock(&self.work);
                let Some(asset) = work.queue.pop_front() else {
                    work.current = None;
                    break;
                };
                let stop = Arc::<AtomicBool>::default();
                work.current = Some((asset.id, Arc::clone(&stop)));
                let start = ComponentState::Installing { percent: 0 };
                work.states.insert(asset.id, start);
                (asset, stop)
            };
            changed(Change::Progress);
            let monitor = Install {
                components: self,
                asset,
                stop: &stop,
                changed,
            };
            let outcome = self.store.install(asset, &monitor);
            let failure = outcome.as_ref().err().and_then(|error| {
                let code = InstallFailure::of(error)?;
                tracing::error!(asset = asset.id, %error, ?error, "not installed");
                Some(ComponentState::Failed {
                    code,
                    message: code.message(),
                })
            });
            {
                let mut work = lock(&self.work);
                match failure {
                    Some(state) => work.states.insert(asset.id, state),
                    None => work.states.remove(asset.id),
                };
            }
            changed(match outcome {
                Ok(_) => Change::Installed,
                Err(_) => Change::Progress,
            });
        }
    }
}

struct Install<'a> {
    components: &'a Components,
    asset: &'static Asset,
    stop: &'a AtomicBool,
    changed: &'a (dyn Fn(Change) + Sync),
}

impl Monitor for Install<'_> {
    fn progress(&self, fraction: f32) {
        let state = ComponentState::Installing {
            percent: (fraction.clamp(0.0, 1.0) * 100.0) as u8,
        };
        let before = lock(&self.components.work)
            .states
            .insert(self.asset.id, state);
        if before != Some(state) {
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

    use pt_assets::catalog::{WHISPER_VAD, YT_DLP};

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
}
