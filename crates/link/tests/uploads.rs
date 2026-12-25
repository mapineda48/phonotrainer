//! The files that a phone sends: `android/docs/server-contract.md`, 6.6 and 4.7.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{convert::Infallible, fs, time::Duration};

use aws_lc_rs::digest::{SHA256, digest};
use data_encoding::HEXLOWER;
use http_body_util::{
    BodyExt as _,
    channel::{Channel, Sender},
};
use hyper::{StatusCode, body::Bytes};
use pt_domain::ports::phone_library::{PhoneError, PhoneLimits};
use serde_json::{Value, json};
use tokio::{
    task::JoinHandle,
    time::{Instant, sleep},
};

use common::{
    DAY, MINUTE,
    library::{FakeLibrary, noise},
    phone::{Key, Reply, Session},
    place::Place,
};

const KEY: &str = "00000000-0000-4000-8000-000000000003";
const OTHER_KEY: &str = "00000000-0000-4000-8000-000000000004";
const CHUNK: usize = 8 << 20;
const SECOND: Duration = Duration::from_secs(1);

async fn place() -> (Place, Session, Key) {
    let key = Key::new();
    let place = Place::new(FakeLibrary::new([]), &[&key]).await;
    let phone = place.connect(&key).await;
    (place, phone, key)
}

fn declaration(key: &str, content: &[u8]) -> Value {
    json!({
        "client_request_id": key,
        "file_name": "VID_0001.mp4",
        "bytes": content.len(),
        "sha256": HEXLOWER.encode(digest(&SHA256, content).as_ref()),
        "separate_dialogue": false,
    })
}

impl Session {
    async fn declare(&mut self, key: &str, content: &[u8]) -> Reply {
        self.order("POST", "uploads", &declaration(key, content))
            .await
    }

    async fn put(&mut self, key: &str, content: &[u8]) -> Reply {
        let headers = [("content-type", "application/octet-stream")];
        let path = format!("/api/phone/uploads/{key}");
        self.ask("PUT", &path, &headers, content.to_vec()).await
    }

    async fn patch(&mut self, key: &str, offset: usize, piece: &[u8]) -> Reply {
        let offset = offset.to_string();
        let path = format!("/api/phone/uploads/{key}");
        self.ask("PATCH", &path, &patch(&offset), piece.to_vec())
            .await
    }

    async fn offset(&mut self, key: &str) -> usize {
        let state = self.read(&format!("uploads/{key}")).await;
        assert_eq!(state["state"], "open");
        let offset = state["upload"]["offset"].as_u64().unwrap();
        offset.try_into().unwrap()
    }

    /// A body that the test sends when it wants to.
    fn slowly(
        &self,
        method: &'static str,
        key: &str,
        length: usize,
    ) -> (Sender<Bytes, Infallible>, JoinHandle<(StatusCode, Bytes)>) {
        let (sender, body) = Channel::new(1);
        let mut phone = self.another();
        let path = format!("/api/phone/uploads/{key}");
        let answer = tokio::spawn(async move {
            let length = length.to_string();
            let mut headers = patch("0").to_vec();
            headers.push(("content-length", &length));
            let body = body.boxed_unsync();
            let answer = phone.start(method, &path, &headers, body).await.unwrap();
            let status = answer.status();
            (
                status,
                answer.into_body().collect().await.unwrap().to_bytes(),
            )
        });
        (sender, answer)
    }
}

fn patch(offset: &str) -> [(&'static str, &str); 2] {
    [
        ("content-type", "application/offset+octet-stream"),
        ("upload-offset", offset),
    ]
}

fn code(answer: &(StatusCode, Bytes)) -> (u16, String) {
    let content: Value = serde_json::from_slice(&answer.1).unwrap();
    let code = content["code"].as_str().unwrap().to_owned();
    (answer.0.as_u16(), code)
}

#[tokio::test(start_paused = true)]
async fn a_whole_file_becomes_a_job() {
    let (place, mut phone, _) = place().await;
    let content = noise(1_500_000);
    let declared = phone.declare(KEY, &content).await;
    assert_eq!(declared.status, 201);
    let open = json!({
        "state": "open",
        "upload": {
            "client_request_id": KEY,
            "offset": 0,
            "bytes": 1_500_000,
            "expires_at": "2026-12-27T12:00:00+00:00",
            "max_chunk_bytes": CHUNK,
            "resumable": true,
        }
    });
    assert_eq!(declared.json(), open);
    let again = phone.declare(KEY, &content).await;
    assert_eq!((again.status.as_u16(), again.json()), (200, open));

    let sent = phone.put(KEY, &content).await;
    assert_eq!(sent.status, 201);
    let job = &sent.json()["job"];
    assert_eq!(job["source"]["file_name"], "VID_0001.mp4");
    assert_eq!(job["client_request_id"], KEY);
    assert_eq!(job["options"]["separate_dialogue"], false);
    assert!(place.library.received() == [&*content]);
    assert_eq!(place.uploads(), [""; 0]);

    // The answer was lost: however the phone asks, it is the same job.
    let done = json!({"state": "done", "job": job});
    let declared = phone.declare(KEY, &content).await;
    assert_eq!(
        (declared.status.as_u16(), declared.json()),
        (200, done.clone())
    );
    assert_eq!(phone.read(&format!("uploads/{KEY}")).await, done);
    for again in [
        phone.put(KEY, &content).await,
        phone.patch(KEY, 0, &content).await,
    ] {
        assert_eq!(again.status, 200);
        assert_eq!(again.json(), json!({"job": job}));
    }
    assert_eq!(place.library.ids().len(), 1);
    let another = phone.declare(KEY, &content[1..]).await;
    assert_eq!(another.code(), (409, "key_conflict".into()));
}

#[tokio::test(start_paused = true)]
async fn a_file_arrives_in_pieces() {
    let (place, mut phone, _) = place().await;
    let content = noise(CHUNK + 1000);
    phone.declare(KEY, &content).await;
    let first = phone.patch(KEY, 0, &content[..CHUNK]).await;
    assert_eq!((first.status.as_u16(), first.body.len()), (204, 0));
    assert_eq!(first.header("upload-offset"), Some("8388608"));
    assert_eq!(phone.offset(KEY).await, CHUNK);

    // Its answer was lost, and the phone sends it again.
    let again = phone.patch(KEY, 0, &content[..CHUNK]).await;
    assert_eq!(again.code(), (409, "offset_mismatch".into()));
    assert_eq!(again.json()["offset"], CHUNK);

    let last = phone.patch(KEY, CHUNK, &content[CHUNK..]).await;
    assert_eq!(last.status, 201);
    assert_eq!(last.json()["job"]["client_request_id"], KEY);
    assert!(place.library.received() == [content]);
}

/// The cable is pulled in the middle of a piece, and once the application closes as well.
#[tokio::test(start_paused = true)]
async fn an_upload_that_is_cut_goes_on_and_is_the_same() {
    let (mut place, mut phone, key) = place().await;
    let content = noise(3_000_000);
    phone.declare(KEY, &content).await;
    for restarts in [false, true, false, true] {
        let from = phone.offset(KEY).await;
        let rest = &content[from..];
        let (mut sender, answer) = {
            let (sender, body) = Channel::<Bytes>::new(1);
            let mut phone = phone.another();
            let (offset, length) = (from.to_string(), rest.len().to_string());
            let path = format!("/api/phone/uploads/{KEY}");
            let answer = tokio::spawn(async move {
                let mut headers = patch(&offset).to_vec();
                headers.push(("content-length", &length));
                phone
                    .start("PATCH", &path, &headers, body.boxed_unsync())
                    .await
                    .is_ok()
            });
            (sender, answer)
        };
        let piece = Bytes::copy_from_slice(&rest[..600_000]);
        sender.send_data(piece).await.unwrap();
        // Until some of it is in the disk.
        while phone.offset(KEY).await == from {
            sleep(Duration::from_millis(1)).await;
        }
        drop(phone);
        answer.abort();
        drop(sender);
        if restarts {
            place = place.restart().await;
        }
        phone = place.connect(&key).await;
        // The session that was lost ends by itself.
        while phone.patch(KEY, 0, b"-").await.code().1 == "upload_busy" {
            sleep(SECOND).await;
        }
    }
    let from = phone.offset(KEY).await;
    assert!(from > 1_000_000, "{from}");
    let last = phone.patch(KEY, from, &content[from..]).await;
    assert_eq!(last.status, 201);
    assert!(place.library.received() == [content]);
}

#[tokio::test(start_paused = true)]
async fn a_piece_has_to_be_the_one_that_is_missing() {
    let (place, mut phone, _) = place().await;
    let content = noise(CHUNK + 1000);
    phone.declare(KEY, &content).await;
    phone.patch(KEY, 0, &content[..100]).await;
    for (from, piece, status, wrong) in [
        (0, &content[..100], 409, "offset_mismatch"),
        (101, &content[101..200], 409, "offset_mismatch"),
        (100, &content[..=CHUNK], 413, "chunk_too_large"),
        (100, &content[..0], 400, "invalid_request"),
    ] {
        let reply = phone.patch(KEY, from, piece).await;
        assert_eq!(reply.code(), (status, wrong.into()), "{from}");
    }
    let path = format!("/api/phone/uploads/{KEY}");
    for headers in [
        &[][..],
        &[("content-type", "application/offset+octet-stream")],
        &[("upload-offset", "100")],
        &patch("-100"),
    ] {
        let reply = phone.ask("PATCH", &path, headers, "abc").await;
        assert_eq!(reply.code(), (400, "invalid_request".into()));
    }
    assert_eq!(phone.offset(KEY).await, 100);

    // More than there is left.
    phone.declare(OTHER_KEY, &content[..200]).await;
    let reply = phone.patch(OTHER_KEY, 0, &content[..201]).await;
    assert_eq!(reply.code(), (400, "length_mismatch".into()));
    let reply = phone.put(OTHER_KEY, &content[..199]).await;
    assert_eq!(reply.code(), (400, "length_mismatch".into()));
    for unknown in ["00000000-0000-4000-8000-000000000009", "nothing"] {
        for reply in [
            phone.put(unknown, b"abc").await,
            phone.patch(unknown, 0, b"abc").await,
            phone.fetch(&format!("uploads/{unknown}"), &[]).await,
        ] {
            assert_eq!(reply.code(), (404, "unknown_upload".into()));
        }
    }
    assert!(place.library.received().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_file_that_arrives_damaged_is_sent_again() {
    let (place, mut phone, _) = place().await;
    let content = noise(1000);
    phone.declare(KEY, &content).await;
    let mut damaged = content.clone();
    damaged[500] ^= 1;
    let reply = phone.put(KEY, &damaged).await;
    assert_eq!(reply.code(), (422, "checksum_mismatch".into()));
    assert_eq!(phone.offset(KEY).await, 0);
    phone.patch(KEY, 0, &damaged[..600]).await;
    let reply = phone.patch(KEY, 600, &content[600..]).await;
    assert_eq!(reply.code(), (422, "checksum_mismatch".into()));
    assert_eq!(phone.offset(KEY).await, 0);
    // Whole, wherever it was.
    phone.patch(KEY, 0, &damaged[..600]).await;
    assert_eq!(phone.put(KEY, &content).await.status, 201);
    assert!(place.library.received() == [content]);
}

#[tokio::test(start_paused = true)]
async fn a_file_is_refused_before_it_is_sent() {
    let (place, mut phone, _) = place().await;
    place.library.limit(PhoneLimits {
        max_bytes: 1000,
        ..PhoneLimits::default()
    });
    let content = noise(1001);
    for (change, status, wrong) in [
        (json!({}), 413, "too_large"),
        (json!({"bytes": 0}), 400, "invalid_request"),
        (json!({"bytes": -1}), 400, "invalid_request"),
        (json!({"bytes": 1.5}), 400, "invalid_request"),
        (json!({"sha256": "00"}), 400, "invalid_request"),
        (json!({"sha256": "x".repeat(64)}), 400, "invalid_request"),
        (json!({"file_name": "notes.txt"}), 400, "unsupported_type"),
        (json!({"file_name": "../a.mp4"}), 400, "invalid_request"),
        (json!({"file_name": null}), 400, "invalid_request"),
    ] {
        let mut order = declaration(KEY, &content);
        for (name, value) in change.as_object().unwrap() {
            order[name] = value.clone();
        }
        let reply = phone.order("POST", "uploads", &order).await;
        assert_eq!(reply.code(), (status, wrong.into()), "{change}");
    }
    assert_eq!(place.uploads(), [""; 0]);
}

/// What has been accepted has its place, however little of it has arrived.
#[tokio::test(start_paused = true)]
async fn files_are_accepted_while_there_is_room_for_all_of_them() {
    let (place, mut phone, _) = place().await;
    let margin = 2 << 30;
    place.library.free(Some(margin + 2500));
    let content = noise(1000);
    let hello = phone.read("hello").await;
    assert_eq!(hello["capabilities"]["free_bytes"], margin + 2500);
    assert_eq!(phone.declare(KEY, &content).await.status, 201);
    let hello = phone.read("hello").await;
    assert_eq!(hello["capabilities"]["free_bytes"], margin + 1500);
    assert_eq!(phone.declare(OTHER_KEY, &content).await.status, 201);
    let third = "00000000-0000-4000-8000-000000000005";
    let reply = phone.declare(third, &content).await;
    assert_eq!(reply.code(), (507, "no_space".into()));

    // What has arrived is no longer free, so it does not count twice.
    phone.patch(KEY, 0, &content[..600]).await;
    place.library.free(Some(margin + 1900));
    let hello = phone.read("hello").await;
    assert_eq!(hello["capabilities"]["free_bytes"], margin + 500);

    // Something else filled the disk meanwhile.
    place.library.free(Some(margin + 1399));
    for reply in [
        phone.patch(KEY, 600, &content[600..]).await,
        phone.put(OTHER_KEY, &content).await,
    ] {
        assert_eq!(reply.code(), (507, "no_space".into()));
    }
    assert_eq!(phone.offset(KEY).await, 600);
    let path = format!("uploads/{OTHER_KEY}");
    assert_eq!(phone.order("DELETE", &path, &Value::Null).await.status, 204);
    assert_eq!(phone.patch(KEY, 600, &content[600..]).await.status, 201);
}

#[tokio::test(start_paused = true)]
async fn a_phone_has_four_unfinished_uploads() {
    let keys = [Key::new(), Key::new()];
    let place = Place::new(FakeLibrary::new([]), &[&keys[0], &keys[1]]).await;
    let mut phone = place.connect(&keys[0]).await;
    let id = |number| format!("00000000-0000-4000-8000-00000000010{number}");
    for number in 0..4 {
        assert_eq!(phone.declare(&id(number), b"abc").await.status, 201);
    }
    let reply = phone.declare(&id(4), b"abc").await;
    assert_eq!(reply.code(), (409, "upload_busy".into()));
    assert_eq!(
        reply.json()["detail"],
        "Too many unfinished uploads from this phone."
    );
    let mut other = place.connect(&keys[1]).await;
    assert_eq!(other.declare(&id(4), b"abc").await.status, 201);

    // The files are called like the keys, so one key is of one phone.
    let reply = other.declare(&id(0), b"abc").await;
    assert_eq!(reply.code(), (409, "key_conflict".into()));
    for reply in [
        other.put(&id(0), b"abc").await,
        other.fetch(&format!("uploads/{}", id(0)), &[]).await,
    ] {
        assert_eq!(reply.code(), (404, "unknown_upload".into()));
    }
    let path = format!("uploads/{}", id(0));
    assert_eq!(other.order("DELETE", &path, &Value::Null).await.status, 204);
    assert_eq!(phone.offset(&id(0)).await, 0);

    assert_eq!(phone.put(&id(0), b"abc").await.status, 201);
    assert_eq!(phone.declare(&id(5), b"abc").await.status, 201);
}

#[tokio::test(start_paused = true)]
async fn a_key_is_of_one_thing() {
    let (_place, mut phone, _) = place().await;
    phone.declare(KEY, b"abc").await;
    let reply = phone.declare(KEY, b"abd").await;
    assert_eq!(reply.code(), (409, "key_conflict".into()));
    let link = json!({"client_request_id": KEY, "url": "https://example.com/a"});
    let reply = phone.order("POST", "jobs/link", &link).await;
    assert_eq!(reply.code(), (409, "key_conflict".into()));
    let path = "jobs/20261010-091503-4be1/rerun";
    let order = json!({"client_request_id": KEY});
    let reply = phone.order("POST", path, &order).await;
    assert_eq!(reply.code(), (409, "key_conflict".into()));
}

#[tokio::test(start_paused = true)]
async fn an_upload_that_is_abandoned_leaves_nothing() {
    let (place, mut phone, _) = place().await;
    let content = noise(1_000_000);
    phone.declare(KEY, &content).await;
    let (mut sender, answer) = phone.slowly("PUT", KEY, content.len());
    let piece = Bytes::copy_from_slice(&content[..500_000]);
    sender.send_data(piece).await.unwrap();
    while phone.offset(KEY).await == 0 {
        sleep(Duration::from_millis(1)).await;
    }
    assert_eq!(place.uploads().len(), 2);
    let path = format!("uploads/{KEY}");
    for _ in 0..2 {
        let reply = phone.order("DELETE", &path, &Value::Null).await;
        assert_eq!((reply.status.as_u16(), reply.body.len()), (204, 0));
        assert_eq!(place.uploads(), [""; 0]);
    }
    assert_eq!(code(&answer.await.unwrap()), (409, "upload_busy".into()));
    let reply = phone.order("DELETE", "uploads/nothing", &Value::Null).await;
    assert_eq!(reply.status, 204);
    // The key can be of another file now.
    assert_eq!(phone.declare(KEY, b"abc").await.status, 201);
}

#[tokio::test(start_paused = true)]
async fn one_file_of_a_phone_arrives_at_a_time() {
    let (place, mut phone, _) = place().await;
    phone.declare(KEY, b"abcdef").await;
    phone.declare(OTHER_KEY, b"abcdef").await;
    let (mut first, answer) = phone.slowly("PATCH", KEY, 6);
    first.send_data("abc".into()).await.unwrap();
    sleep(Duration::from_millis(9_900)).await;
    for reply in [
        phone.put(KEY, b"abcdef").await,
        phone.put(OTHER_KEY, b"abcdef").await,
        phone.patch(OTHER_KEY, 0, b"abc").await,
    ] {
        assert_eq!(reply.code(), (409, "upload_busy".into()));
    }

    // Silent for ten seconds, it gives way to the same file and to no other.
    sleep(SECOND).await;
    let reply = phone.put(OTHER_KEY, b"abcdef").await;
    assert_eq!(reply.code(), (409, "upload_busy".into()));
    assert_eq!(phone.put(KEY, b"abcdef").await.status, 201);
    assert_eq!(code(&answer.await.unwrap()), (409, "upload_busy".into()));
    assert!(place.library.received() == [b"abcdef"]);
    assert_eq!(phone.put(OTHER_KEY, b"abcdef").await.status, 201);
}

#[tokio::test(start_paused = true)]
async fn a_body_that_goes_silent_is_given_up_with_what_it_brought() {
    let (_place, mut phone, _) = place().await;
    phone.declare(KEY, b"abcdef").await;
    let (mut sender, answer) = phone.slowly("PATCH", KEY, 6);
    // Slow is not silent.
    for piece in ["a", "b", "c"] {
        sleep(Duration::from_secs(29)).await;
        sender.send_data(piece.into()).await.unwrap();
    }
    let before = Instant::now();
    assert_eq!(
        code(&answer.await.unwrap()),
        (400, "length_mismatch".into())
    );
    assert_eq!(before.elapsed().as_secs(), 30);
    assert_eq!(phone.offset(KEY).await, 3);
    assert_eq!(phone.patch(KEY, 3, b"def").await.status, 201);
}

#[tokio::test(start_paused = true)]
async fn an_upload_is_forgotten_after_two_days_without_a_byte() {
    let (place, mut phone, key) = place().await;
    phone.declare(KEY, b"abcdef").await;
    sleep(DAY).await;
    phone.patch(KEY, 0, b"abc").await;
    sleep(2 * DAY - MINUTE).await;
    assert_eq!(phone.offset(KEY).await, 3);
    // As old when the application starts again.
    let place = place.restart().await;
    let mut phone = place.connect(&key).await;
    assert_eq!(phone.offset(KEY).await, 3);
    sleep(MINUTE).await;
    let reply = phone.fetch(&format!("uploads/{KEY}"), &[]).await;
    assert_eq!(reply.code(), (404, "unknown_upload".into()));
    sleep(60 * MINUTE).await;
    assert_eq!(place.uploads(), [""; 0]);
    // The same one from the beginning.
    let again = phone.declare(KEY, b"abcdef").await;
    assert_eq!(again.status, 201);

    drop(phone);
    let folder = place.kept().join("uploads");
    fs::write(folder.join("something.part"), b"left behind").unwrap();
    let place = place.restart().await;
    assert_eq!(place.uploads(), [format!("{KEY}.json")]);
}

/// The application closes after the file is a job and before the upload is forgotten, or after
/// the file has arrived and before it is a job.
#[tokio::test(start_paused = true)]
async fn a_file_is_one_job_wherever_the_application_closes() {
    let (place, mut phone, key) = place().await;
    phone.declare(KEY, b"abcdef").await;
    let record = place.kept().join("uploads").join(format!("{KEY}.json"));
    let kept = fs::read(&record).unwrap();
    let sent = phone.put(KEY, b"abcdef").await;
    assert_eq!(sent.status, 201);
    drop(phone);
    fs::write(&record, kept).unwrap();
    let place = place.restart().await;
    assert_eq!(place.uploads(), [""; 0]);
    let mut phone = place.connect(&key).await;
    let state = phone.read(&format!("uploads/{KEY}")).await;
    assert_eq!(state["job"]["id"], sent.json()["job"]["id"]);

    place.library.refuse_files(Some(PhoneError::ServerError));
    phone.declare(OTHER_KEY, b"abcdef").await;
    let reply = phone.put(OTHER_KEY, b"abcdef").await;
    assert_eq!(reply.code(), (500, "server_error".into()));
    drop(phone);
    let place = place.restart().await;
    let mut phone = place.connect(&key).await;
    let reply = phone.declare(OTHER_KEY, b"abcdef").await;
    assert_eq!(reply.code(), (500, "server_error".into()));
    // There is nothing left to send, only to ask how it goes.
    place.library.refuse_files(None);
    let state = phone.read(&format!("uploads/{OTHER_KEY}")).await;
    assert_eq!(state["state"], "done");
    assert_eq!(place.library.received().len(), 2);
}

/// The phone goes away just when the last byte has arrived.
#[tokio::test(start_paused = true)]
async fn a_file_that_arrived_is_a_job_even_if_nobody_waits_for_it() {
    let (place, mut phone, key) = place().await;
    phone.declare(KEY, b"abcdef").await;
    let (mut sender, answer) = phone.slowly("PUT", KEY, 6);
    sender.send_data("abcdef".into()).await.unwrap();
    drop(sender);
    while place.library.ids().is_empty() {
        tokio::task::yield_now().await;
    }
    answer.abort();
    drop(phone);
    let mut phone = place.connect(&key).await;
    let state = phone.read(&format!("uploads/{KEY}")).await;
    assert_eq!(state["state"], "done");
    assert_eq!(place.library.ids().len(), 1);
}

/// Nothing of where the computer keeps things, whatever goes wrong with them.
#[tokio::test(start_paused = true)]
async fn a_disk_that_fails_says_nothing_of_itself() {
    let (place, mut phone, _) = place().await;
    phone.declare(KEY, b"abcdef").await;
    let folder = place.kept().join("uploads");
    fs::remove_dir_all(&folder).unwrap();
    for reply in [
        phone.put(KEY, b"abcdef").await,
        phone.declare(OTHER_KEY, b"abcdef").await,
    ] {
        assert_eq!(reply.code(), (500, "server_error".into()));
        let expected = json!({"detail": "The computer could not do it.", "code": "server_error"});
        assert_eq!(reply.json(), expected);
    }
    fs::create_dir(&folder).unwrap();
    assert_eq!(phone.put(KEY, b"abcdef").await.status, 201);
}
