//! More than one process, and one that ends in the middle of everything.

use std::{
    env,
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Command, Stdio},
    sync::Arc,
    thread,
    time::Duration,
};

use pt_app::library::{FailureCode, JobState, Library, OpenError};
use pt_domain::job::{JobId, Stage};

use crate::fakes::{Fake, FakeIndex, Place, at_work, finished, open};

/// Set in the process that is going to be killed: the folder where it works.
const VICTIM: &str = "PT_LIBRARY_VICTIM";

#[test]
fn a_second_library_on_the_same_folder_is_refused() {
    let place = Place::new();
    let library = place.open();
    let again = || Library::open(&place.root(), Arc::new(Fake::default()));
    assert!(matches!(again(), Err(OpenError::InUse)));
    let id = library.id().to_owned();
    drop(library);
    assert_eq!(again().unwrap().id(), id);
}

/// Not a test of its own: the other half of the next one.
#[test]
fn victim() {
    let Some(folder) = env::var_os(VICTIM).map(PathBuf::from) else {
        return;
    };
    let library = open(
        &folder.join("library"),
        &Fake::default(),
        &FakeIndex::default(),
    );
    let create = |name| {
        library
            .create(crate::fakes::a_file(&folder.join(name)))
            .unwrap()
            .id
    };
    let running = create("slow.mp4");
    let [next, last] = ["next.mp4", "last.mp4"].map(create);
    at_work(&library, &running);
    let deleted = create("clip.mp4");
    library.delete(&deleted).unwrap();
    println!("\nready {running} {next} {last}");
    loop {
        thread::sleep(Duration::from_secs(1));
    }
}

#[test]
fn a_process_that_ends_in_the_middle_loses_only_what_it_was_doing() {
    let place = Place::new();
    for name in ["slow.mp4", "next.mp4", "last.mp4", "clip.mp4"] {
        place.file(name);
    }
    let mut victim = Command::new(env::current_exe().unwrap())
        .args(["processes::victim", "--exact", "--nocapture"])
        .env(VICTIM, place.path(""))
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let ids: Vec<JobId> = BufReader::new(victim.stdout.take().unwrap())
        .lines()
        .find_map(|line| {
            let line = line.unwrap();
            let ids = line.strip_prefix("ready ")?;
            Some(ids.split(' ').map(|id| id.parse().unwrap()).collect())
        })
        .unwrap();
    let [running, next, last] = &ids[..] else {
        panic!("{ids:?}")
    };
    let partial = place
        .root()
        .join(running.as_str())
        .join("audio.wav.x1.partial");
    assert!(partial.exists());
    // From another process this time.
    let refused = Library::open(&place.root(), Arc::new(Fake::default()));
    assert!(matches!(refused, Err(OpenError::InUse)));
    victim.kill().unwrap();
    victim.wait().unwrap();

    let library = place.open();
    assert_eq!(library.list().len(), 3);
    assert_eq!(
        library.get(running).unwrap().state,
        JobState::Failed {
            code: FailureCode::Interrupted,
            stage: Some(Stage::Transcribe)
        }
    );
    assert!(!partial.exists());
    for id in [next, last] {
        assert_eq!(finished(&library, id).state, JobState::Done);
    }
    assert_eq!(place.fake.analyzed(), ["next.mp4", "last.mp4"]);
    place.fake.release();
    let again = library
        .rerun(running, &pt_app::library::Request::default())
        .unwrap();
    assert_eq!(finished(&library, &again.id).state, JobState::Done);
}

#[test]
fn closing_the_library_leaves_its_job_interrupted() {
    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&library, &id);
    // As a process that ends does. Dropping it finds nothing left to close.
    library.close();
    drop(library);
    let library = place.open();
    let JobState::Failed { code, .. } = library.get(&id).unwrap().state else {
        panic!("nobody cancelled it")
    };
    assert_eq!(code, FailureCode::Interrupted);
}

#[test]
fn an_analysis_that_was_finished_and_not_noted_is_finished() {
    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &id);
    drop(library);
    let record = place.root().join(id.as_str()).join("job.json");
    let json = std::fs::read_to_string(&record).unwrap();
    std::fs::write(&record, json.replace("\"done\"", "\"running\"")).unwrap();
    assert_eq!(place.open().get(&id).unwrap().state, JobState::Done);
}
