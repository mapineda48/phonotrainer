use std::cmp::Reverse;

use pt_app::{
    corpus::{Corpus, OccurrenceQuery},
    index::LibraryIndex,
    store::AnalysisFolder,
};
use pt_domain::job::JobId;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Export, answers::differences};

/// The questions put to the previous application and its answers.
#[derive(Deserialize)]
struct Answers {
    /// The jobs in the order they were indexed, and the document of each.
    jobs: Vec<(JobId, String)>,
    /// One that was indexed once more at the end.
    again: JobId,
    stats: Value,
    metrics: Value,
    analyses: Value,
    occurrences: Vec<(Value, Value)>,
    variants: Vec<Value>,
}

/// What the interface never read.
const DROPPED: [&str; 5] = [
    "word_key",
    "material",
    "result_dir",
    "language",
    "asr_model",
];

#[derive(Default)]
struct Comparison {
    answers: usize,
    differences: Vec<String>,
}

impl Comparison {
    fn compare(&mut self, name: &str, ours: &impl Serialize, theirs: &Value) {
        self.answers += 1;
        let found = differences(ours, theirs, &DROPPED);
        let found = found.into_iter().map(|found| format!("{name}{found}"));
        self.differences.extend(found);
    }
}

fn compare(export: &Export) {
    let mut theirs: Answers = export.read("corpus.json");
    let folder = tempfile::tempdir().unwrap();
    let corpus = Corpus::open(&folder.path().join("corpus.db")).unwrap();
    let index = |(job, document): &(JobId, String)| {
        let document = export.root.join(document);
        let folder = AnalysisFolder::new(document.parent().unwrap());
        corpus.index(job, &folder, &folder.read().unwrap()).unwrap();
    };
    theirs.jobs.iter().for_each(index);
    let again = theirs.jobs.iter().filter(|(job, _)| *job == theirs.again);
    again.for_each(index);

    let mut all = Comparison::default();
    all.compare("stats", &corpus.stats().unwrap(), &theirs.stats);
    let reduction = corpus.reduction().unwrap();
    all.compare("metrics", &reduction, &theirs.metrics);
    let engines = theirs.metrics["by_engine"].as_object().unwrap().keys();
    assert!(engines.eq(reduction.by_engine.keys()));

    let mut analyses = serde_json::to_value(corpus.analyses().unwrap()).unwrap();
    let items = analyses["items"].as_array_mut().unwrap();
    for (ours, theirs) in items
        .iter_mut()
        .zip(theirs.analyses["items"].as_array().unwrap())
    {
        // Theirs was a counter, for the order not to depend on the clock.
        ours["indexed_at"] = theirs["indexed_at"].clone();
    }
    all.compare("analyses", &analyses, &theirs.analyses);

    let mut listed = 0;
    for (query, theirs) in &theirs.occurrences {
        let query: OccurrenceQuery = serde_json::from_value(query.clone()).unwrap();
        let ours = corpus.occurrences(&query).unwrap();
        listed += ours.items.len();
        all.compare(&format!("{query:?}"), &ours, theirs);
    }
    for theirs in &mut theirs.variants {
        // They left the order of those as frequent as each other to SQLite.
        let variants = theirs["variants"].as_array_mut().unwrap();
        variants.sort_by_key(|said| {
            let form = said["realized_ipa"].as_str().unwrap().to_owned();
            (Reverse(said["count"].as_u64()), form)
        });
        let word = theirs["word"].as_str().unwrap();
        all.compare(word, &corpus.variants(word).unwrap(), theirs);
    }
    println!(
        "{} analyses indexed, {} answers compared, {listed} occurrences among them",
        theirs.jobs.len(),
        all.answers
    );
    let shown = &all.differences[..all.differences.len().min(40)];
    assert!(
        shown.is_empty(),
        "{} differences: {shown:#?}",
        all.differences.len()
    );
}

#[test]
fn the_corpus_answers_the_same() {
    compare(&Export::synthetic());
}

#[test]
fn the_corpus_answers_the_same_over_recorded_clips() {
    if let Some(export) = Export::recorded() {
        compare(&export);
    }
}
