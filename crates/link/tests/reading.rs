//! What a phone reads of the library: `android/docs/server-contract.md`, 6.2 to 6.4 and 6.8.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{sync::Arc, time::Duration};

use aws_lc_rs::digest::{SHA256, digest};
use data_encoding::HEXLOWER;
use http_body_util::BodyExt as _;
use hyper::body::Bytes;
use pt_domain::{
    job::Stage,
    ports::phone_library::{ArtifactName, MediaFacts, MediaKind, PhoneSource, ProblemCode},
};
use pt_link::{Computer, Remote};
use serde_json::{Value, json};

use common::{
    START,
    library::{FakeJob, FakeLibrary, noise},
    phone::{Dial, Key, Sent, Session},
    place::{Place, VERSION, cut_after},
};

const DONE: &str = "20261010-091503-4be1";
const FAILED: &str = "20261010-093000-7c2a";
const KEY: &str = "00000000-0000-4000-8000-000000000001";
const OTHER_KEY: &str = "00000000-0000-4000-8000-000000000002";

fn sha256(content: &[u8]) -> String {
    HEXLOWER.encode(digest(&SHA256, content).as_ref())
}

/// The two jobs that the contract shows.
fn library() -> Arc<FakeLibrary> {
    let mut failed = FakeJob::link(FAILED)
        .of("dev_0", OTHER_KEY)
        .running(Stage::Download, Some(0.1))
        .failed(
            ProblemCode::DownloadForbidden,
            "The website refused the download.",
        );
    failed.job.source = PhoneSource::Link {
        url: "https://x.com/someone/status/1234567890".into(),
        site: pt_domain::ports::phone_library::Site::X,
        audio_only: false,
    };
    FakeLibrary::new([FakeJob::link(DONE).of("dev_0", KEY).done(700_000), failed])
}

async fn place(library: Arc<FakeLibrary>) -> (Place, Session, Key) {
    let key = Key::new();
    let place = Place::new(library, &[&key]).await;
    let phone = place.connect(&key).await;
    (place, phone, key)
}

/// The names of the fields, in the order of the contract.
fn fields(value: &Value) -> Vec<&str> {
    value
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect()
}

/// The first block of JSON after some words of the contract.
fn example(after: &str) -> Value {
    let contract = include_str!("../../../android/docs/server-contract.md");
    let text = contract.split_once(after).unwrap().1;
    let text = text.split_once("```json\n").unwrap().1;
    serde_json::from_str(text.split_once("```").unwrap().0).unwrap()
}

#[tokio::test(start_paused = true)]
async fn a_finished_job_is_the_one_of_the_contract() {
    let (_place, mut phone, _) = place(library()).await;
    let library = phone.library().await;
    let mut expected = example("**`GET /api/phone/library`** (auth)");
    assert_eq!(fields(&library), fields(&expected));
    assert_eq!(library["api_version"], 8);
    assert_eq!(library["library_id"], expected["library_id"]);
    assert_eq!(library["complete"], true);
    assert!(library["server_id"].as_str().unwrap().starts_with("srv_"));

    expected = example("\n**PhoneJob**\n");
    let mut job = library["jobs"][0].clone();
    assert_eq!(fields(&job), fields(&expected));
    let artifacts = job["artifacts"].take();
    expected["artifacts"].take();
    assert_eq!(job["revision"].as_str().unwrap().len(), 16);
    expected["revision"] = job["revision"].clone();
    expected["device_id"] = "dev_0".into();
    assert_eq!(job, expected);

    // One of them, and all of them.
    let entry = &artifacts[1];
    assert_eq!(fields(entry), fields(&example("#### 6.4.2 Artifact entry")));
    let mix = noise(9_001);
    assert_eq!(
        *entry,
        json!({
            "name": "audio_mix",
            "role": "audio_mix",
            "status": "ready",
            "bytes": 9_001,
            "sha256": sha256(&mix),
            "revision": sha256(&mix)[..16],
            "content_type": "audio/wav",
            "url": format!("/api/phone/jobs/{DONE}/artifacts/audio_mix"),
            "error": null,
        })
    );
    let names = artifacts.as_array().unwrap().iter();
    let names: Vec<_> = names.map(|file| file["name"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["analysis", "audio_mix", "audio_dialogue", "original"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_failed_job_is_the_one_of_the_contract() {
    let (_place, mut phone, _) = place(library()).await;
    let mut expected = example("Failed link job (download refused)");
    let job = phone.read(&format!("jobs/{FAILED}")).await;
    assert_eq!(fields(&job), fields(&expected));
    expected["revision"] = job["revision"].clone();
    expected["device_id"] = "dev_0".into();
    // Here the library says how far it got, and what a person reads is ours.
    expected["progress"] = json!({
        "percent": 1, "segment": null, "segments": null, "download_percent": 10,
    });
    expected["started"] = job["started"].clone();
    expected["created"] = job["created"].clone();
    expected["error"]["message"] = "The website refused the download.".into();
    assert_eq!(expected["error"]["downloader_version"], VERSION);
    assert_eq!(job, expected);

    // The requests that made them.
    let asked = phone.read(&format!("requests/{OTHER_KEY}")).await;
    assert_eq!(asked, json!({"job": job}));
}

#[tokio::test(start_paused = true)]
async fn a_job_says_where_it_is_with_the_names_that_the_phone_knows() {
    let (place, mut phone, _) = place(FakeLibrary::new([FakeJob::link(DONE)])).await;
    let job = phone.read(&format!("jobs/{DONE}")).await;
    assert_eq!(
        (&job["stage"], &job["queue_position"]),
        (&Value::Null, &1.into())
    );
    assert_eq!(job["artifacts"], json!([]));
    let revision = job["revision"].clone();
    let mut running = None;
    for (stage, name) in [
        (Stage::Download, "download"),
        (Stage::ExtractAudio, "extract"),
        (Stage::SeparateDialogue, "separate"),
        (Stage::Transcribe, "transcribe"),
        (Stage::RecognizePhones, "phones"),
        (Stage::MeasureProsody, "phones"),
        (Stage::LabelPhenomena, "save"),
        (Stage::Save, "save"),
    ] {
        place
            .library
            .change(DONE, |job| job.running(stage, Some(0.5)));
        let job = phone.read(&format!("jobs/{DONE}")).await;
        assert_eq!(job["stage"], name);
        let downloaded = &job["progress"]["download_percent"];
        assert_eq!(downloaded.is_null(), stage != Stage::Download);
        // It changes with the status, and not with how far it got.
        assert_ne!(job["revision"], revision);
        let running = running.get_or_insert_with(|| job["revision"].clone());
        assert_eq!(job["revision"], *running);
    }
}

#[tokio::test(start_paused = true)]
async fn a_phone_does_not_learn_whose_the_job_of_another_is() {
    let mut upload = FakeJob::queued(
        DONE,
        PhoneSource::Upload {
            file_name: "VID_0001.mp4".into(),
        },
    )
    .of("dev_1", KEY);
    upload.job.separate_dialogue = false;
    let mut import = FakeJob::queued(FAILED, PhoneSource::Import).done(10);
    import.job.analysis.as_mut().unwrap().dialogue_separation = false;
    let (_place, mut phone, _) = place(FakeLibrary::new([upload, import])).await;
    let library = phone.read("library").await;
    let (upload, import) = (&library["jobs"][0], &library["jobs"][1]);
    assert_eq!(upload["own"], false);
    assert_eq!(upload["device_id"], Value::Null);
    assert_eq!(upload["client_request_id"], Value::Null);
    assert!(!library.to_string().contains("dev_1"));
    assert_eq!(
        upload["source"],
        json!({"kind": "upload", "url": null, "site": null, "file_name": "VID_0001.mp4"})
    );
    assert_eq!(upload["separation"], "off");
    assert_eq!(import["source"]["kind"], "import");
    // Nobody knows what was asked for where it was made.
    assert_eq!(import["separation"], Value::Null);
    let reply = phone.fetch(&format!("requests/{KEY}"), &[]).await;
    assert_eq!(reply.code(), (404, "unknown_request".into()));
}

#[tokio::test(start_paused = true)]
async fn what_is_not_there_has_its_own_code() {
    let (_place, mut phone, _) = place(library()).await;
    phone.library().await;
    let done = format!("jobs/{DONE}/artifacts");
    for (path, status, code) in [
        ("jobs/20990101-000000-0000".into(), 404, "unknown_job"),
        ("jobs/..".into(), 404, "unknown_job"),
        ("jobs/%2e%2e%2f".into(), 404, "unknown_job"),
        ("requests/none".into(), 404, "unknown_request"),
        (format!("{done}/report"), 404, "unknown_artifact"),
        (format!("{done}/video_phone"), 404, "unknown_artifact"),
        (format!("{done}/..%2fjob"), 404, "unknown_artifact"),
        (
            format!("jobs/{FAILED}/artifacts/analysis"),
            409,
            "artifact_not_ready",
        ),
        ("jobs/x/artifacts/analysis".into(), 404, "unknown_job"),
        (done, 404, "unknown_route"),
        (String::new(), 404, "unknown_route"),
        ("library/".into(), 404, "unknown_route"),
        (format!("jobs/{DONE}/contour"), 404, "unknown_route"),
        ("progress".into(), 404, "unknown_route"),
    ] {
        let reply = phone.fetch(&path, &[]).await;
        assert_eq!(reply.code(), (status, code.into()), "{path}");
    }
    let reply = phone.order("POST", "library", &Value::Null).await;
    assert_eq!(reply.code(), (404, "unknown_route".into()));
    let reply = phone
        .order(
            "POST",
            &format!("jobs/{DONE}/renditions/video_phone"),
            &Value::Null,
        )
        .await;
    assert_eq!(reply.code(), (404, "unknown_route".into()));
}

#[tokio::test(start_paused = true)]
async fn hello_and_health_say_what_the_computer_can_do() {
    let (place, mut phone, _) = place(library()).await;
    place.library.free(Some(5 << 30));
    let health = phone.read("health").await;
    let example = example("**`GET /api/phone/health`** (auth)");
    assert_eq!(fields(&health), fields(&example));
    assert_eq!(health["name"], "Study desk");
    assert_eq!(health["min_app_version"], 1);
    assert_eq!(health["server_time"], START);
    assert_eq!(
        health["device"],
        json!({"device_id": "dev_0", "name": "Phone 0"})
    );
    assert_eq!(health["queue"], json!({"analyzing": 0, "in_line": 0}));
    assert_eq!(health["low_on_space"], false);
    let capabilities = &health["capabilities"];
    assert_eq!(
        *capabilities,
        json!({
            "link_downloads": true,
            "downloader": {"name": "yt-dlp", "version": VERSION},
            "dialogue_separation": true,
            "resumable_uploads": true,
            "delete_finished": true,
            "renditions": false,
            "phone_video": false,
            "record_compare": false,
            "shared_progress": false,
            "max_upload_bytes": 2_147_483_648_u64,
            "max_chunk_bytes": 8_388_608,
            "max_link_duration_s": 3600,
            "free_bytes": 5_368_709_120_u64,
        })
    );
    let hello = phone.read("hello").await;
    assert_eq!(hello["capabilities"], *capabilities);
    assert_eq!(hello["computer_id"], health["server_id"]);
    // Off, it is not there.
    assert!(hello.get("remote").is_none());

    place.library.free(Some((4 << 30) - 1));
    place
        .library
        .change(FAILED, |job| job.running(Stage::Transcribe, None));
    place.library.put(FakeJob::link("20261010-094000-0001"));
    let health = phone.read("health").await;
    assert_eq!(health["low_on_space"], true);
    assert_eq!(health["queue"], json!({"analyzing": 1, "in_line": 1}));

    // The phone does not take one without this number.
    place.library.free(None);
    let hello = phone.read("hello").await;
    assert_eq!(hello["capabilities"]["free_bytes"], 4_294_967_296_u64);
}

#[tokio::test(start_paused = true)]
async fn hello_says_where_the_computer_is_from_afar() {
    let (place, mut phone, _) = place(library()).await;
    let host = "example.ngrok.app";
    place.link.describe(Computer {
        remote: Some(Remote { host: host.into() }),
        ..Computer::default()
    });
    let hello = phone.read("hello").await;
    assert_eq!(hello["remote"], json!({"host": host}));
}

#[tokio::test(start_paused = true)]
async fn the_reference_says_of_which_version_it_is() {
    let (_place, mut phone, _) = place(library()).await;
    let reply = phone.fetch("reference", &[]).await;
    assert_eq!(reply.header("etag"), Some("\"api-8\""));
    assert_eq!(
        reply.json(),
        json!({
            "api_version": 8,
            "phenomena": [{"key": "flapping"}],
            "languages": ["en"],
        })
    );
}

/// Of the original, from a byte on.
async fn rest(phone: &mut Session, from: usize, tag: &str) -> Bytes {
    let range = format!("bytes={from}-");
    let headers = [("range", &*range), ("if-range", tag)];
    let path = format!("jobs/{DONE}/artifacts/original");
    let reply = phone.fetch(&path, &headers).await;
    assert_eq!(reply.status, 206);
    let expected = format!("bytes {from}-699999/700000");
    assert_eq!(reply.header("content-range"), Some(&*expected));
    let length = (700_000 - from).to_string();
    assert_eq!(reply.header("content-length"), Some(&*length));
    reply.body
}

#[tokio::test(start_paused = true)]
async fn a_file_goes_whole_or_from_where_it_was_left() {
    let (_place, mut phone, _) = place(library()).await;
    let library = phone.library().await;
    let original = &library["jobs"][0]["artifacts"][3];
    let path = original["url"].as_str().unwrap().replace("/api/phone/", "");
    let tag = format!("\"{}\"", original["sha256"].as_str().unwrap());
    let content = noise(700_000);

    let reply = phone.fetch(&path, &[]).await;
    assert_eq!(reply.status, 200);
    assert_eq!(reply.header("etag"), Some(&*tag));
    assert_eq!(reply.header("accept-ranges"), Some("bytes"));
    assert_eq!(reply.header("content-length"), Some("700000"));
    assert_eq!(reply.header("content-type"), Some("video/mp4"));
    assert_eq!(reply.header("content-range"), None);
    assert_eq!(reply.header("content-encoding"), None);
    assert!(reply.body == content);

    for from in [1, 262_143, 262_144, 262_145, 699_999] {
        assert!(
            rest(&mut phone, from, &tag).await == content[from..],
            "{from}"
        );
    }
    let some = phone.fetch(&path, &[("range", "bytes=10-19")]).await;
    assert_eq!(some.status, 206);
    assert_eq!(some.header("content-range"), Some("bytes 10-19/700000"));
    assert!(some.body == content[10..20]);

    // The phone began another file, and this is not the rest of it.
    let other = [("range", "bytes=10-"), ("if-range", "\"other\"")];
    let whole = phone.fetch(&path, &other).await;
    assert_eq!(whole.status, 200);
    assert!(whole.body == content);

    // It already has it whole.
    let nothing = phone
        .fetch(&path, &[("range", "bytes=700000-"), ("if-range", &*tag)])
        .await;
    assert_eq!(nothing.code(), (416, "range_not_satisfiable".into()));
    assert_eq!(nothing.header("content-range"), Some("bytes */700000"));
}

/// The connection is lost after some bytes, whatever they are of.
#[tokio::test(start_paused = true)]
async fn a_download_that_is_cut_anywhere_goes_on_and_is_the_same() {
    let (place, mut phone, key) = place(library()).await;
    let library = phone.library().await;
    let original = &library["jobs"][0]["artifacts"][3];
    let (path, hash) = (original["url"].as_str().unwrap(), &original["sha256"]);
    let tag = format!("\"{}\"", hash.as_str().unwrap());
    for limit in [1_u64, 5_000, 70_000, 300_001, 650_000] {
        let (stream, computer) = cut_after(limit);
        place.serve(computer);
        let mut have = Vec::new();
        if let Ok(mut session) = Session::open(stream, &Dial::with(&key)).await
            && let Ok(answer) = session.start("GET", path, &[], Sent::default()).await
        {
            let mut body = answer.into_body();
            while let Some(Ok(frame)) = body.frame().await {
                have.extend_from_slice(&frame.into_data().unwrap());
            }
        }
        assert!(have.len() < 700_000, "{limit} was not cut");
        let mut phone = place.connect(&key).await;
        have.extend_from_slice(&rest(&mut phone, have.len(), &tag).await);
        assert_eq!(*hash, sha256(&have), "{limit}");
    }
}

#[tokio::test(start_paused = true)]
async fn nobody_waits_for_the_checksum_of_a_large_file() {
    let library = library();
    library.gate(false);
    let (place, mut phone, _) = place(library).await;
    let path = format!("jobs/{DONE}");
    let small = |job: &Value| job["artifacts"][2]["status"] == "ready";
    let job = phone.until(&path, small).await;
    // What lets the phone study is there. The original is still being read.
    let original = &job["artifacts"][3];
    assert_eq!(original["status"], "preparing");
    for unknown in ["bytes", "sha256", "revision", "url"] {
        assert_eq!(original[unknown], Value::Null);
    }
    assert_eq!(original["content_type"], "video/mp4");
    assert_eq!(
        phone
            .fetch(&format!("{path}/artifacts/analysis"), &[])
            .await
            .status,
        200
    );
    let hello = phone.fetch("hello", &[]).await;
    assert_eq!(hello.status, 200);

    place.library.gate(true);
    let ready = |job: &Value| job["artifacts"][3]["status"] == "ready";
    let after = phone.until(&path, ready).await;
    assert_ne!(after["revision"], job["revision"]);
}

#[tokio::test(start_paused = true)]
async fn a_checksum_is_computed_once() {
    let (place, mut phone, key) = place(library()).await;
    let before = phone.library().await;
    let of_each = |place: &Place| {
        let mut opened = place.library.opened();
        opened.sort();
        opened
    };
    let opened = of_each(&place);
    assert_eq!(opened.len(), 4);
    assert_eq!(place.library.examined().len(), 1);
    phone.read("library").await;
    assert_eq!(of_each(&place), opened);

    // Nor when the application starts again.
    let file = place.kept().join("checksums.json");
    while !file.exists() {
        tokio::task::yield_now().await;
    }
    let place = place.restart().await;
    let mut phone = place.connect(&key).await;
    let after = phone.read("library").await;
    assert_eq!(after["jobs"], before["jobs"]);
    assert_eq!(of_each(&place), opened);

    // The analysis was corrected on the computer: it is another file.
    place.library.change(DONE, |mut job| {
        let file = job.file(ArtifactName::Analysis);
        file.content = Some(Arc::new(b"{}".to_vec()));
        file.modified += Duration::from_nanos(100);
        job
    });
    let library = phone.library().await;
    let changed = &library["jobs"][0];
    assert_eq!(changed["artifacts"][0]["sha256"], sha256(b"{}"));
    assert_eq!(changed["artifacts"][0]["bytes"], 2);
    assert_eq!(changed["artifacts"][1], before["jobs"][0]["artifacts"][1]);
    assert_ne!(changed["revision"], before["jobs"][0]["revision"]);
    assert_eq!(place.library.opened().len(), 5);
}

#[tokio::test(start_paused = true)]
async fn checksums_that_cannot_be_read_are_computed_again() {
    let (place, mut phone, key) = place(library()).await;
    let before = phone.library().await;
    let place = place.restart().await;
    std::fs::write(
        place.kept().join("checksums.json"),
        b"{\"version\": 1, \"fi",
    )
    .unwrap();
    let place = place.restart().await;
    let mut phone = place.connect(&key).await;
    assert_eq!(phone.library().await["jobs"], before["jobs"]);
}

#[tokio::test(start_paused = true)]
async fn an_original_that_is_gone_is_unavailable() {
    let library = library();
    library.change(DONE, |mut job| {
        job.file(ArtifactName::Original).content = None;
        job.media = MediaFacts::unknown(MediaKind::Video);
        job
    });
    let (_place, mut phone, _) = place(library).await;
    let library = phone.library().await;
    let original = &library["jobs"][0]["artifacts"][3];
    assert_eq!(original["status"], "unavailable");
    assert_eq!(original["url"], Value::Null);
    let path = format!("jobs/{DONE}/artifacts/original");
    let reply = phone.fetch(&path, &[]).await;
    assert_eq!(reply.code(), (409, "artifact_not_ready".into()));
}

/// A phone that asks and does not read does not make the computer read ahead of it, nor keeps its
/// own connection from answering.
#[tokio::test(start_paused = true)]
async fn a_file_is_read_as_the_phone_takes_it() {
    const SIZE: usize = 20 << 20;
    let library = FakeLibrary::new([FakeJob::link(DONE).done(SIZE)]);
    let (place, mut phone, _) = place(library).await;
    phone.library().await;
    let before = place.library.bytes_read();
    let path = format!("/api/phone/jobs/{DONE}/artifacts/original");
    let mut asked = Vec::new();
    for _ in 0..2 {
        let answer = phone.start("GET", &path, &[], Sent::default()).await;
        asked.push(answer.unwrap());
    }
    tokio::time::sleep(Duration::from_secs(60)).await;
    // This phone accepts 2 MiB of each without reading, and 5 of everything.
    let read = place.library.bytes_read() - before;
    assert!(read <= 2 * (3 << 20), "{read}");
    assert_eq!(phone.fetch("hello", &[]).await.status, 200);

    let mut taken = 0;
    let mut body = asked.remove(0).into_body();
    drop(asked);
    while let Some(frame) = body.frame().await {
        taken += frame.unwrap().into_data().unwrap().len();
    }
    assert_eq!(taken, SIZE);
}
