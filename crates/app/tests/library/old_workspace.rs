//! A workspace of the Python application, copied and opened.

use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

use pt_app::library::{FailureCode, JobState, Request, Source};
use pt_domain::job::{JobId, WhisperModel};
use serde_json::{Value, json};

use crate::fakes::{Place, finished, write_analysis};
use pt_app::store::AnalysisFolder;

const DONE: &str = "20260726-120000-ab12";
const FAILED: &str = "20260726-120500-cd34";
const RUNNING: &str = "20260726-121000-ef56";
const IMPORTED: &str = "20260726-121500-0a1b";

fn id(text: &str) -> JobId {
    text.parse().unwrap()
}

/// Every file under a folder with its content.
fn picture(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![root.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            match path.is_dir() {
                true => folders.push(path),
                false => drop(files.insert(path.clone(), fs::read(&path).unwrap_or_default())),
            }
        }
    }
    files
}

/// As the Python application leaves it. The paths are of the computer it was on.
fn write_workspace(place: &Place) {
    let root = place.root();
    let job = |id: &str, more: Value| {
        let folder = root.join(id);
        fs::create_dir_all(&folder).unwrap();
        let mut record = json!({
            "id": id,
            "source": "clip.mp4",
            "status": "done",
            "options": {
                "whisper_model": "base", "phone_engine": "espeak", "language": "en",
                "attraction": null, "separate_dialogue": false
            },
            "media_path": format!("/home/somebody/phonotrainer/data/jobs/{id}/media/clip.mp4"), // hygiene: test-vector
            "source_url": null,
            "audio_only": false,
            "result_dir_override": null,
            "created": format!("2026-07-26T12:{}:00+00:00", &id[11..13]),
            "started": null,
            "finished": null,
            "progress": [{"at": "2026-07-26T12:00:01+00:00", "message": "Transcribing…"}],
            "error": null,
            "meta": null,
            "summary": null
        });
        let fields = record.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        fs::write(
            folder.join("job.json"),
            serde_json::to_string_pretty(&record).unwrap(),
        )
        .unwrap();
        folder
    };
    let done = job(
        DONE,
        json!({
            "meta": {"source": "clip.mp4", "attraction": true},
            "summary": {"segments": 1, "words": 4, "duration": 2.5, "phenomena_counts": {}},
            "origin": "phone", "device_id": "dev_1", "client_request_id": "k1",
            "upload_bytes": 5, "upload_sha256": "00"
        }),
    );
    write_analysis(&AnalysisFolder::new(&done), "clip.mp4", false);
    fs::write(done.join("report.html"), "<h1>").unwrap();
    fs::write(done.join("review.json"), "{}").unwrap();
    let failed = job(
        FAILED,
        json!({"status": "error", "error": "RuntimeError: /home/somebody/x failed"}), // hygiene: test-vector
    );
    for folder in [&done, &failed] {
        fs::create_dir(folder.join("media")).unwrap();
        fs::write(folder.join("media/clip.mp4"), "video").unwrap();
    }
    job(RUNNING, json!({"status": "running"}));
    job(
        IMPORTED,
        json!({"result_dir_override": place.analysis("out"), "media_path": null}),
    );
    fs::write(
        root.join("library.json"),
        r#"{"library_id": "lib_aaaaaaaaaaaaaaaaaaaaaaaaaa", "created_at": "2026-07-26T12:00:00Z"}"#, // hygiene: test-vector
    )
    .unwrap();
    // What the library does not know.
    fs::create_dir(root.join("uploads")).unwrap();
    fs::write(root.join("uploads/piece"), "half").unwrap();
    fs::create_dir(root.join("20260726-130000-9999")).unwrap();
    fs::write(root.join("20260726-130000-9999/audio.wav"), "sound").unwrap();
    fs::write(root.join("notes.txt"), "mine").unwrap();
}

#[test]
fn an_old_workspace_is_opened_used_and_closed_without_losing_anything() {
    let place = Place::new();
    write_workspace(&place);
    let before = picture(&place.root());

    let library = place.open();
    assert_eq!(library.id(), "lib_aaaaaaaaaaaaaaaaaaaaaaaaaa"); // hygiene: test-vector
    let ids: Vec<String> = library
        .list()
        .iter()
        .map(|job| job.id.to_string())
        .collect();
    assert_eq!(ids, [IMPORTED, RUNNING, FAILED, DONE]);

    let done = library.get(&id(DONE)).unwrap();
    assert_eq!(done.state, JobState::Done);
    assert_eq!(done.options.whisper_model, WhisperModel::Base);
    assert_eq!(done.phone_engine.as_deref(), Some("espeak"));
    assert_eq!(done.summary.unwrap().words, 4);
    assert_eq!(done.device_id.as_deref(), Some("dev_1"));
    assert!(library.analysis(&id(DONE)).unwrap().read().is_ok());
    // Found where the job is now and not where it was.
    let media = library.media(&id(DONE)).unwrap();
    assert_eq!(
        media.path,
        place.root().join(DONE).join("media").join("clip.mp4")
    );

    let state = |text| library.get(&id(text)).unwrap().state;
    let failed = |code| JobState::Failed { code, stage: None };
    assert_eq!(state(FAILED), failed(FailureCode::Unknown));
    assert_eq!(state(RUNNING), failed(FailureCode::Interrupted));
    let imported = library.get(&id(IMPORTED)).unwrap();
    assert_eq!(imported.source, Source::Folder(place.path("out")));

    drop(library);
    let mut after = picture(&place.root());
    after.remove(&place.root().join(".library.lock"));
    let record = place.root().join(RUNNING).join("job.json");
    let (old, new) = (
        &before[&record],
        after.insert(record.clone(), before[&record].clone()),
    );
    assert_eq!(after, before, "only the interrupted job was written");
    // And in it, only what changed.
    let old: Value = serde_json::from_slice(old).unwrap();
    let new: Value = serde_json::from_slice(&new.unwrap()).unwrap();
    for (key, value) in old.as_object().unwrap() {
        if !["status", "error", "finished"].contains(&key.as_str()) {
            assert_eq!(&new[key], value, "{key}");
        }
    }
    assert_eq!(new["error_code"], "interrupted");
}

#[test]
fn old_jobs_run_again_and_are_deleted_like_the_others() {
    let place = Place::new();
    write_workspace(&place);
    let library = place.open();
    // A file sent by a phone lives in the folder of its job, and moves with it.
    let new = library.rerun(&id(FAILED), &Request::default()).unwrap();
    assert_eq!(finished(&library, &new.id).state, JobState::Done);
    assert_eq!(new.options.whisper_model, WhisperModel::Base);
    let media = library.media(&new.id).unwrap().path;
    assert!(media.starts_with(place.root().join(new.id.as_str())));
    assert_eq!(fs::read(media).unwrap(), b"video");
    assert!(!place.root().join(FAILED).exists());

    for job in library.list() {
        library.delete(&job.id).unwrap();
    }
    drop(library);
    let library = place.open();
    assert!(library.list().is_empty());
    for kept in [
        "uploads/piece",
        "20260726-130000-9999/audio.wav",
        "notes.txt",
    ] {
        assert!(place.root().join(kept).exists(), "{kept}");
    }
    assert!(place.path("out").join("analysis.json").exists());
}
