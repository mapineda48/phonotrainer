//! Deleting, which must hold whatever the job was doing.

use std::fs;

use pt_app::library::LibraryError;

use crate::fakes::{Place, at_work, finished};

#[test]
fn a_deleted_job_leaves_its_media_and_nothing_else() {
    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &id);
    assert_eq!(place.index.holds(), std::slice::from_ref(&id));
    library.delete(&id).unwrap();
    assert!(library.get(&id).is_none());
    assert!(library.analysis(&id).is_none() && library.media(&id).is_none());
    assert!(!library.root().join(id.as_str()).exists());
    assert!(place.path("clip.mp4").exists());
    assert!(place.index.holds().is_empty());
    assert!(matches!(library.delete(&id), Err(LibraryError::NotFound)));
    assert!(matches!(library.cancel(&id), Err(LibraryError::NotFound)));
}

#[test]
fn a_running_job_disappears_at_once_and_its_files_when_it_stops() {
    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&library, &id);
    let next = library.create(place.file("clip.mp4")).unwrap().id;
    library.delete(&id).unwrap();
    assert!(library.get(&id).is_none());
    let folder = library.root().join(id.as_str());
    // The mark is there before the engine notices, in case the process ends first.
    assert!(!folder.join("job.json").exists());
    finished(&library, &next);
    assert!(!folder.exists());
    let left = fs::read_dir(library.root())
        .unwrap()
        .map(|e| e.unwrap().file_name());
    assert!(
        left.into_iter()
            .all(|name| !name.to_string_lossy().ends_with(".deleted"))
    );
    assert_eq!(place.index.holds(), [next]);
}

#[test]
fn a_job_deleted_while_it_waits_never_runs() {
    let place = Place::new();
    let library = place.open();
    let slow = library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&library, &slow);
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    library.delete(&id).unwrap();
    assert!(!library.root().join(id.as_str()).exists());
    place.fake.release();
    finished(&library, &slow);
    assert_eq!(place.fake.analyzed(), ["slow.mp4"]);
}

#[cfg(windows)]
#[test]
fn files_in_use_are_removed_when_they_are_let_go() {
    use std::os::windows::fs::OpenOptionsExt;

    use crate::fakes::until;

    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &id);
    let folder = library.root().join(id.as_str());
    let open = || {
        let mut options = fs::File::options();
        // `FILE_SHARE_READ` alone, as most players open what they play.
        options.read(true).share_mode(1);
        options.open(folder.join("audio.wav")).unwrap()
    };
    let playing = open();
    library.delete(&id).unwrap();
    assert!(library.get(&id).is_none() && folder.exists());
    drop(playing);
    until("the queue tries again", || !folder.exists());

    // And if the application ends before, the next time it opens.
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &id);
    let folder = library.root().join(id.as_str());
    let mut options = fs::File::options();
    let playing = options
        .read(true)
        .share_mode(1)
        .open(folder.join("audio.wav"));
    library.delete(&id).unwrap();
    drop(library);
    assert!(folder.exists());
    drop(playing);
    let library = place.open();
    assert!(library.list().is_empty());
    assert!(!folder.exists());
}
