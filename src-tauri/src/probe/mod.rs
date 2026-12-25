//! What the scripts in `src-tauri/probe/` need of the application, behind the `probe` feature.
//!
//! | Variable | |
//! |---|---|
//! | `PHONOTRAINER_PROBE_DATA` | The folder used instead of the user's. Without it nothing starts |
//! | `PHONOTRAINER_PROBE_REPLAY` | `.local/parity` of `tools/parity`: its clips can be analyzed. Without it, the real engines |
//! | `PHONOTRAINER_PROBE_PACE` | Milliseconds that each step of an analysis takes |
//! | `PHONOTRAINER_PROBE_CHOICE` | A file with the path that the next dialogs give |
//! | `PHONOTRAINER_PROBE_MEDIA` | `<job id>/`, holding `audio.wav`, `audio_dialogue.wav` and `media.*`, served instead of the library |
//! | `PHONOTRAINER_PROBE_CAP` | The most bytes of a response of the `media` protocol |

mod replay;

use std::{
    env, fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use pt_app::library::Equipment;
use pt_assets::Store;
use pt_domain::job::JobId;
use pt_engines::Installed;
use tauri::{App, Context, Manager, Runtime, State, ipc::CapabilityBuilder};

use crate::{
    media::{MediaLibrary, MediaProtocol, Track},
    state::AppState,
};

pub(crate) use replay::Replay;

#[derive(Clone, Debug)]
struct SampleFolder(PathBuf);

impl MediaLibrary for SampleFolder {
    fn locate(&self, job: &JobId, track: Track) -> Option<PathBuf> {
        let folder = self.0.join(job.as_str());
        match track {
            Track::Mix => Some(folder.join("audio.wav")),
            Track::Dialogue => Some(folder.join("audio_dialogue.wav")),
            Track::Original => fs::read_dir(folder)
                .ok()?
                .filter_map(|entry| Some(entry.ok()?.path()))
                .find(|path| path.file_stem().is_some_and(|stem| stem == "media")),
        }
    }
}

fn path(variable: &str) -> Option<PathBuf> {
    env::var_os(variable)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn number(variable: &str) -> Option<u64> {
    env::var(variable).ok()?.parse().ok()
}

pub(crate) fn data() -> Option<PathBuf> {
    path("PHONOTRAINER_PROBE_DATA")
}

/// Another application for the system: it runs beside the one of the user and beside other probes,
/// one for each folder of data.
pub(crate) fn apart<R: Runtime>(mut context: Context<R>) -> Context<R> {
    let mut hasher = DefaultHasher::new();
    data().hash(&mut hasher);
    let apart = format!(".probe-{:016x}", hasher.finish());
    context.config_mut().identifier.push_str(&apart);
    context
}

/// The recorded engines, or the real ones if there is nothing to replay.
pub(crate) fn equipment(store: Store) -> Arc<dyn Equipment> {
    let Some(parity) = path("PHONOTRAINER_PROBE_REPLAY") else {
        return Arc::new(Installed::new(store));
    };
    let pace = number("PHONOTRAINER_PROBE_PACE").unwrap_or_default();
    Arc::new(Replay::new(parity, pace))
}

/// The files of the library, or the samples if there are some.
pub(crate) fn media(state: Arc<OnceLock<Arc<AppState>>>) -> MediaProtocol {
    let media = match path("PHONOTRAINER_PROBE_MEDIA") {
        Some(folder) => MediaProtocol::new(SampleFolder(folder)),
        None => MediaProtocol::new(state),
    };
    match number("PHONOTRAINER_PROBE_CAP") {
        Some(cap) => media.with_max_response(cap),
        None => media,
    }
}

/// What the user chooses: no script can work a dialog of the system.
pub(crate) fn choice() -> Option<PathBuf> {
    let chosen = fs::read_to_string(path("PHONOTRAINER_PROBE_CHOICE")?).ok()?;
    Some(chosen.trim().into())
}

pub(crate) fn allow<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    app.add_capability(
        CapabilityBuilder::new("probe")
            .window("main")
            .permission("allow-probe-drop"),
    )
}

/// As if these files had been dropped on the window. With none, as if they were still over it.
#[tauri::command(async)]
pub(crate) fn probe_drop(app: State<'_, Arc<AppState>>, paths: Vec<PathBuf>) {
    use tauri::DragDropEvent;

    let position = tauri::PhysicalPosition::default();
    crate::window::dropped(
        &app,
        &match paths.is_empty() {
            true => DragDropEvent::Over { position },
            false => DragDropEvent::Drop { paths, position },
        },
    );
}
