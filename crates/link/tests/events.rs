//! The job channel: `android/docs/server-contract.md`, 7, with the lines of `docs/phone-link.md`,
//! 3.4.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{sync::Arc, time::Duration};

use pt_domain::{job::Stage, ports::phone_library::ProblemCode};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

use common::{
    library::{FakeJob, FakeLibrary},
    phone::{Key, Sent, Session},
    place::{Events, Place},
};

const JOB: &str = "20261010-091503-4be1";
const KEY: &str = "00000000-0000-4000-8000-000000000001";
const OTHER_KEY: &str = "00000000-0000-4000-8000-000000000002";

async fn place(library: Arc<FakeLibrary>) -> (Place, Session, Key) {
    let key = Key::new();
    let place = Place::new(library, &[&key]).await;
    let phone = place.connect(&key).await;
    (place, phone, key)
}

/// Past the two messages with which every stream begins.
async fn begun(phone: &mut Session) -> Events {
    let mut events = phone.events().await;
    assert_eq!(events.next().await["type"], "hello");
    assert_eq!(events.next().await["type"], "snapshot");
    events
}

/// The next job event for which this is so.
async fn until(events: &mut Events, is_it: impl Fn(&Value) -> bool) -> Value {
    loop {
        let event = events.next().await;
        assert_eq!(event["type"], "job");
        if is_it(&event["job"]) {
            return event["job"].clone();
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_stream_begins_with_who_answers_and_everything_there_is() {
    let library = FakeLibrary::new([
        FakeJob::link("20261010-093000-7c2a"),
        FakeJob::link(JOB).of("dev_0", KEY).done(1000),
    ]);
    let (_place, mut phone, _) = place(library).await;
    let mut listing = phone.library().await;
    let mut events = phone.events().await;
    assert_eq!(
        events.next().await,
        json!({
            "type": "hello",
            "server_id": listing["server_id"],
            "library_id": "lib_example1",
            "api_version": 8,
        })
    );
    // The same as the listing, without the files.
    for job in listing["jobs"].as_array_mut().unwrap() {
        job.as_object_mut().unwrap().remove("artifacts");
    }
    assert_eq!(
        events.next().await,
        json!({"type": "snapshot", "jobs": listing["jobs"]})
    );
}

#[tokio::test(start_paused = true)]
async fn the_phone_hears_of_a_job_from_its_creation_to_its_deletion() {
    let (place, mut phone, _) = place(FakeLibrary::new([])).await;
    let mut events = phone.events().await;
    events.next().await;
    assert_eq!(events.next().await, json!({"type": "snapshot", "jobs": []}));

    let order = json!({"client_request_id": KEY, "url": "https://example.com/a"});
    let made = phone.order("POST", "jobs/link", &order).await;
    assert_eq!(made.status, 201);
    let job = until(&mut events, |_| true).await;
    let id = job["id"].as_str().unwrap();
    assert_eq!(made.json()["job"]["id"], id);
    assert_eq!(
        (&job["status"], &job["own"]),
        (&"queued".into(), &true.into())
    );

    let library = &place.library;
    for (stage, name) in [
        (Stage::Download, "download"),
        (Stage::Transcribe, "transcribe"),
    ] {
        library.change(id, |job| job.running(stage, Some(0.5)));
        let job = until(&mut events, |job| job["stage"] == name).await;
        assert_eq!(job["status"], "running");
    }
    library.change(id, |job| job.done(1000));
    let first = until(&mut events, |job| job["status"] == "done").await;
    // It does not say so, but its files are not the ones of before once each checksum is known.
    let ready = phone.library().await["jobs"][0].clone();
    if first["revision"] != ready["revision"] {
        until(&mut events, |job| job["revision"] == ready["revision"]).await;
    }

    let order = json!({"client_request_id": OTHER_KEY});
    let hello = phone.read("hello").await;
    let computer = hello["computer_id"].as_str().unwrap();
    let path = format!("jobs/{id}/delete-finished?server_id={computer}&library_id=lib_example1");
    assert_eq!(phone.order("POST", &path, &order).await.status, 200);
    loop {
        let event = events.next().await;
        if event["type"] == "deleted" {
            assert_eq!(event, json!({"type": "deleted", "id": id}));
            break;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_quiet_stream_says_every_fifteen_seconds_that_it_is_alive() {
    let (_place, mut phone, _) = place(FakeLibrary::new([])).await;
    let mut events = begun(&mut phone).await;
    for _ in 0..5 {
        let before = Instant::now();
        assert_eq!(events.line().await.unwrap(), json!({"type": "alive"}));
        let waited = before.elapsed();
        assert!(waited <= Duration::from_millis(15_010), "{waited:?}");
    }
}

/// What the phone hears is what is true when it hears it, and not each thing that happened.
#[tokio::test(start_paused = true)]
async fn a_job_that_changes_all_the_time_is_told_twice_a_second() {
    let (place, mut phone, _) = place(FakeLibrary::new([FakeJob::link(JOB)])).await;
    let mut events = begun(&mut phone).await;
    let library = Arc::clone(&place.library);
    let changing = tokio::spawn(async move {
        for step in 1..=500_u16 {
            let fraction = f32::from(step) / 500.0;
            library.change(JOB, |job| job.running(Stage::Download, Some(fraction)));
            sleep(Duration::from_millis(10)).await;
        }
    });
    let mut last = Instant::now();
    let mut told = 0;
    loop {
        let job = until(&mut events, |_| true).await;
        told += 1;
        assert!(told == 1 || last.elapsed() >= Duration::from_millis(499));
        last = Instant::now();
        if job["progress"]["download_percent"] == 100 {
            break;
        }
    }
    changing.await.unwrap();
    assert!(told <= 12, "{told}");
}

#[tokio::test(start_paused = true)]
async fn a_new_job_and_the_one_it_replaces_arrive_together() {
    let failed = FakeJob::link(JOB)
        .of("dev_0", KEY)
        .failed(ProblemCode::Interrupted, "It was interrupted.");
    let (_place, mut phone, _) = place(FakeLibrary::new([failed])).await;
    let mut events = begun(&mut phone).await;
    let order = json!({"client_request_id": OTHER_KEY});
    let path = format!("jobs/{JOB}/rerun");
    assert_eq!(phone.order("POST", &path, &order).await.status, 201);
    let (first, second) = (events.next().await, events.next().await);
    let mut types = [&first["type"], &second["type"]].map(|name| name.as_str().unwrap());
    types.sort_unstable();
    assert_eq!(types, ["deleted", "job"]);
}

#[tokio::test(start_paused = true)]
async fn a_phone_that_falls_behind_begins_again_with_a_snapshot() {
    let jobs = (0..3000).map(|number| FakeJob::link(&format!("20261010-{number:06}-0000")));
    let (place, mut phone, _) = place(FakeLibrary::new(jobs)).await;
    let mut events = phone.events().await;
    // It does not read, and what is on its way is as much as it accepts.
    let library = Arc::clone(&place.library);
    for round in 0..200_u16 {
        for number in 0..300 {
            let id = format!("20261010-{number:06}-0000");
            let fraction = f32::from(round) / 200.0;
            library.change(&id, |job| job.running(Stage::Download, Some(fraction)));
        }
        sleep(Duration::from_secs(1)).await;
    }
    let read = library.listed();
    assert!(read < 20, "the whole library was read {read} times");
    library.change("20261010-000299-0000", |job| job.done(10));

    // Whatever it had missed, it ends knowing what there is.
    events.next().await;
    let mut snapshots = 0;
    loop {
        let event = events.next().await;
        let last = match event["type"].as_str().unwrap() {
            "snapshot" => {
                snapshots += 1;
                let jobs = event["jobs"].as_array().unwrap();
                assert_eq!(jobs.len(), 3000);
                jobs[299].clone()
            }
            _ => event["job"].clone(),
        };
        if last["id"] == "20261010-000299-0000" && last["status"] == "done" {
            break;
        }
    }
    assert!((2..20).contains(&snapshots), "{snapshots}");
}

#[tokio::test(start_paused = true)]
async fn there_are_two_streams_of_a_phone_and_eight_in_all() {
    let keys: Vec<_> = (0..5).map(|_| Key::new()).collect();
    let known: Vec<_> = keys.iter().collect();
    let place = Place::new(FakeLibrary::new([]), &known).await;
    let mut phones = Vec::new();
    for key in &keys {
        phones.push(place.connect(key).await);
    }
    let mut open = Vec::new();
    for phone in &mut phones[..4] {
        for _ in 0..2 {
            open.push(begun(phone).await);
        }
    }
    for phone in [0, 4] {
        let reply = phones[phone].fetch("events", &[]).await;
        assert_eq!(reply.code(), (429, "rate_limited".into()));
        assert_eq!(reply.header("retry-after"), Some("10"));
    }

    // The place of one that is closed is free at once.
    drop(open.pop());
    sleep(Duration::from_millis(1)).await;
    begun(&mut phones[4]).await;

    // And so are those of a phone that goes away.
    let first = phones.remove(0);
    drop(first);
    open.drain(..2);
    sleep(Duration::from_millis(1)).await;
    let mut again = place.connect(&keys[0]).await;
    begun(&mut again).await;
}

#[tokio::test(start_paused = true)]
async fn the_streams_end_when_the_library_closes() {
    let (place, mut phone, _) = place(FakeLibrary::new([])).await;
    let mut events = begun(&mut phone).await;
    place.library.close();
    while let Some(line) = events.line().await {
        assert_eq!(line["type"], "alive");
    }
    // It is only that nothing else will happen.
    assert_eq!(phone.fetch("hello", &[]).await.status, 200);
    let again = phone
        .start("GET", "/api/phone/events", &[], Sent::default())
        .await;
    assert_eq!(again.unwrap().status(), 200);
}
