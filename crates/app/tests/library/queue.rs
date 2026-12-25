//! Jobs from the queue to their end.

use std::{fs, time::Duration};

use pt_app::library::{
    FailureCode, JobEvent, JobState, LibraryError, NewJob, NewMedia, NotReady, Request, Source,
};
use pt_domain::job::{AnalysisOptions, JobStatus, Progress, Stage, WhisperModel};

use crate::fakes::{Place, a_file, a_link, at_work, finished, until, wait_for};

#[test]
fn a_file_becomes_an_analysis_and_stays_where_it_was() {
    let place = Place::new();
    let library = place.open();
    let mut new = place.file("clip.mp4");
    new.options.whisper_model = WhisperModel::Tiny;
    let job = library.create(new).unwrap();
    assert_eq!(job.name, "clip.mp4");
    assert!(matches!(&job.source, Source::File(path) if path == &place.path("clip.mp4")));

    let job = finished(&library, &job.id);
    assert_eq!(job.state, JobState::Done);
    assert_eq!(job.options.whisper_model, WhisperModel::Tiny);
    assert_eq!(job.phone_engine.as_deref(), Some("timit61"));
    assert_eq!(job.rules_version, Some(7));
    assert!(job.has_dialogue);
    assert_eq!(job.summary.unwrap().phenomena_counts["flapping"], 2);
    // The same millisecond is enough for both.
    assert!(Some(&job.created) <= job.started.as_ref());
    assert!(job.started <= job.finished);

    let analysis = library.analysis(&job.id).unwrap();
    assert_eq!(analysis.read().unwrap().meta.source, "clip.mp4");
    let media = library.media(&job.id).unwrap();
    assert_eq!(media.path, place.path("clip.mp4"));
    assert!(media.is_video);
}

#[test]
fn jobs_run_one_at_a_time_in_the_order_they_came() {
    let place = Place::new();
    let library = place.open();
    let first = library.create(place.file("1 slow.mp4")).unwrap().id;
    at_work(&library, &first);
    let waiting: Vec<_> = ["2.mp4", "3.mp4", "4.mp4"]
        .map(|name| library.create(place.file(name)).unwrap().id)
        .into();
    let positions = || {
        let position = |id| match library.get(id).unwrap().state {
            JobState::Queued { position } => position,
            _ => 0,
        };
        waiting.iter().map(position).collect::<Vec<_>>()
    };
    assert_eq!(positions(), [1, 2, 3]);
    let names: Vec<_> = library.list().into_iter().map(|job| job.name).collect();
    assert_eq!(names, ["4.mp4", "3.mp4", "2.mp4", "1 slow.mp4"]);

    library.cancel(&waiting[0]).unwrap();
    assert_eq!(positions(), [0, 1, 2]);
    place.fake.release();
    finished(&library, &waiting[2]);
    assert_eq!(place.fake.analyzed(), ["1 slow.mp4", "3.mp4", "4.mp4"]);
    assert_eq!(place.fake.analyzers(), 1);
}

#[test]
fn progress_says_the_stage_and_only_moves_forward() {
    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("slow.mp4")).unwrap().id;
    assert_eq!(
        at_work(&library, &id).state,
        JobState::Running {
            progress: Progress {
                stage: Stage::Transcribe,
                fraction: Some(0.5)
            },
            cancelling: false
        }
    );
}

#[test]
fn a_failure_has_a_code_and_tells_nothing_of_the_computer() {
    let place = Place::new();
    let library = place.open();
    for (name, code, stage) in [
        ("broken.mp4", FailureCode::AnalysisFailed, Stage::Transcribe),
        ("panics.mp4", FailureCode::Internal, Stage::Transcribe),
    ] {
        let id = library.create(place.file(name)).unwrap().id;
        let stage = Some(stage);
        assert_eq!(
            finished(&library, &id).state,
            JobState::Failed { code, stage }
        );
        let record = library.root().join(id.as_str()).join("job.json");
        until("the record says it", || {
            let record = fs::read_to_string(&record).unwrap();
            assert!(!record.contains("somebody"));
            record.contains(code.message())
        });
        assert!(library.analysis(&id).is_none());
    }
    // The queue goes on, with engines loaded again after the panic.
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    assert_eq!(finished(&library, &id).state, JobState::Done);
    assert_eq!(place.fake.analyzers(), 2);
}

#[test]
fn a_job_can_be_cancelled_while_it_runs() {
    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&library, &id);
    library.cancel(&id).unwrap();
    let stage = Some(Stage::Transcribe);
    assert_eq!(finished(&library, &id).state, JobState::Cancelled { stage });
    // Late or repeated, it changes nothing.
    assert_eq!(
        library.cancel(&id).unwrap().state,
        JobState::Cancelled { stage }
    );
}

#[test]
fn a_waiting_job_is_cancelled_at_once() {
    let place = Place::new();
    let library = place.open();
    let slow = library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&library, &slow);
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    let state = library.cancel(&id).unwrap().state;
    assert_eq!(state, JobState::Cancelled { stage: None });
    place.fake.release();
    finished(&library, &slow);
    assert_eq!(place.fake.analyzed(), ["slow.mp4"]);
}

#[test]
fn a_link_is_downloaded_first_and_takes_the_title_of_the_video() {
    let place = Place::new();
    let library = place.open();
    let job = library.create(a_link(" https://youtu.be/abc ")).unwrap();
    assert_eq!(job.name, "https://youtu.be/abc");
    let job = finished(&library, &job.id);
    assert_eq!(
        (job.state, job.name.as_str()),
        (JobState::Done, "A title abc.mp4")
    );
    let media = library.media(&job.id).unwrap();
    assert!(media.path.starts_with(library.root().join(job.id.as_str())));
    assert!(media.is_video);

    let mut new = a_link("https://youtu.be/xyz");
    new.media = NewMedia::Link {
        url: "https://youtu.be/xyz".into(),
        audio_only: true,
    };
    let id = library.create(new).unwrap().id;
    finished(&library, &id);
    assert!(!library.media(&id).unwrap().is_video);
}

#[test]
fn a_download_that_fails_says_why() {
    let place = Place::new();
    let library = place.open();
    for (url, code) in [
        ("https://youtu.be/playlist", FailureCode::Playlist),
        ("https://youtu.be/broken", FailureCode::DownloadFailed),
        ("https://youtu.be/changed", FailureCode::SiteChanged),
    ] {
        let id = library.create(a_link(url)).unwrap().id;
        let stage = Some(Stage::Download);
        assert_eq!(
            finished(&library, &id).state,
            JobState::Failed { code, stage }
        );
    }
    assert!(place.fake.analyzed().is_empty());
}

#[test]
fn what_cannot_be_analyzed_is_not_queued() {
    let place = Place::new();
    let library = place.open();
    let refused = |new: NewJob| library.create(new).unwrap_err();
    assert!(matches!(
        refused(a_file(&place.path("missing.mp4"))),
        LibraryError::SourceMissing
    ));
    assert!(matches!(
        refused(place.file("notes.txt")),
        LibraryError::NotMedia
    ));
    for url in [
        "",
        "clip.mp4",
        "ftp://a.b/c",
        "https://",
        "https:///x",
        "https://a b",
    ] {
        assert!(
            matches!(refused(a_link(url)), LibraryError::NotALink),
            "{url}"
        );
    }
    place.fake.lack(true);
    let error = refused(place.file("clip.mp4"));
    let LibraryError::NotReady(NotReady::Missing(components)) = &error else {
        panic!("{error:?}");
    };
    assert_eq!(components[0].id, "ffmpeg");
    assert!(error.to_string().contains("FFmpeg"));
    assert!(library.list().is_empty());
    // Not even an empty folder.
    assert_eq!(fs::read_dir(library.root()).unwrap().count(), 2);
}

#[test]
fn what_went_missing_while_waiting_fails_with_its_code() {
    let place = Place::new();
    let library = place.open();
    let slow = library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&library, &slow);
    let gone = library.create(place.file("gone.mp4")).unwrap().id;
    fs::remove_file(place.path("gone.mp4")).unwrap();
    place.fake.release();
    let JobState::Failed { code, .. } = finished(&library, &gone).state else {
        panic!("it cannot be done");
    };
    assert_eq!(code, FailureCode::SourceMissing);

    let id = library.create(a_link("https://youtu.be/slow")).unwrap().id;
    finished(&library, &id);
}

#[test]
fn engines_are_loaded_again_when_the_equipment_changes() {
    let place = Place::new();
    let library = place.open();
    assert_eq!(place.fake.analyzers(), 0, "not for opening");
    for expected in [1, 1, 2] {
        if expected == 2 {
            library.equipment_changed();
        }
        let id = library.create(place.file("clip.mp4")).unwrap().id;
        finished(&library, &id);
        assert_eq!(place.fake.analyzers(), expected);
    }
}

#[test]
fn a_failed_job_runs_again_as_a_new_one_in_its_place() {
    let place = Place::new();
    let library = place.open();
    let old = library.create(a_link("https://youtu.be/slow")).unwrap().id;
    wait_for(&library, &old, |state| {
        matches!(state, JobState::Running { .. })
    });
    until("a piece of the video", || {
        let folder = library.root().join(old.as_str()).join("media");
        folder.join("A title.mp4.part").exists()
    });
    library.cancel(&old).unwrap();
    finished(&library, &old);

    place.fake.release();
    let new = library.rerun(&old, &Request::default()).unwrap();
    assert_eq!(new.rerun_of.as_ref(), Some(&old));
    assert!(library.get(&old).is_none());
    assert!(!library.root().join(old.as_str()).exists());
    assert_eq!(finished(&library, &new.id).state, JobState::Done);
    // With the piece it had: yt-dlp goes on from there.
    let media = library.root().join(new.id.as_str()).join("media");
    assert!(media.join("A title.mp4.part").exists());
}

#[test]
fn what_was_downloaded_is_not_downloaded_again() {
    let place = Place::new();
    let library = place.open();
    let old = library.create(a_link("https://youtu.be/abc")).unwrap().id;
    finished(&library, &old);
    // As if the analysis had failed after the download.
    drop(library);
    let record = place.root().join(old.as_str()).join("job.json");
    let json = fs::read_to_string(&record).unwrap();
    fs::write(&record, json.replace("\"done\"", "\"error\"")).unwrap();

    let library = place.open();
    let new = library.rerun(&old, &Request::default()).unwrap();
    assert_eq!(new.name, "A title abc.mp4");
    assert_eq!(finished(&library, &new.id).state, JobState::Done);
    assert_eq!(place.fake.downloads(), 1);
    assert!(library.media(&new.id).is_some());
}

#[test]
fn only_what_failed_or_was_cancelled_runs_again() {
    let place = Place::new();
    let library = place.open();
    let request = Request::default();
    let done = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &done);
    let broken = library.create(place.file("broken.mp4")).unwrap().id;
    finished(&library, &broken);
    let slow = library.create(place.file("slow.mp4")).unwrap().id;
    for id in [&done, &slow] {
        assert!(matches!(
            library.rerun(id, &request),
            Err(LibraryError::NotRerunnable)
        ));
    }
    fs::remove_file(place.path("broken.mp4")).unwrap();
    assert!(matches!(
        library.rerun(&broken, &request),
        Err(LibraryError::SourceGone)
    ));
    assert_eq!(library.get(&broken).unwrap().status(), JobStatus::Error);
}

#[test]
fn listeners_hear_of_every_change_and_none_can_stop_the_queue() {
    let place = Place::new();
    let library = place.open();
    // One that never reads, one that left and one that listens.
    let _asleep = library.subscribe();
    drop(library.subscribe());
    let listener = library.subscribe();
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &id);
    let mut last = None;
    while last != Some(JobStatus::Done) {
        for event in listener.wait().unwrap() {
            assert_eq!(event, JobEvent::Changed(id.clone()));
        }
        last = Some(library.get(&id).unwrap().status());
    }
    listener.wait_timeout(Duration::from_millis(50));

    library.touch(&id);
    assert_eq!(listener.wait(), Some(vec![JobEvent::Changed(id.clone())]));
    library.delete(&id).unwrap();
    assert_eq!(listener.wait(), Some(vec![JobEvent::Deleted(id.clone())]));
    library.touch(&id);
    drop(library);
    assert_eq!(listener.wait(), None);
}

#[test]
fn those_who_wait_hear_that_they_moved_up() {
    let place = Place::new();
    let library = place.open();
    let slow = library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&library, &slow);
    let [first, second] =
        ["a.mp4", "b.mp4"].map(|name| library.create(place.file(name)).unwrap().id);
    let listener = library.subscribe();
    library.delete(&first).unwrap();
    assert_eq!(
        listener.wait_timeout(Duration::from_millis(50)),
        Some(vec![JobEvent::Deleted(first), JobEvent::Changed(second)])
    );
}

#[test]
fn options_a_job_did_not_give_are_the_usual_ones() {
    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("CLIP.MP3")).unwrap().id;
    let job = finished(&library, &id);
    assert_eq!(job.options, AnalysisOptions::default());
    assert!(!library.media(&id).unwrap().is_video);
}
