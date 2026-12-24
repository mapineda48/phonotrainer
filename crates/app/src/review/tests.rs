use std::{fs, thread};

use pt_domain::Analysis;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::*;
use crate::{store::AnalysisFolder, test_support::analysis};

/// An analysis on disk.
struct Clip {
    _directory: TempDir,
    folder: AnalysisFolder,
}

impl Clip {
    fn new(analysis: &Analysis) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let folder = AnalysisFolder::new(directory.path());
        let clip = Self {
            _directory: directory,
            folder,
        };
        clip.analyze(analysis);
        clip
    }

    fn analyze(&self, analysis: &Analysis) {
        let json = serde_json::to_vec(analysis).unwrap();
        fs::write(self.folder.document(), json).unwrap();
    }

    fn save(&self, given: &[GivenVerdict]) -> Review {
        let request = ReviewRequest {
            seed: 48,
            n: 20,
            verdicts: given.to_vec(),
        };
        save(&self.folder, &request).unwrap()
    }

    fn read(&self) -> Review {
        read(&self.folder).unwrap()
    }

    fn file(&self) -> Value {
        serde_json::from_slice(&fs::read(self.folder.review()).unwrap()).unwrap()
    }
}

fn given((segment, word_idx): (usize, usize), verdict: Verdict) -> GivenVerdict {
    GivenVerdict {
        segment,
        word_idx,
        verdict,
        note: String::new(),
    }
}

fn verdicts(review: &Review) -> Vec<((usize, usize), Verdict)> {
    let items = review.items.iter();
    items
        .map(|i| ((i.segment, i.word_idx), i.verdict))
        .collect()
}

/// Many words like those of [`analysis`], none of them certain nor uncertain.
fn long(words: usize) -> Analysis {
    let mut long = analysis("long.wav");
    let work = long.segments[0].words[2].clone();
    long.segments.truncate(1);
    long.segments[0].words = vec![work; words];
    long
}

#[test]
fn a_sample_is_the_same_every_time() {
    let analysis = long(200);
    let first = sample(&analysis, 20, 7);
    assert_eq!(first, sample(&analysis, 20, 7));
    assert_ne!(first.items, sample(&analysis, 20, 8).items);
    let places: Vec<_> = first
        .items
        .iter()
        .map(|i| (i.segment, i.word_idx))
        .collect();
    assert_eq!(places.len(), 20);
    assert!(places.is_sorted_by(|a, b| a < b));
}

#[test]
fn a_larger_sample_has_the_words_of_a_smaller_one() {
    let analysis = long(100);
    let larger = sample(&analysis, 40, 3).items;
    assert!(
        sample(&analysis, 15, 3)
            .items
            .iter()
            .all(|i| larger.contains(i))
    );
}

#[test]
fn a_sample_has_no_more_words_than_there_are_or_than_allowed() {
    let places = |sample: ReviewSample| sample.items.len();
    assert_eq!(places(sample(&analysis("a.wav"), 20, 48)), 5);
    let many = sample(&long(600), 9_999, 48);
    assert_eq!((many.n, places(many)), (500, 500));
    let mut empty = analysis("a.wav");
    empty.segments.clear();
    assert_eq!(places(sample(&empty, 20, 48)), 0);
}

#[test]
fn an_item_says_what_was_said_around_the_word() {
    let sample = sample(&analysis("a.wav"), 5, 48);
    let last = sample.items.last().unwrap();
    assert_eq!(
        (last.segment, last.word_idx, last.word.word.as_str()),
        (1, 1, "go")
    );
    assert_eq!(last.segment_text, "wanna go");
    assert_eq!((last.segment_start, last.segment_end), (2.0, 3.0));
}

/// Statistical: with a fixed seed it always gives the same.
#[test]
fn uncertain_words_are_drawn_more_often() {
    let mut analysis = long(200);
    for word in &mut analysis.segments[0].words[..20] {
        word.low_confidence = true;
        word.attracted_count = 1;
        word.diff_cost = 1.0;
    }
    let times: usize = (0..50)
        .map(|seed| {
            let items = sample(&analysis, 20, seed).items;
            items.iter().filter(|item| item.word_idx < 20).count()
        })
        .sum();
    // A tenth of the words: without weights they would be 100 of the 1000 drawn.
    assert!(times > 350, "{times}");
}

#[test]
fn an_analysis_without_a_review_has_an_empty_one() {
    let review = Clip::new(&analysis("a.wav")).read();
    assert_eq!((review.agreement.seed, review.agreement.n), (48, 20));
    assert_eq!(
        (review.agreement.sampled, review.agreement.accuracy),
        (0, None)
    );
    assert!(review.items.is_empty() && review.outdated == 0);
}

#[test]
fn a_review_is_kept_with_what_the_analysis_said() {
    let clip = Clip::new(&analysis("a.wav"));
    let mut wrong = given((0, 1), Verdict::Wrong);
    wrong.note = "it is a «ʔ»".into();
    let saved = clip.save(&[given((1, 0), Verdict::Ok), wrong]);
    assert_eq!(clip.read(), saved);
    let agreement = saved.agreement;
    assert_eq!((agreement.ok, agreement.wrong, agreement.unsure), (1, 1, 0));
    assert_eq!((agreement.sampled, agreement.accuracy), (2, Some(0.5)));
    let that = json!({
        "segment": 0, "word_idx": 1, "word": "that", "t_start": 0.4, "t_end": 0.58,
        "phenomena": ["t_deletion"], "attracted_count": 0, "low_confidence": false,
        "realized_ipa": "ðæ", "verdict": "wrong", "note": "it is a «ʔ»",
    });
    assert_eq!(clip.file()["items"][0], that);
    // Nothing else is left in the folder.
    let folder = clip.folder.review();
    assert_eq!(fs::read_dir(folder.parent().unwrap()).unwrap().count(), 2);
}

#[test]
fn unsure_does_not_count_for_the_accuracy() {
    let clip = Clip::new(&analysis("a.wav"));
    assert_eq!(
        clip.save(&[given((0, 0), Verdict::Unsure)])
            .agreement
            .accuracy,
        None
    );
    let words = [(0, 0), (0, 1), (0, 2)];
    let [a, b, c] = words.map(|place| given(place, Verdict::Ok));
    let review = clip.save(&[
        a,
        b,
        c,
        given((1, 0), Verdict::Wrong),
        given((1, 1), Verdict::Unsure),
    ]);
    assert_eq!(review.agreement.accuracy, Some(0.75));
    assert_eq!(review.agreement.sampled, 5);
    // To three decimals.
    let review = clip.save(&[given((0, 0), Verdict::Unsure)]);
    assert_eq!(review.agreement.accuracy, Some(0.667));
}

/// The interface may send only those of the sample on the screen.
#[test]
fn saving_loses_no_verdict() {
    let clip = Clip::new(&analysis("a.wav"));
    clip.save(&[given((0, 0), Verdict::Ok), given((0, 1), Verdict::Ok)]);
    let review = clip.save(&[
        given((0, 1), Verdict::Wrong),
        given((1, 1), Verdict::Unsure),
    ]);
    let expected = [
        ((0, 0), Verdict::Ok),
        ((0, 1), Verdict::Wrong),
        ((1, 1), Verdict::Unsure),
    ];
    assert_eq!(verdicts(&review), expected);
    assert_eq!(verdicts(&clip.save(&[])), expected);
}

#[test]
fn verdicts_saved_at_once_are_all_kept() {
    let clip = Clip::new(&long(40));
    thread::scope(|threads| {
        for word in 0..40 {
            let clip = &clip;
            threads.spawn(move || clip.save(&[given((0, word), Verdict::Ok)]));
        }
    });
    assert_eq!(clip.read().agreement.ok, 40);
}

#[test]
fn a_verdict_on_what_the_analysis_no_longer_says_is_kept_and_not_counted() {
    let original = analysis("a.wav");
    let changes: [fn(&mut Word); 7] = [
        |word| word.word = "then".into(),
        |word| word.start += 0.001,
        |word| word.end += 0.001,
        |word| word.phenomena.clear(),
        |word| word.attracted_count = 1,
        |word| word.low_confidence = true,
        |word| word.realized_ipa = "ðæʔ".into(),
    ];
    for change in changes {
        let clip = Clip::new(&original);
        clip.save(&[given((0, 0), Verdict::Ok), given((0, 1), Verdict::Wrong)]);
        let mut again = original.clone();
        change(&mut again.segments[0].words[1]);
        clip.analyze(&again);

        let review = clip.read();
        assert_eq!(verdicts(&review), [((0, 0), Verdict::Ok)]);
        assert_eq!((review.outdated, review.agreement.accuracy), (1, Some(1.0)));
        // Not even a new one on the same word takes it out of the file.
        let review = clip.save(&[given((0, 1), Verdict::Ok)]);
        assert_eq!((review.outdated, review.agreement.ok), (1, 2));
        assert_eq!(clip.read(), review);
        assert_eq!(clip.file()["items"].as_array().unwrap().len(), 3);
    }
}

#[test]
fn a_verdict_counts_again_when_the_analysis_does() {
    let original = analysis("a.wav");
    let clip = Clip::new(&original);
    clip.save(&[given((0, 1), Verdict::Wrong), given((1, 1), Verdict::Ok)]);
    let mut shorter = original.clone();
    shorter.segments.pop();
    shorter.segments[0].words[1].phenomena.clear();
    clip.analyze(&shorter);
    assert_eq!(clip.save(&[given((0, 1), Verdict::Ok)]).outdated, 2);

    clip.analyze(&original);
    let review = clip.read();
    assert_eq!(
        verdicts(&review),
        [((0, 1), Verdict::Wrong), ((1, 1), Verdict::Ok)]
    );
    assert_eq!(review.outdated, 1);
}

/// It has no size of the sample, nor what was heard, and has the path of the document. The first
/// ones had other verdicts.
#[test]
fn a_review_of_the_previous_application_is_read_and_kept() {
    let clip = Clip::new(&analysis("a.wav"));
    let item = |word_idx, word, (start, end), phenomena, verdict| {
        json!({
            "segment": 0, "word_idx": word_idx, "word": word, "t_start": start, "t_end": end,
            "phenomena": phenomena, "attracted_count": 0, "low_confidence": false,
            "verdict": verdict, "note": "",
        })
    };
    let that = item(1, "that", (0.4, 0.58), json!(["t_deletion"]), "ok");
    let work = item(2, "work", (0.8, 0.98), json!([]), "another");
    let old = json!({
        "analysis": "somewhere/analysis.json", "seed": 7, "ok": 1, "wrong": 0, "unsure": 0,
        "sampled": 2, "accuracy": 1.0, "items": [that, work],
    });
    fs::write(clip.folder.review(), old.to_string()).unwrap();

    let review = clip.read();
    assert_eq!(verdicts(&review), [((0, 1), Verdict::Ok)]);
    assert_eq!((review.outdated, review.agreement.seed), (1, 7));
    let sample = sample(&analysis("a.wav"), review.agreement.n, 7);
    assert!(
        sample
            .items
            .iter()
            .any(|i| (i.segment, i.word_idx) == (0, 1))
    );

    clip.save(&[given((0, 0), Verdict::Ok)]);
    let items = &clip.file()["items"];
    assert_eq!(items[0], work);
    assert_eq!(items[2], that);
}

/// Reopened with fewer words than were asked for, some with a verdict would be missing.
#[test]
fn the_sample_of_an_old_review_has_every_word_with_a_verdict() {
    let analysis = long(120);
    let clip = Clip::new(&analysis);
    let drawn = sample(&analysis, 40, 48).items;
    // Every other one, as when some are left for later.
    let some: Vec<_> = drawn
        .iter()
        .step_by(2)
        .map(|i| given((i.segment, i.word_idx), Verdict::Ok))
        .collect();
    clip.save(&some);
    assert_eq!(clip.read().agreement.n, 20);
    let mut old = clip.file();
    old.as_object_mut().unwrap().remove("n");
    fs::write(clip.folder.review(), old.to_string()).unwrap();

    let review = clip.read();
    let n = review.agreement.n;
    assert!((20..=40).contains(&n), "{n}");
    let reopened = sample(&analysis, n, 48).items;
    let has = |i: &ReviewItem| reopened.iter().any(|r| r.word_idx == i.word_idx);
    assert!(review.items.iter().all(has));
    // And no larger than it takes.
    let fewer = sample(&analysis, n - 1, 48).items;
    assert!(
        !review
            .items
            .iter()
            .all(|i| fewer.iter().any(|r| r.word_idx == i.word_idx))
    );
}

#[test]
fn a_file_that_is_no_review_is_an_error_and_stays() {
    let clip = Clip::new(&analysis("a.wav"));
    for contents in ["", "{", "[]", "{\"seed\": 48}"] {
        fs::write(clip.folder.review(), contents).unwrap();
        let request = ReviewRequest {
            seed: 48,
            n: 20,
            verdicts: vec![given((0, 0), Verdict::Ok)],
        };
        let refused = [read(&clip.folder), save(&clip.folder, &request)];
        for refused in refused {
            assert!(
                matches!(refused, Err(ReviewError::NotAReview { .. })),
                "{refused:?}"
            );
        }
        assert_eq!(fs::read_to_string(clip.folder.review()).unwrap(), contents);
    }
}

#[test]
fn a_verdict_on_a_word_that_is_not_there_is_an_error() {
    let clip = Clip::new(&analysis("a.wav"));
    for place in [(0, 3), (2, 0)] {
        let request = ReviewRequest {
            seed: 48,
            n: 20,
            verdicts: vec![given((0, 0), Verdict::Ok), given(place, Verdict::Ok)],
        };
        let refused = save(&clip.folder, &request).unwrap_err();
        assert!(
            matches!(refused, ReviewError::NoSuchWord { .. }),
            "{refused:?}"
        );
        assert!(!clip.folder.review().exists());
    }
}

#[test]
fn without_a_document_there_is_no_review() {
    let directory = tempfile::tempdir().unwrap();
    let refused = read(&AnalysisFolder::new(directory.path())).unwrap_err();
    assert!(matches!(refused, ReviewError::Store(_)), "{refused:?}");
}

#[test]
fn a_verdict_without_a_note_is_understood() {
    let request = json!({
        "seed": 48, "n": 20,
        "verdicts": [{"segment": 0, "word_idx": 1, "verdict": "unsure"}],
    });
    let request: ReviewRequest = serde_json::from_value(request).unwrap();
    assert_eq!(request.verdicts, [given((0, 1), Verdict::Unsure)]);
}
