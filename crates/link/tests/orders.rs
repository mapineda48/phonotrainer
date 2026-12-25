//! What a phone tells the computer to do: `android/docs/server-contract.md`, 6.5, 6.7 and 6.11.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{sync::Arc, time::Duration};

use http_body_util::{BodyExt as _, channel::Channel};
use hyper::body::Bytes;
use pt_domain::{
    job::Stage,
    ports::phone_library::{PhoneSource, ProblemCode},
};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use common::{
    MINUTE,
    library::{FakeJob, FakeLibrary},
    phone::{Key, Session},
    place::Place,
};

const JOB: &str = "20261010-091503-4be1";
const OTHER: &str = "20261010-093000-7c2a";
const KEY: &str = "00000000-0000-4000-8000-000000000001";
const OTHER_KEY: &str = "00000000-0000-4000-8000-000000000002";
const NEW_KEY: &str = "00000000-0000-4000-8000-000000000003";

async fn place(jobs: impl IntoIterator<Item = FakeJob>) -> (Place, Session) {
    let key = Key::new();
    let place = Place::new(FakeLibrary::new(jobs), &[&key]).await;
    let phone = place.connect(&key).await;
    (place, phone)
}

fn failed(id: &str) -> FakeJob {
    FakeJob::link(id).of("dev_0", KEY).failed(
        ProblemCode::Network,
        "The computer could not reach the website.",
    )
}

#[tokio::test(start_paused = true)]
async fn a_link_asked_for_twice_is_one_job() {
    let (place, mut phone) = place([]).await;
    let order = json!({
        "client_request_id": KEY.to_uppercase(),
        "url": "https://youtu.be/abc123def45",
        "audio_only": true,
        "separate_dialogue": false,
        "something_new": 1,
    });
    let first = phone.order("POST", "jobs/link", &order).await;
    assert_eq!(first.status, 201);
    let first = first.json();
    assert_eq!(first["created"], true);
    let job = &first["job"];
    assert_eq!(job["client_request_id"], KEY);
    assert_eq!(
        job["options"],
        json!({"audio_only": true, "separate_dialogue": false})
    );
    assert_eq!(job["artifacts"], json!([]));

    let again = phone.order("POST", "jobs/link", &order).await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json(), json!({"job": job, "created": false}));
    assert_eq!(place.library.ids().len(), 1);

    let mut another = order.clone();
    another["url"] = "https://example.com/other".into();
    let reply = phone.order("POST", "jobs/link", &another).await;
    assert_eq!(reply.code(), (409, "key_conflict".into()));
}

#[tokio::test(start_paused = true)]
async fn what_is_not_said_about_a_link_is_what_the_computer_does() {
    let (_place, mut phone) = place([]).await;
    for (number, order) in [
        json!({"url": "https://example.com/a"}),
        json!({"url": "https://example.com/a", "audio_only": null, "separate_dialogue": null}),
    ]
    .iter_mut()
    .enumerate()
    {
        order["client_request_id"] = format!("00000000-0000-4000-8000-00000000001{number}").into();
        let reply = phone.order("POST", "jobs/link", order).await;
        let options = json!({"audio_only": false, "separate_dialogue": true});
        assert_eq!(reply.json()["job"]["options"], options);
    }
}

#[tokio::test(start_paused = true)]
async fn a_link_that_cannot_be_has_its_code() {
    let (place, mut phone) = place([]).await;
    for (url, status, code) in [
        ("file:///etc/passwd", 400, "invalid_url"),
        ("https://localhost/", 400, "refused_address"),
        ("https://nowhere.example/", 503, "cannot_check_link"),
    ] {
        let order = json!({"client_request_id": KEY, "url": url});
        let reply = phone.order("POST", "jobs/link", &order).await;
        assert_eq!(reply.code(), (status, code.into()));
    }
    assert!(place.library.ids().is_empty());
}

#[tokio::test(start_paused = true)]
async fn an_order_is_small_and_says_how_long_it_is() {
    let (_place, mut phone) = place([failed(JOB)]).await;
    for path in ["jobs/link", "uploads", &format!("jobs/{JOB}/rerun")] {
        for wrong in [
            json!([]),
            json!({}),
            json!({"client_request_id": "1", "url": "https://example.com/"}),
            json!({"client_request_id": 5, "url": "https://example.com/"}),
        ] {
            let reply = phone.order("POST", path, &wrong).await;
            assert_eq!(reply.code(), (400, "invalid_request".into()), "{wrong}");
        }
        for text in ["", "{", "\u{0}"] {
            let path = format!("/api/phone/{path}");
            let reply = phone.ask("POST", &path, &[], text).await;
            assert_eq!(reply.code(), (400, "invalid_request".into()), "{text:?}");
        }
        let url = format!("https://example.com/{}", "a".repeat(16 << 10));
        let large = json!({"client_request_id": KEY, "url": url});
        let reply = phone.order("POST", path, &large).await;
        assert_eq!(reply.code(), (413, "too_large".into()));

        // It does not say how long it is.
        let (mut sender, body) = Channel::<Bytes>::new(1);
        sender.send_data("{}".into()).await.unwrap();
        drop(sender);
        let path = format!("/api/phone/{path}");
        let answer = phone.start("POST", &path, &[], body.boxed_unsync()).await;
        let answer = answer.unwrap();
        assert_eq!(answer.status(), 411);
        let content = answer.into_body().collect().await.unwrap().to_bytes();
        let content: Value = serde_json::from_slice(&content).unwrap();
        assert_eq!(content["code"], "length_required");
    }
}

#[tokio::test(start_paused = true)]
async fn an_order_that_does_not_arrive_is_not_waited_for() {
    let (_place, mut phone) = place([]).await;
    let (mut sender, body) = Channel::<Bytes>::new(1);
    sender.send_data("{".into()).await.unwrap();
    let before = Instant::now();
    let headers = [("content-length", "100")];
    let answer = phone
        .start(
            "POST",
            "/api/phone/jobs/link",
            &headers,
            body.boxed_unsync(),
        )
        .await;
    assert_eq!(answer.unwrap().status(), 400);
    assert_eq!(before.elapsed().as_secs(), 10);
}

#[tokio::test(start_paused = true)]
async fn only_what_is_not_finished_can_be_cancelled() {
    let running = FakeJob::link(JOB).of("dev_0", KEY);
    let (_place, mut phone) = place([
        running.running(Stage::Transcribe, None),
        FakeJob::link(OTHER).of("dev_0", OTHER_KEY).done(10),
        FakeJob::link("20261010-100000-0001").of("dev_1", KEY),
    ])
    .await;
    let path = format!("jobs/{JOB}/cancel");
    let reply = phone.order("POST", &path, &Value::Null).await;
    assert_eq!(reply.status, 200);
    let job = &reply.json()["job"];
    assert_eq!(job["status"], "cancelled");
    assert_eq!(job["error"]["code"], "cancelled");
    // Only what the downloader can be blamed for says which one it was.
    assert!(job["error"].get("downloader_version").is_none());
    let again = phone.order("POST", &path, &Value::Null).await;
    assert_eq!(again.json()["job"], *job);

    let late = format!("jobs/{OTHER}/cancel");
    let reply = phone.order("POST", &late, &Value::Null).await;
    assert_eq!(reply.code(), (409, "already_finished".into()));
    assert_eq!(reply.json()["job"]["id"], OTHER);
    assert_eq!(reply.json()["job"]["status"], "done");

    for (id, status, code) in [
        ("20261010-100000-0001", 403, "not_own_job"),
        ("20261010-100000-0002", 404, "unknown_job"),
        ("everything", 404, "unknown_job"),
    ] {
        let path = format!("jobs/{id}/cancel");
        let reply = phone.order("POST", &path, &Value::Null).await;
        assert_eq!(reply.code(), (status, code.into()));
    }
}

#[tokio::test(start_paused = true)]
async fn only_a_failed_job_of_the_phone_can_be_removed() {
    let (place, mut phone) = place([
        failed(JOB),
        FakeJob::link(OTHER).of("dev_0", OTHER_KEY).done(10),
        FakeJob::link("20261010-100000-0001").of("dev_1", KEY),
    ])
    .await;
    let reply = phone
        .order("DELETE", &format!("jobs/{JOB}"), &Value::Null)
        .await;
    assert_eq!((reply.status.as_u16(), reply.body.len()), (204, 0));
    assert_eq!(place.library.ids().len(), 2);
    for (id, status, code) in [
        (JOB, 404, "unknown_job"),
        (OTHER, 409, "not_deletable"),
        ("20261010-100000-0001", 403, "not_own_job"),
    ] {
        let reply = phone
            .order("DELETE", &format!("jobs/{id}"), &Value::Null)
            .await;
        assert_eq!(reply.code(), (status, code.into()));
    }
}

#[tokio::test(start_paused = true)]
async fn a_job_that_failed_runs_again_once() {
    let upload = PhoneSource::Upload {
        file_name: "VID_0001.mp4".into(),
    };
    let (place, mut phone) = place([
        failed(JOB),
        FakeJob::queued(OTHER, upload)
            .of("dev_0", OTHER_KEY)
            .failed(ProblemCode::Interrupted, "It was interrupted."),
    ])
    .await;
    let order = json!({"client_request_id": NEW_KEY, "audio_only": true});
    let path = format!("jobs/{JOB}/rerun");
    let first = phone.order("POST", &path, &order).await;
    assert_eq!(first.status, 201);
    let first = first.json();
    assert_eq!(first["replaced"], JOB);
    assert_eq!(first["job"]["rerun_of"], JOB);
    assert_eq!(first["job"]["options"]["audio_only"], true);
    // The answer was lost, and the old job is no longer there.
    let again = phone.order("POST", &path, &order).await;
    assert_eq!(again.status, 200);
    assert_eq!(again.json(), first);
    assert_eq!(place.library.ids().len(), 2);

    let other = format!("jobs/{OTHER}/rerun");
    let reply = phone.order("POST", &other, &order).await;
    assert_eq!(reply.code(), (409, "key_conflict".into()));
    let order = json!({"client_request_id": KEY, "audio_only": true});
    let reply = phone.order("POST", &other, &order).await;
    assert_eq!(reply.code(), (400, "invalid_option".into()));
    let new = format!("jobs/{}/rerun", first["job"]["id"].as_str().unwrap());
    let order = json!({"client_request_id": KEY});
    let reply = phone.order("POST", &new, &order).await;
    assert_eq!(reply.code(), (409, "not_rerunnable".into()));
}

/// The address with which something is deleted.
async fn to_delete(phone: &mut Session, id: &str) -> String {
    let hello = phone.read("hello").await;
    let computer = hello["computer_id"].as_str().unwrap();
    format!("jobs/{id}/delete-finished?server_id={computer}&library_id=lib_example1")
}

#[tokio::test(start_paused = true)]
async fn a_finished_analysis_is_deleted_whoever_made_it() {
    let (place, mut phone) = place([
        FakeJob::link(JOB).of("dev_1", KEY).done(10),
        FakeJob::queued(OTHER, PhoneSource::Import).done(10),
        failed("20261010-100000-0001"),
    ])
    .await;
    let order = json!({"client_request_id": NEW_KEY});
    for (id, already_gone, imported) in [
        (JOB, false, json!(false)),
        (JOB, true, Value::Null),
        (OTHER, false, json!(true)),
    ] {
        let path = to_delete(&mut phone, id).await;
        let reply = phone.order("POST", &path, &order).await;
        assert_eq!(reply.status, 200);
        let expected = json!({"job_id": id, "already_gone": already_gone, "imported": imported});
        assert_eq!(reply.json(), expected);
    }
    // What the phones of the first version also sent.
    let path = to_delete(&mut phone, "20261010-100000-0001").await;
    let reply = phone
        .order("POST", &format!("{path}&body_sha256=00"), &order)
        .await;
    assert_eq!(reply.code(), (409, "not_finished".into()));
    assert_eq!(place.library.ids().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_deletion_is_for_one_library_of_one_computer() {
    let (place, mut phone) = place([FakeJob::link(JOB).done(10)]).await;
    let path = to_delete(&mut phone, JOB).await;
    let order = json!({"client_request_id": NEW_KEY});
    let (address, _) = path.split_once('?').unwrap();
    let another = path.replace("server_id=srv_", "server_id=srv_0");
    let reply = phone.order("POST", &another, &order).await;
    assert_eq!(reply.code(), (409, "different_computer".into()));
    let another = path.replace("lib_example1", "lib_example2");
    let reply = phone.order("POST", &another, &order).await;
    assert_eq!(reply.code(), (409, "library_changed".into()));
    assert_eq!(reply.json()["library_id"], "lib_example1");
    for wrong in [
        address.to_owned(),
        format!("{address}?server_id=srv_a"),
        format!("{address}?library_id=lib_example1"),
        format!("{address}?server_id=&library_id=lib_example1"),
        path.replace(JOB, "everything"),
        path.replace("lib_example1", "../lib"),
    ] {
        let reply = phone.order("POST", &wrong, &order).await;
        assert_eq!(reply.code(), (400, "invalid_request".into()), "{wrong}");
    }
    let reply = phone.order("POST", &path, &json!({})).await;
    assert_eq!(reply.code(), (400, "invalid_request".into()));
    assert_eq!(place.library.ids().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_phone_deletes_twenty_in_ten_minutes_and_no_more() {
    let keys = [Key::new(), Key::new()];
    let library = FakeLibrary::new([FakeJob::link(OTHER).done(10)]);
    let place = Place::new(Arc::clone(&library), &[&keys[0], &keys[1]]).await;
    let mut phone = place.connect(&keys[0]).await;
    let path = to_delete(&mut phone, JOB).await;
    let order = json!({"client_request_id": NEW_KEY});
    for _ in 0..20 {
        assert_eq!(phone.order("POST", &path, &order).await.status, 200);
        sleep(Duration::from_secs(6)).await;
    }
    // Before anything else is looked at.
    let last = to_delete(&mut phone, OTHER).await;
    let reply = phone.order("POST", &last, &json!({})).await;
    assert_eq!(reply.code(), (429, "rate_limited".into()));
    let wait = reply.header("retry-after").unwrap().parse().unwrap();
    assert_eq!(wait, 600 - 20 * 6);
    let mut other = place.connect(&keys[1]).await;
    let another = to_delete(&mut other, JOB).await;
    assert_eq!(other.order("POST", &another, &order).await.status, 200);

    sleep(Duration::from_secs(wait)).await;
    assert_eq!(phone.order("POST", &last, &order).await.status, 200);
    assert!(library.ids().is_empty());
    // Only one has left the ten minutes.
    let reply = phone.order("POST", &last, &order).await;
    assert_eq!(reply.status, 429);
    sleep(10 * MINUTE).await;
    assert_eq!(phone.order("POST", &last, &order).await.status, 200);
}
