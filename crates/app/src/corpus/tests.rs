use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        Arc, Barrier,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

use pt_domain::Phenomenon;
use pt_phonetics::metrics::{self, METRICS_VERSION};
use rusqlite::{Connection, params_from_iter, types::Value};
use tempfile::TempDir;

use super::{database::set_aside, queries::*, *};
use crate::test_support::{analysis, job, word};

/// A corpus whose file is open already.
fn open(path: &Path) -> Result<Corpus, CorpusError> {
    let corpus = Corpus::new(path, || {});
    corpus.stats()?;
    Ok(corpus)
}

struct Library {
    folder: TempDir,
    corpus: Corpus,
}

impl Library {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let corpus = open(&folder.path().join("corpus.db")).unwrap();
        Self { folder, corpus }
    }

    fn file(&self) -> PathBuf {
        self.folder.path().join("corpus.db")
    }

    fn folder_of(&self, number: u16) -> AnalysisFolder {
        AnalysisFolder::new(self.folder.path().join(job(number).as_str()))
    }

    fn index(&self, number: u16, analysis: &Analysis) {
        let folder = self.folder_of(number);
        self.corpus.index(&job(number), &folder, analysis).unwrap();
    }

    fn save(&self, number: u16, analysis: &Analysis) {
        let document = self.folder_of(number).document();
        fs::create_dir_all(document.parent().unwrap()).unwrap();
        fs::write(document, serde_json::to_vec(analysis).unwrap()).unwrap();
    }

    fn occurrences(&self, phenomenon: Option<Phenomenon>, word: &str) -> Occurrences {
        let word = Some(word.to_owned());
        let query = OccurrenceQuery {
            phenomenon,
            word,
            limit: None,
        };
        self.corpus.occurrences(&query).unwrap()
    }

    /// Changes the file behind the back of the corpus.
    fn alter(&self, sql: &str) {
        let file = Connection::open(self.file()).unwrap();
        file.execute_batch(sql).unwrap();
    }
}

fn words(occurrences: &Occurrences) -> Vec<&str> {
    let items = occurrences.items.iter();
    items.map(|item| item.word.as_str()).collect()
}

#[test]
fn an_analysis_is_indexed_whole() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));

    let [row] = &library.corpus.analyses().unwrap().items[..] else {
        panic!("one analysis was indexed");
    };
    assert_eq!((&row.id, &row.job_id), (&job(1), &job(1)));
    assert_eq!(row.source, "ep1.webm");
    assert_eq!((row.words, row.segments, row.duration), (5, 2, 3.0));
    assert!(row.attraction && !row.duplicate_source);
    assert_eq!(row.metrics.as_ref().unwrap().words.total, 5);
    assert_eq!(row.indexed_at.len(), "2026-12-24T12:00:00+00:00".len());
}

#[test]
fn indexing_again_replaces() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    let mut shorter = analysis("ep1.webm");
    shorter.segments.pop();
    library.index(1, &shorter);

    let stats = library.corpus.stats().unwrap();
    assert_eq!((stats.analyses, stats.words, stats.segments), (1, 3, 1));
    assert_eq!(library.occurrences(None, "wanna").total, 0);
}

#[test]
fn forgetting_an_analysis_leaves_nothing_of_it() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    library.index(2, &analysis("ep2.webm"));

    library.corpus.forget(&job(1)).unwrap();
    library.corpus.forget(&job(9)).unwrap();

    assert_eq!(library.corpus.jobs().unwrap(), BTreeSet::from([job(2)]));
    let occurrences = library.occurrences(None, "");
    assert!(occurrences.items.iter().all(|item| item.job_id == job(2)));
    let left = Connection::open(library.file()).unwrap();
    for table in ["words", "labels"] {
        let others = format!("SELECT count(*) FROM {table} WHERE job <> ?");
        let left: u32 = left
            .query_row(&others, [job(2).as_str()], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0, "{table}");
    }
}

#[test]
fn the_totals_add_every_analysis_up() {
    let library = Library::new();
    let empty = library.corpus.stats().unwrap();
    assert_eq!((empty.analyses, empty.words, empty.duration), (0, 0, 0.0));
    assert!(empty.phenomena.is_empty() && empty.top_words.is_empty());
    let nothing = library.corpus.reduction().unwrap();
    assert_eq!((nothing.materials, nothing.measured), (0, 0));
    assert!(nothing.by_engine.is_empty());

    library.index(1, &analysis("ep1.webm"));
    library.index(2, &analysis("ep2.webm"));
    let stats = library.corpus.stats().unwrap();
    assert_eq!((stats.analyses, stats.sources, stats.materials), (2, 2, 1));
    assert_eq!((stats.words, stats.duration), (10, 6.0));
    // As frequent as each other: in the order of their names.
    let twice = |phenomenon| PhenomenonCount {
        phenomenon,
        count: 2,
        analyses: 2,
    };
    assert_eq!(
        stats.phenomena,
        [
            twice(Phenomenon::ContractionLex),
            twice(Phenomenon::TDeletion),
            twice(Phenomenon::VowelReduction),
        ]
    );
    let top: Vec<_> = stats.top_words.iter().map(|w| w.word.as_str()).collect();
    assert_eq!(top, ["does", "that", "wanna"]);
}

#[test]
fn an_occurrence_says_where_it_is_and_what_it_runs_into() {
    let library = Library::new();
    let mut document = analysis("ep1.webm");
    document.meta.attraction = false;
    library.index(1, &document);

    let found = library.occurrences(Some(Phenomenon::VowelReduction), "");
    let [item] = &found.items[..] else {
        panic!("{found:?}");
    };
    assert_eq!(
        (item.word.as_str(), item.next_word.as_deref()),
        ("does", Some("that"))
    );
    assert_eq!((item.segment, item.word_idx, item.start), (0, 0, 0.0));
    assert_eq!(
        (&item.job_id, item.analysis_source.as_str()),
        (&job(1), "ep1.webm")
    );
    assert_eq!(item.phenomena, [Phenomenon::VowelReduction]);
    assert!(!item.analysis_attraction);
    // The last word of a phrase runs into nothing.
    assert_eq!(library.occurrences(None, "go").items[0].next_word, None);
}

#[test]
fn without_a_word_only_labeled_words_are_listed() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    // "that" diverges the most; the others are as they were said.
    assert_eq!(
        words(&library.occurrences(None, "")),
        ["that", "does", "wanna"]
    );
    assert_eq!(words(&library.occurrences(None, "work")), ["work"]);
}

#[test]
fn the_total_does_not_depend_on_the_limit() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    let limited = |limit| {
        let query = OccurrenceQuery {
            limit: Some(limit),
            ..Default::default()
        };
        let found = library.corpus.occurrences(&query).unwrap();
        (found.items.len(), found.total)
    };
    assert_eq!(limited(2), (2, 3));
    assert_eq!(limited(0), (0, 3));
    assert_eq!(limited(u32::MAX), (3, 3));
}

#[test]
fn a_word_is_found_however_it_is_written() {
    let library = Library::new();
    let mut document = analysis("ep1.webm");
    document.segments[0].words[0] = word("Don't,", 0.0, "d oʊ n t", "d oʊ n");
    library.index(1, &document);
    for query in ["dont", "DON'T", "don’t", " don't? "] {
        assert_eq!(
            words(&library.occurrences(None, query)),
            ["Don't,"],
            "{query}"
        );
    }
    assert_eq!(library.occurrences(None, "do").total, 0);
    // The question comes back as it was asked.
    assert_eq!(
        library.occurrences(None, "DON'T").word.as_deref(),
        Some("DON'T")
    );
}

#[test]
fn a_word_and_a_phenomenon_together() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    let found = |phenomenon, word| library.occurrences(Some(phenomenon), word).total;
    assert_eq!(found(Phenomenon::TDeletion, "that"), 1);
    assert_eq!(found(Phenomenon::Flapping, "that"), 0);
    assert_eq!(found(Phenomenon::TDeletion, "does"), 0);
}

#[test]
fn text_is_never_taken_for_a_query() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    for word in [
        "' OR 1=1 --",
        "that\" OR \"1",
        "%",
        "that; DROP TABLE words",
    ] {
        assert_eq!(library.occurrences(None, word).total, 0, "{word}");
    }
    assert_eq!(library.corpus.stats().unwrap().words, 5);
}

/// They last a frame or two: a stray peak of the recognizer that nobody can hear.
#[test]
fn words_too_short_to_hear_come_last() {
    let library = Library::new();
    let mut document = analysis("ep1.webm");
    let short = &mut document.segments[0].words[0];
    short.end = short.start + 0.02;
    short.diff_cost = 9.9;
    library.index(1, &document);
    let found = library.occurrences(None, "");
    assert_eq!(words(&found), ["that", "wanna", "does"]);
    assert_eq!(
        found.items.iter().map(|i| i.too_short).collect::<Vec<_>>(),
        [false, false, true]
    );
}

/// "9" in a document that did not spell numerals out yet: whatever was heard diverges from it.
#[test]
fn a_word_with_nothing_to_compare_against_is_only_found_by_name() {
    let library = Library::new();
    let mut document = analysis("ep1.webm");
    let nine = &mut document.segments[0].words[0];
    nine.word = "9".into();
    nine.canonical_ipa.clear();
    library.index(1, &document);
    assert_eq!(words(&library.occurrences(None, "")), ["that", "wanna"]);
    let reduced = Some(Phenomenon::VowelReduction);
    assert_eq!(library.occurrences(reduced, "").total, 0);
    assert_eq!(library.occurrences(reduced, "9").total, 1);
    let stats = library.corpus.stats().unwrap();
    assert!(
        stats
            .phenomena
            .iter()
            .all(|p| p.phenomenon != Phenomenon::VowelReduction)
    );
    assert!(stats.top_words.iter().all(|w| w.word != "9"));
}

#[test]
fn a_label_written_twice_counts_once() {
    let library = Library::new();
    let mut document = analysis("ep1.webm");
    document.segments[0].words[1].phenomena = vec![Phenomenon::TDeletion; 2];
    library.index(1, &document);
    assert_eq!(library.corpus.stats().unwrap().phenomena[1].count, 1);
}

#[test]
fn the_ways_a_word_was_said() {
    let library = Library::new();
    for (number, realized) in [(1, "t ə"), (2, "t ə"), (3, "t ʊ")] {
        let mut document = analysis("ep.webm");
        document.segments[0].words = vec![word("To", 0.0, "t u", realized)];
        library.index(number, &document);
    }
    let said = |realized: &str, count| WordVariant {
        realized_ipa: realized.into(),
        count,
        analyses: count,
        dict_ipa: "tu".into(),
    };
    let answer = library.corpus.variants("to").unwrap();
    assert_eq!(answer.variants, [said("tə", 2), said("tʊ", 1)]);
    assert!(
        library
            .corpus
            .variants("nothing")
            .unwrap()
            .variants
            .is_empty()
    );
}

/// A clip cut from the start of a video has another name and is the same recording.
#[test]
fn a_recording_is_recognized_under_another_name() {
    let library = Library::new();
    let mut clip = analysis("clip.mp3");
    clip.segments[1].words.pop();
    let mut other = analysis("something-else.webm");
    other.segments[0].words[0].start = 7.5;
    library.index(1, &analysis("episode.webm"));
    library.index(2, &clip);
    library.index(3, &other);

    let stats = library.corpus.stats().unwrap();
    assert_eq!((stats.analyses, stats.sources, stats.materials), (3, 3, 2));
    let repeated: Vec<_> = library.corpus.analyses().unwrap().items;
    let repeated: Vec<_> = repeated.iter().map(|a| a.duplicate_source).collect();
    assert_eq!(repeated, [false, true, true]);
}

#[test]
fn an_empty_analysis_is_no_trouble() {
    let library = Library::new();
    let mut empty = analysis("silence.wav");
    empty.segments.clear();
    library.index(1, &empty);
    let stats = library.corpus.stats().unwrap();
    assert_eq!((stats.analyses, stats.materials, stats.words), (1, 1, 0));
    assert_eq!(library.occurrences(None, "").total, 0);
    assert_eq!(library.corpus.reduction().unwrap().measured, 1);
}

#[test]
fn the_metrics_of_the_document_are_kept_unless_they_are_old() {
    let library = Library::new();
    let mut document = analysis("ep1.webm");
    let mut marked = metrics::compute(&document);
    marked.deviate.count = 77;
    document.summary.metrics = Some(marked.clone());
    library.index(1, &document);
    marked.version = METRICS_VERSION - 1;
    document.summary.metrics = Some(marked);
    library.index(2, &document);

    let analyses = library.corpus.analyses().unwrap().items;
    let deviate = |i: usize| analyses[i].metrics.as_ref().unwrap().deviate.count;
    assert_eq!((deviate(1), deviate(0)), (77, 2));
}

#[test]
fn a_recording_is_measured_once() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    library.index(2, &analysis("ep1.webm"));
    let answer = library.corpus.reduction().unwrap();
    assert_eq!(
        (answer.analyses, answer.materials, answer.measured),
        (2, 1, 1)
    );
    assert_eq!(answer.by_engine["espeak"].words.total, 5);
    assert_eq!(answer.by_engine["espeak"].segment_loss.pct, Some(25.0));
    assert!(!answer.reference.is_empty());
}

/// They hear differently and compare with different canonicals: adding them up measures neither.
#[test]
fn engines_are_measured_apart() {
    let library = Library::new();
    let mut timit = analysis("ep1.webm");
    timit.meta.phone_engine = Some("timit61".into());
    library.index(1, &analysis("ep1.webm"));
    library.index(2, &timit);
    let answer = library.corpus.reduction().unwrap();
    assert_eq!((answer.materials, answer.measured), (1, 2));
    assert_eq!(
        answer.by_engine.keys().collect::<Vec<_>>(),
        ["timit61", "espeak"]
    );
    assert!(answer.by_engine.values().all(|pooled| pooled.analyses == 1));
}

#[test]
fn metrics_of_an_earlier_version_are_computed_from_the_document() {
    let library = Library::new();
    library.save(1, &analysis("ep1.webm"));
    library.index(1, &analysis("ep1.webm"));
    let mut gone = analysis("gone.webm");
    gone.segments.clear();
    library.index(2, &gone);
    library.alter("UPDATE analyses SET metrics_version = metrics_version - 1");

    // The library sends them again; until it does, the answer is right all the same.
    assert!(library.corpus.jobs().unwrap().is_empty());
    let analyses = library.corpus.analyses().unwrap().items;
    assert!(analyses.iter().all(|row| row.metrics.is_none()));
    let answer = library.corpus.reduction().unwrap();
    assert_eq!(
        (answer.analyses, answer.measured, answer.missing),
        (2, 1, 1)
    );
    assert_eq!(answer.by_engine["espeak"].words.total, 5);

    assert_eq!(library.corpus.jobs().unwrap(), BTreeSet::from([job(1)]));
    let analyses = library.corpus.analyses().unwrap().items;
    assert_eq!(
        analyses[1].metrics,
        Some(metrics::compute(&analysis("ep1.webm")))
    );
}

#[test]
fn the_corpus_is_there_the_next_time() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    let Library { folder, corpus } = library;
    drop(corpus);
    let corpus = open(&folder.path().join("corpus.db")).unwrap();
    assert_eq!(corpus.stats().unwrap().words, 5);
    let files = fs::read_dir(folder.path()).unwrap();
    let names = files.map(|file| file.unwrap().file_name().into_string().unwrap());
    assert!(names.into_iter().all(|name| !name.contains("old")));
}

#[test]
fn the_folder_is_created() {
    let folder = tempfile::tempdir().unwrap();
    open(&folder.path().join("a/b/corpus.db")).unwrap();
}

/// What `open` must set aside, and what it must leave where the file was.
fn is_made_again(spoil: impl FnOnce(&std::path::Path)) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("corpus.db");
    spoil(&path);
    let before = fs::read(&path).unwrap();
    let corpus = open(&path).unwrap();
    assert!(corpus.jobs().unwrap().is_empty());
    let analysis = analysis("ep1.webm");
    let place = AnalysisFolder::new(folder.path());
    corpus.index(&job(1), &place, &analysis).unwrap();
    assert_eq!(corpus.stats().unwrap().words, 5);
    assert_eq!(
        fs::read(folder.path().join("corpus.db.old")).unwrap(),
        before
    );
}

#[test]
fn a_file_that_is_no_database_is_set_aside() {
    is_made_again(|path| fs::write(path, "this is not a database file".repeat(100)).unwrap());
}

#[test]
fn a_database_of_something_else_is_set_aside() {
    is_made_again(|path| {
        let other = Connection::open(path).unwrap();
        let tables = "CREATE TABLE analyses (id TEXT); INSERT INTO analyses VALUES ('mine');";
        other.execute_batch(tables).unwrap();
    });
}

#[test]
fn a_corpus_of_another_version_is_set_aside() {
    is_made_again(|path| {
        drop(open(path).unwrap());
        let other = Connection::open(path).unwrap();
        other.pragma_update(None, "user_version", 99).unwrap();
        other.pragma_update(None, "journal_mode", "delete").unwrap();
    });
}

/// Overwrites everything but the first pages, which hold the schema.
fn damage(path: &Path) -> Vec<u8> {
    let mut contents = fs::read(path).unwrap();
    let length = contents.len();
    contents[length / 4..].fill(0xA5);
    fs::write(path, &contents).unwrap();
    contents
}

/// A corpus of twenty analyses, closed, and its file.
fn twenty_analyses() -> (TempDir, PathBuf) {
    let library = Library::new();
    for number in 0..20 {
        library.index(number, &analysis("ep.webm"));
    }
    let path = library.file();
    (library.folder, path)
}

/// Reading the whole file to look for damage takes too long to do it every time.
#[test]
fn damage_found_while_in_use_has_the_file_made_again() {
    let (folder, path) = twenty_analyses();
    let contents = damage(&path);
    let openings = Arc::new(AtomicU32::new(0));
    let corpus = Corpus::new(&path, {
        let openings = Arc::clone(&openings);
        move || {
            openings.fetch_add(1, Ordering::Relaxed);
        }
    });
    // Several at once, as a page asks: only one of them makes it again.
    thread::scope(|threads| {
        for _ in 0..4 {
            threads.spawn(|| {
                let found = corpus.occurrences(&OccurrenceQuery::default()).unwrap();
                assert_eq!(found.total, 0);
            });
        }
    });
    assert_eq!(openings.load(Ordering::Relaxed), 2);
    let old = folder.path().join("corpus.db.old");
    assert_eq!(fs::read(old).unwrap(), contents);
    let place = AnalysisFolder::new(folder.path());
    corpus.index(&job(1), &place, &analysis("a.wav")).unwrap();
    assert_eq!(corpus.stats().unwrap().analyses, 1);
}

#[test]
fn a_file_damaged_again_and_again_is_an_error() {
    let (_folder, path) = twenty_analyses();
    damage(&path);
    let damaged = fs::read(&path).unwrap();
    let corpus = Corpus::new(&path, {
        let path = path.clone();
        // Before the query that had it made again has its answer.
        move || {
            let file = Connection::open(&path).unwrap();
            let empty_log = "PRAGMA wal_checkpoint(TRUNCATE)";
            file.query_row(empty_log, [], |_| Ok(())).unwrap();
            fs::write(&path, &damaged).unwrap();
        }
    });
    let found = corpus.occurrences(&OccurrenceQuery::default());
    assert!(matches!(found, Err(CorpusError::Damaged(_))), "{found:?}");
}

#[test]
fn a_file_set_aside_takes_the_place_of_the_one_before() {
    let folder = tempfile::tempdir().unwrap();
    let file = |name: &str| folder.path().join(name);
    for contents in ["first", "second"] {
        fs::write(file("corpus.db"), contents).unwrap();
        fs::write(file("corpus.db-wal"), contents).unwrap();
        set_aside(&file("corpus.db")).unwrap();
        assert!(!file("corpus.db").exists() && !file("corpus.db-wal").exists());
        for old in ["corpus.db.old", "corpus.db.old-wal"] {
            assert_eq!(fs::read_to_string(file(old)).unwrap(), contents);
        }
    }
    // One without a log does not inherit that of the last.
    fs::write(file("corpus.db"), "third").unwrap();
    set_aside(&file("corpus.db")).unwrap();
    assert!(!file("corpus.db.old-wal").exists());
}

/// What is left if the application ends in the middle of setting a file aside.
#[test]
fn a_log_without_its_database_is_not_read() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("corpus.db");
    let corpus = open(&path).unwrap();
    let place = AnalysisFolder::new(folder.path());
    corpus.index(&job(1), &place, &analysis("a.wav")).unwrap();
    let log = fs::read(folder.path().join("corpus.db-wal")).unwrap();
    assert!(!log.is_empty());
    drop(corpus);
    fs::remove_file(&path).unwrap();
    fs::write(folder.path().join("corpus.db-wal"), log).unwrap();
    assert_eq!(open(&path).unwrap().stats().unwrap().analyses, 0);
}

#[test]
fn a_locked_corpus_is_an_error_and_stays() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    let Library { folder, corpus } = library;
    drop(corpus);
    let path = folder.path().join("corpus.db");
    let other = Connection::open(&path).unwrap();
    other
        .execute_batch("PRAGMA locking_mode = exclusive; BEGIN EXCLUSIVE")
        .unwrap();
    assert!(matches!(open(&path), Err(CorpusError::Busy(_))));
    assert!(!folder.path().join("corpus.db.old").exists());
    drop(other);
    assert_eq!(open(&path).unwrap().stats().unwrap().words, 5);
}

#[test]
fn a_corpus_that_cannot_be_opened_is_an_error() {
    let folder = tempfile::tempdir().unwrap();
    let unavailable = |path: PathBuf| {
        let error = open(&path).unwrap_err();
        assert!(matches!(error, CorpusError::Unavailable(_)), "{error:?}");
    };
    // A folder with its name, and a file where its folder should be.
    unavailable(folder.path().to_owned());
    fs::write(folder.path().join("file"), "").unwrap();
    unavailable(folder.path().join("file/corpus.db"));
}

#[test]
fn a_corpus_that_cannot_be_written_still_answers() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    let Library { folder, corpus } = library;
    drop(corpus);
    let path = folder.path().join("corpus.db");
    let set_read_only = |read_only| {
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(read_only);
        fs::set_permissions(&path, permissions).unwrap();
    };
    set_read_only(true);
    let corpus = open(&path);
    set_read_only(false);
    let corpus = corpus.unwrap();
    assert_eq!(corpus.stats().unwrap().words, 5);
    let refused = corpus.remove(&job(1));
    assert!(
        matches!(refused, Err(CorpusError::Unavailable(_))),
        "{refused:?}"
    );
    assert_eq!(corpus.stats().unwrap().words, 5);
}

#[test]
fn queries_do_not_wait_for_a_write() {
    let library = Library::new();
    library.index(1, &analysis("ep1.webm"));
    let (corpus, writing) = (&library.corpus, Barrier::new(2));
    let (finish, finished) = mpsc::channel::<()>();
    thread::scope(|threads| {
        let writing = &writing;
        threads.spawn(move || {
            let slow = corpus.database.write(|transaction| {
                transaction.execute("DELETE FROM analyses", [])?;
                writing.wait();
                finished.recv().unwrap();
                Ok(())
            });
            slow.unwrap();
        });
        writing.wait();
        let start = Instant::now();
        // Each one sees the last finished state.
        assert_eq!(corpus.stats().unwrap().words, 5);
        assert_eq!(corpus.analyses().unwrap().items.len(), 1);
        assert_eq!(library.occurrences(None, "that").total, 1);
        assert_eq!(corpus.reduction().unwrap().measured, 1);
        assert_eq!(corpus.jobs().unwrap().len(), 1);
        // Nor do they wait to keep what they computed.
        corpus
            .refresh(&[(1, metrics::compute(&analysis("x")))])
            .unwrap();
        assert!(start.elapsed() < Duration::from_secs(4));
        finish.send(()).unwrap();
    });
    assert_eq!(library.corpus.stats().unwrap().words, 0);
}

#[test]
fn many_threads_share_the_corpus() {
    let library = Arc::new(Library::new());
    let threads: Vec<_> = (0..8_u16)
        .map(|number| {
            let library = library.clone();
            thread::spawn(move || {
                for round in 0..5 {
                    library.index(number * 5 + round, &analysis("ep.webm"));
                    let stats = library.corpus.stats().unwrap();
                    // Never half an analysis.
                    assert_eq!(stats.words, stats.analyses * 5);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(library.corpus.stats().unwrap().analyses, 40);
}

/// Every step of how SQLite answers a query.
fn plan(library: &Library, sql: &str, parameters: Vec<Value>) -> Vec<String> {
    let file = Connection::open(library.file()).unwrap();
    let mut plan = file.prepare(&format!("EXPLAIN QUERY PLAN {sql}")).unwrap();
    let steps = plan.query_map(params_from_iter(parameters), |row| row.get(3));
    steps.unwrap().map(Result::unwrap).collect()
}

#[test]
fn the_occurrences_are_read_in_order_from_an_index() {
    let library = Library::new();
    for (phenomenon, word, index) in [
        (None, None, "SCAN words USING COVERING INDEX labeled_words"),
        (
            Some(Phenomenon::Linking),
            None,
            "SEARCH labels USING COVERING INDEX words_by_label (label=?)",
        ),
        (
            None,
            Some("to"),
            "SEARCH words USING COVERING INDEX words_by_key (key=?)",
        ),
        (
            Some(Phenomenon::Linking),
            Some("to"),
            "SEARCH words USING COVERING INDEX words_by_key (key=?)",
        ),
    ] {
        let query = OccurrenceQuery {
            phenomenon,
            word: word.map(str::to_owned),
            limit: None,
        };
        let Selection {
            words,
            mut parameters,
        } = Selection::of(&query);
        let total = plan(
            &library,
            &format!("SELECT count(*) FROM {words}"),
            parameters.clone(),
        );
        assert_eq!(total[0], index);
        parameters.push(Value::from(200));
        let steps = plan(&library, &listing(words), parameters);
        assert!(steps.contains(&index.to_owned()), "{steps:#?}");
        // The only sort is that of the few that were found.
        let sorts = steps.iter().filter(|step| step.contains("TEMP B-TREE"));
        assert!(sorts.count() <= 1, "{steps:#?}");
        let scans = steps.iter().filter(|step| step.starts_with("SCAN"));
        for scan in scans {
            assert!(scan == index || scan == "SCAN found", "{steps:#?}");
        }
    }
}

#[test]
fn the_other_queries_use_their_indexes() {
    let library = Library::new();
    let first = |sql, parameters| plan(&library, sql, parameters).swap_remove(0);
    assert_eq!(
        first(PHENOMENA, vec![]),
        "SCAN labels USING COVERING INDEX words_by_label"
    );
    assert_eq!(
        first(TOP_WORDS, vec![]),
        "SCAN words USING COVERING INDEX labeled_words"
    );
    assert_eq!(
        first(VARIANTS, vec![Value::from("to".to_owned())]),
        "SEARCH words USING INDEX words_by_key (key=?)"
    );
    // A row per analysis: there is nothing to look up.
    for sql in [TOTALS, ANALYSES, MEASURES] {
        let parameters = vec![Value::from(1); sql.matches('?').count()];
        let steps = plan(&library, sql, parameters);
        assert!(
            steps.iter().any(|step| step == "SCAN analyses"),
            "{steps:?}"
        );
    }
}
