//! Analyses made elsewhere.

use std::{fs, thread};

use pt_app::library::{JobState, LibraryError, Request, Source};

use crate::fakes::{Place, finished};

#[test]
fn an_analysis_made_elsewhere_is_used_where_it_is() {
    let place = Place::new();
    let library = place.open();
    let folder = place.analysis("out");
    let job = library.import(&folder).unwrap();
    assert_eq!(job.state, JobState::Done);
    assert_eq!(job.name, "clip.mp4");
    assert_eq!(job.source, Source::Folder(folder.clone()));
    assert!(job.has_dialogue);
    assert_eq!(
        library.analysis(&job.id).unwrap().document(),
        folder.join("analysis.json")
    );
    assert_eq!(library.media(&job.id), None);
    assert_eq!(place.index.holds(), std::slice::from_ref(&job.id));
    assert!(matches!(
        library.rerun(&job.id, &Request::default()),
        Err(LibraryError::NotRerunnable)
    ));

    library.delete(&job.id).unwrap();
    assert!(folder.join("analysis.json").exists() && folder.join("audio.wav").exists());
}

#[test]
fn the_same_folder_is_one_job_and_is_indexed_again() {
    let place = Place::new();
    let library = place.open();
    let folder = place.analysis("out");
    let same = place.path("library").join("..").join("out");
    let ids: Vec<_> = thread::scope(|scope| {
        let imports = [&folder, &same, &folder, &same]
            .map(|folder| scope.spawn(|| library.import(folder).unwrap().id));
        imports.map(|import| import.join().unwrap()).into()
    });
    assert!(ids.iter().all(|id| *id == ids[0]));
    assert_eq!(library.list().len(), 1);
    assert_eq!(place.index.calls(), 4);
}

#[test]
fn the_folder_of_a_job_is_already_in_the_library() {
    let place = Place::new();
    let library = place.open();
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &id);
    let folder = library.root().join(id.as_str());
    assert_eq!(library.import(&folder).unwrap().id, id);
    assert_eq!(library.list().len(), 1);
}

#[test]
fn what_is_not_an_analysis_is_not_imported() {
    let place = Place::new();
    let library = place.open();
    let folder = place.path("other");
    fs::create_dir(&folder).unwrap();
    for document in [None, Some("{"), Some("[]"), Some("{\"segments\": 3}")] {
        if let Some(document) = document {
            fs::write(folder.join("analysis.json"), document).unwrap();
        }
        assert!(matches!(
            library.import(&folder),
            Err(LibraryError::NotAnAnalysis)
        ));
    }
    assert!(library.list().is_empty());
}
