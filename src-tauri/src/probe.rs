//! What the scripts in `probe/` need of the application, behind the `probe` feature.

use std::{env, path::PathBuf};

use pt_domain::job::JobId;
use serde_json::Value;
use tauri::{App, Manager, Runtime, Webview, ipc::CapabilityBuilder};

use crate::{
    error::{CommandError, ErrorCode},
    events::{self, JobsMessage},
    media::{MediaLibrary, MediaProtocol, Track},
};

/// `PHONOTRAINER_PROBE_MEDIA/<job id>/`, holding `audio.wav`, `audio_dialogue.wav` and `media.*`.
#[derive(Clone, Debug)]
struct SampleFolder(PathBuf);

impl MediaLibrary for SampleFolder {
    fn locate(&self, job: &JobId, track: Track) -> Option<PathBuf> {
        let folder = self.0.join(job.as_str());
        match track {
            Track::Mix => Some(folder.join("audio.wav")),
            Track::Dialogue => Some(folder.join("audio_dialogue.wav")),
            Track::Original => std::fs::read_dir(folder)
                .ok()?
                .filter_map(|entry| Some(entry.ok()?.path()))
                .find(|path| path.file_stem().is_some_and(|stem| stem == "media")),
        }
    }
}

/// The sample files, answered in pieces of `PHONOTRAINER_PROBE_CAP` bytes if that is set.
pub(crate) fn media() -> MediaProtocol {
    let folder = env::var_os("PHONOTRAINER_PROBE_MEDIA").unwrap_or_default();
    let media = MediaProtocol::new(SampleFolder(folder.into()));
    match env::var("PHONOTRAINER_PROBE_CAP")
        .ok()
        .and_then(|cap| cap.parse().ok())
    {
        Some(cap) => media.with_max_response(cap),
        None => media,
    }
}

pub(crate) fn allow<R: Runtime>(app: &App<R>) -> tauri::Result<()> {
    app.add_capability(
        CapabilityBuilder::new("probe")
            .window("main")
            .permission("allow-probe-jobs"),
    )
}

/// Send job events as the application will, with whatever jobs the script made up.
#[tauri::command]
pub(crate) fn probe_jobs<R: Runtime>(
    webview: Webview<R>,
    jobs: Vec<Value>,
) -> Result<(), CommandError> {
    if jobs.is_empty() {
        return Err(CommandError {
            code: ErrorCode::BadInput,
            message: "no jobs to send".into(),
        });
    }
    for job in jobs {
        events::send_jobs(&webview, &JobsMessage::Job { job })?;
    }
    Ok(())
}
