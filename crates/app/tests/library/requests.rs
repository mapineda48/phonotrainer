//! Asking twice for the same thing, which is what a phone does when an answer is lost.

use std::thread;

use pt_app::library::{NewJob, Request, Source};

use crate::fakes::{Place, a_link, finished};

fn from(device: &str, key: &str) -> Request {
    Request {
        device_id: Some(device.to_owned()),
        client_request_id: Some(key.to_owned()),
    }
}

fn ask(device: &str, key: &str, url: &str) -> NewJob {
    NewJob {
        request: from(device, key),
        ..a_link(url)
    }
}

#[test]
fn a_repeated_request_gives_the_job_it_made() {
    let place = Place::new();
    let library = place.open();
    let first = library
        .create(ask("dev_1", "AB-1", "https://youtu.be/a"))
        .unwrap();
    assert_eq!(first.client_request_id.as_deref(), Some("ab-1"));
    let id = first.id;
    finished(&library, &id);
    // Even when it could not be made now, and after opening the library again.
    drop(library);
    place.fake.lack(true);
    let library = place.open();
    let again = library
        .create(ask("dev_1", "ab-1", "https://youtu.be/b"))
        .unwrap();
    assert_eq!(again.id, id);
    // The caller sees that it is not what it asked for.
    assert!(matches!(&again.source, Source::Link { url, .. } if url.ends_with("/a")));

    place.fake.lack(false);
    let other = library
        .create(ask("dev_2", "ab-1", "https://youtu.be/b"))
        .unwrap();
    assert_ne!(other.id, id);
    assert_eq!(library.list().len(), 2);
}

#[test]
fn requests_at_the_same_time_make_one_job() {
    let place = Place::new();
    let library = place.open();
    let ids: Vec<_> = thread::scope(|scope| {
        let requests = [(); 8].map(|()| {
            scope.spawn(|| {
                library
                    .create(ask("dev", "1", "https://youtu.be/a"))
                    .unwrap()
                    .id
            })
        });
        requests.map(|request| request.join().unwrap()).into()
    });
    assert!(ids.iter().all(|id| *id == ids[0]));
    assert_eq!(library.list().len(), 1);
}

#[test]
fn running_again_twice_makes_one_job() {
    let place = Place::new();
    let library = place.open();
    let old = library.create(place.file("broken.mp4")).unwrap().id;
    finished(&library, &old);
    let first = library.rerun(&old, &from("dev", "2")).unwrap().id;
    // The first time took the old job away.
    let again = library.rerun(&old, &from("dev", "2")).unwrap().id;
    assert_eq!(first, again);
    assert_eq!(library.list().len(), 1);
}
