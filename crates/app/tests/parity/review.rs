use std::{fs, path::Path};

use pt_app::{
    review::{self, GivenVerdict, ReviewRequest},
    store::AnalysisFolder,
};
use serde::Deserialize;
use serde_json::Value;

use crate::{Export, answers::differences};

#[derive(Deserialize)]
struct Answers {
    samples: Vec<Sample>,
    reviews: Vec<Reviewed>,
}

#[derive(Deserialize)]
struct Sample {
    document: String,
    n: u32,
    seed: i64,
    answer: Value,
}

/// Verdicts on a sample of a document, the file the previous application wrote with them and what
/// it answered when asked for the review.
#[derive(Deserialize)]
struct Reviewed {
    document: String,
    n: u32,
    seed: i64,
    verdicts: Vec<GivenVerdict>,
    file: String,
    answer: Value,
}

fn folder_of(document: &Path) -> AnalysisFolder {
    AnalysisFolder::new(document.parent().unwrap())
}

fn compare(export: &Export) {
    let theirs: Answers = export.read("reviews.json");
    let mut words = 0;
    for sample in &theirs.samples {
        let analysis = folder_of(&export.root.join(&sample.document))
            .read()
            .unwrap();
        let ours = review::sample(&analysis, sample.n, sample.seed);
        words += ours.items.len();
        let mut ours = serde_json::to_value(ours).unwrap();
        // They gave the word as the document has it, and the oldest lack some fields: reading
        // those is compared in the tests of the pipeline.
        let items = ours["items"].as_array_mut().unwrap();
        let theirs = &sample.answer;
        for (ours, theirs) in items.iter_mut().zip(theirs["items"].as_array().unwrap()) {
            let theirs = theirs["word"].as_object().unwrap();
            let ours = ours["word"].as_object_mut().unwrap();
            ours.retain(|field, _| theirs.contains_key(field));
        }
        let found = differences(&ours, theirs, &[]);
        assert!(found.is_empty(), "{} {found:#?}", sample.document);
    }

    let mut verdicts = 0;
    for reviewed in &theirs.reviews {
        let folder = tempfile::tempdir().unwrap();
        let folder = AnalysisFolder::new(folder.path());
        fs::create_dir_all(folder.document().parent().unwrap()).unwrap();
        fs::copy(export.root.join(&reviewed.document), folder.document()).unwrap();
        let request = ReviewRequest {
            seed: reviewed.seed,
            n: reviewed.n,
            verdicts: reviewed.verdicts.clone(),
        };
        let saved = review::save(&folder, &request).unwrap();
        verdicts += saved.items.len();
        assert_eq!(saved.outdated, 0);
        assert_eq!(review::read(&folder).unwrap(), saved);
        same(&saved, &reviewed.answer);

        // And from the file they wrote.
        fs::write(folder.review(), &reviewed.file).unwrap();
        let read = review::read(&folder).unwrap();
        assert_eq!(read.outdated, 0);
        assert!(read.agreement.n <= reviewed.n.max(review::DEFAULT_SAMPLE));
        same(&read, &reviewed.answer);
    }
    println!(
        "{} samples compared, of {words} words, and {} reviews, of {verdicts} verdicts",
        theirs.samples.len(),
        theirs.reviews.len()
    );
}

fn same(ours: &review::Review, theirs: &Value) {
    let mut found = differences(ours, theirs, &[]);
    // What this application adds.
    found.retain(|found| {
        let new = ["/n", "/outdated", "/realized_ipa"].map(|field| format!("{field}: only ours"));
        !new.iter().any(|new| found.ends_with(new))
    });
    assert!(found.is_empty(), "{found:#?}");
}

#[test]
fn samples_and_reviews_are_the_same() {
    compare(&Export::synthetic());
}

#[test]
fn samples_and_reviews_are_the_same_over_recorded_clips() {
    if let Some(export) = Export::recorded() {
        compare(&export);
    }
}
