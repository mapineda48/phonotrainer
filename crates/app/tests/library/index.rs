//! What the library tells its index.

use std::{collections::BTreeSet, fs, path::Path, sync::Arc};

use pt_app::{
    corpus::{Corpus, CorpusError, OccurrenceQuery},
    library::{JobState, Library, Request},
};
use pt_domain::job::JobId;

use crate::fakes::{FakeIndex, Place, at_work, finished, until};

#[test]
fn an_index_that_fails_costs_no_analysis() {
    for fail in [FakeIndex::breaks, FakeIndex::panics] {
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
    place.index = FakeIndex::default();
    let _library = place.open();
    until("the index learns", || place.index.holds() == [kept.clone()]);
}

#[test]
fn an_index_that_may_have_lost_something_is_compared_again() {
    let place = Place::new();
    let library = place.open();
    let id = library.import(&place.analysis("out")).unwrap().id;
    until("the index is up to date", || library.unindexed() == 0);
    let index = FakeIndex::default();
    let check = library.index_checker();
    library.set_index(Arc::new(index.clone()));
    until("another index learns", || index.holds() == [id.clone()]);

    index.loses_everything();
    check();
    until("it learns again", || index.holds() == [id.clone()]);
    drop(library);
    check();
}

#[test]
fn what_the_index_lacks_does_not_wait_for_the_jobs() {
    let place = Place::new();
    let library = place.open();
    let imported = library.import(&place.analysis("out")).unwrap().id;
    let slow = library.create(place.file("slow.mp4")).unwrap().id;
    library.create(place.file("b.mp4")).unwrap();
    at_work(&library, &slow);
    let index = FakeIndex::default();
    library.set_index(Arc::new(index.clone()));
    assert_eq!(library.unindexed(), 1);
    assert!(index.holds().is_empty(), "the thread of the queue is busy");
    library.cancel(&slow).unwrap();
    until("the index learns", || index.holds().contains(&imported));
}

/// The library of a place with a real corpus in `corpus.db`.
fn with_corpus(place: &Place) -> (Library, Arc<Corpus>) {
    let library = Library::open(&place.root(), Arc::new(place.fake.clone())).unwrap();
    let corpus = Corpus::new(place.path("corpus.db"), library.index_checker());
    let corpus = Arc::new(corpus);
    library.set_index(Arc::clone(&corpus) as _);
    (library, corpus)
}

fn indexed(corpus: &Corpus) -> BTreeSet<JobId> {
    let items = corpus.analyses().unwrap().items.into_iter();
    items.map(|analysis| analysis.job_id).collect()
}

fn damage(path: &Path) {
    let mut contents = fs::read(path).unwrap();
    // Everything but the page with the schema.
    contents[4096..].fill(0xA5);
    fs::write(path, contents).unwrap();
}

#[test]
fn the_corpus_follows_the_library() {
    let place = Place::new();
    let (library, corpus) = with_corpus(&place);
    let stopped = library.create(place.file("slow.mp4")).unwrap().id;
    at_work(&library, &stopped);
    library.cancel(&stopped).unwrap();
    finished(&library, &stopped);
    let made = library.create(place.file("clip.mp4")).unwrap().id;
    finished(&library, &made);
    let imported = library.import(&place.analysis("out")).unwrap().id;
    assert_eq!(
        indexed(&corpus),
        BTreeSet::from([made.clone(), imported.clone()])
    );

    place.fake.release();
    let again = library.rerun(&stopped, &Request::default()).unwrap().id;
    finished(&library, &again);
    library.delete(&imported).unwrap();
    assert_eq!(
        indexed(&corpus),
        BTreeSet::from([made.clone(), again.clone()])
    );

    // Damaged while closed: the first to ask has it made again.
    drop((library, corpus));
    damage(&place.path("corpus.db"));
    let (library, corpus) = with_corpus(&place);
    corpus.occurrences(&OccurrenceQuery::default()).unwrap();
    until("everything is indexed again", || library.unindexed() == 0);
    assert_eq!(indexed(&corpus), BTreeSet::from([made, again]));
}

#[test]
fn a_library_works_without_its_corpus_and_the_corpus_recovers() {
    let place = Place::new();
    // A folder where its file should be.
    fs::create_dir(place.path("corpus.db")).unwrap();
    let (library, corpus) = with_corpus(&place);
    let id = library.create(place.file("clip.mp4")).unwrap().id;
    assert_eq!(finished(&library, &id).state, JobState::Done);
    let stats = corpus.stats();
    assert!(
        matches!(stats, Err(CorpusError::Unavailable(_))),
        "{stats:?}"
    );

    fs::remove_dir(place.path("corpus.db")).unwrap();
    corpus.stats().unwrap();
    until("everything is indexed", || library.unindexed() == 0);
    assert_eq!(indexed(&corpus), BTreeSet::from([id]));
}
