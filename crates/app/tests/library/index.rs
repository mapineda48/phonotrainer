//! What the library tells its index.

use std::fs;

use pt_app::library::JobState;

use crate::fakes::{Place, finished, until};

#[test]
fn an_index_that_fails_costs_no_analysis() {
    for fail in [
        crate::fakes::FakeIndex::breaks,
        crate::fakes::FakeIndex::panics,
    ] {
        let place = Place::new();
        fail(&place.index);
        let library = place.open();
        for _ in 0..2 {
            let id = library.create(place.file("clip.mp4")).unwrap().id;
            assert_eq!(finished(&library, &id).state, JobState::Done);
        }
        let id = library.import(&place.analysis("out")).unwrap().id;
        library.delete(&id).unwrap();
        assert_eq!(library.list().len(), 2);
    }
}

#[test]
fn opening_the_library_brings_its_index_up_to_date() {
    let mut place = Place::new();
    let library = place.open();
    let [kept, removed] =
        ["a.mp4", "b.mp4"].map(|name| library.create(place.file(name)).unwrap().id);
    finished(&library, &removed);
    drop(library);
    assert_eq!(place.index.calls(), 2);

    // A folder removed by hand, with an index that did not hear of it.
    fs::remove_dir_all(place.root().join(removed.as_str())).unwrap();
    let library = place.open();
    until("the index forgets", || {
        place.index.holds() == [kept.clone()]
    });
    drop(library);
    assert_eq!(place.index.calls(), 2, "what it has is not sent again");

    // A new index.
    place.index = crate::fakes::FakeIndex::default();
    let _library = place.open();
    until("the index learns", || place.index.holds() == [kept.clone()]);
}
