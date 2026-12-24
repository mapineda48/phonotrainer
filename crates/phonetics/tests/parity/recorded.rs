//! Calls recorded from the previous application: those its own tests make, random sentences of
//! dictionary words, and every stage of the analysis of a few clips. `tools/parity` exports them
//! into `/.local/parity`.

use std::{fs, path::PathBuf};

use pt_domain::{Analysis, LinkType, Phenomenon, Phone, TimedPhone, analysis::Metrics};
use pt_phonetics::{
    diff::{self, Op},
    metrics,
    rules::{self, Citation, Setting, SpokenWord},
};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::{assert_same_json, local, op_name, read, read_path};

/// A phone as the previous application passed it around; its symbol may be outside the inventory.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Heard {
    phone: String,
    start: f64,
    end: f64,
    #[serde(default)]
    score: f64,
}

/// `None` when a phone is outside the inventory, which the rules no longer take.
fn timed(phones: &[Heard]) -> Option<Vec<TimedPhone>> {
    phones
        .iter()
        .map(|heard| {
            Some(TimedPhone {
                phone: heard.phone.parse().ok()?,
                start: heard.start,
                end: heard.end,
                score: heard.score,
            })
        })
        .collect()
}

#[derive(Debug, Deserialize)]
struct RecordedOp {
    op: String,
    canonical: Option<Heard>,
    real: Option<Heard>,
    cost: f64,
}

/// The first way in which the operations differ. The recorded ones hold copies of the phones.
fn difference(
    ops: &[Op],
    canonical: &[TimedPhone],
    realized: &[TimedPhone],
    recorded: &[RecordedOp],
) -> Option<String> {
    let found = ops.iter().map(|&op| {
        (
            op_name(op),
            op.canonical().map(|i| canonical[i]),
            op.realized().map(|j| realized[j]),
            op.cost(canonical, realized),
        )
    });
    let one = |phone: &Option<Heard>| {
        let phone = phone.as_ref()?;
        timed(std::slice::from_ref(phone))?.pop()
    };
    let expected = recorded.iter().map(|recorded| {
        (
            recorded.op.as_str(),
            one(&recorded.canonical),
            one(&recorded.real),
            recorded.cost,
        )
    });
    (!found.clone().eq(expected))
        .then(|| format!("{:?}, not {recorded:?}", found.collect::<Vec<_>>()))
}

#[derive(Deserialize)]
struct Call<A, R> {
    #[serde(default)]
    test: String,
    args: A,
    result: R,
}

#[test]
fn phones_are_priced_alike() {
    #[derive(Deserialize)]
    struct Prices {
        phones: Vec<String>,
        gap_cost: f64,
        cost: Vec<Vec<f64>>,
    }

    let Some(prices) = read::<Prices>("parity/tables/phone_cost.json") else {
        return;
    };
    assert_eq!(prices.gap_cost, diff::GAP_COST);
    let phones: Vec<Option<Phone>> = prices.phones.iter().map(|p| p.parse().ok()).collect();
    let mut compared = 0;
    for (a, row) in phones.iter().zip(&prices.cost) {
        for (b, &expected) in phones.iter().zip(row) {
            if let (Some(a), Some(b)) = (*a, *b) {
                assert_eq!(diff::phone_cost(a, b), expected, "{a} {b}");
                compared += 1;
            }
        }
    }
    assert_eq!(compared, Phone::ALL.len().pow(2));
}

#[test]
fn words_are_aligned_alike() {
    #[derive(Deserialize)]
    struct Args {
        canonical: Vec<Heard>,
        real: Vec<Heard>,
        gap_cost: f64,
        cost_fn: Option<Value>,
    }

    let Some(calls) = read::<Vec<Call<Args, Vec<RecordedOp>>>>("parity/cases/diff.align_word.json")
    else {
        return;
    };
    let mut skipped = 0;
    for call in &calls {
        let args = &call.args;
        assert!(args.cost_fn.is_none() && args.gap_cost == diff::GAP_COST);
        let (Some(canonical), Some(realized)) = (timed(&args.canonical), timed(&args.real)) else {
            skipped += 1;
            continue;
        };
        let ops = diff::align(&canonical, &realized);
        assert_eq!(
            difference(&ops, &canonical, &realized, &call.result),
            None,
            "{}",
            call.test
        );
    }
    println!(
        "{} words, and {skipped} with phones outside the inventory",
        calls.len() - skipped
    );
}

#[test]
fn phones_are_shared_out_alike() {
    #[derive(Deserialize)]
    struct Span {
        start: f64,
        end: f64,
    }
    #[derive(Deserialize)]
    struct Args {
        real_phones: Vec<Heard>,
        word_spans: Vec<Span>,
    }

    let Some(calls) =
        read::<Vec<Call<Args, Vec<Vec<Heard>>>>>("parity/cases/diff.assign_real_to_words.json")
    else {
        return;
    };
    for call in &calls {
        let phones = timed(&call.args.real_phones).unwrap();
        let spans: Vec<_> = call
            .args
            .word_spans
            .iter()
            .map(|s| (s.start, s.end))
            .collect();
        let expected: Vec<_> = call
            .result
            .iter()
            .map(|word| timed(word).unwrap())
            .collect();
        assert_eq!(
            diff::assign_to_words(&phones, &spans),
            expected,
            "{}",
            call.test
        );
    }
    println!("{} segments", calls.len());
}

#[derive(Deserialize)]
struct Sentence {
    words: Vec<Entry>,
    first_in_segment: bool,
    narrow: bool,
}

#[derive(Deserialize)]
struct Entry {
    word: String,
    start: f64,
    end: f64,
    canonical: Vec<Heard>,
    #[serde(default)]
    real: Vec<Heard>,
    #[serde(default)]
    dict_arpabet: Option<Vec<String>>,
    #[serde(default)]
    oov: bool,
}

impl Entry {
    /// What the dictionary says of the word. The guess for an unknown word is no citation form.
    fn citation(&self) -> Option<Citation> {
        let arpabet = self.dict_arpabet.as_ref().filter(|_| !self.oov)?;
        Some(Citation {
            syllables: arpabet
                .iter()
                .filter(|p| p.ends_with(['0', '1', '2']))
                .count(),
            has_t_or_d: arpabet.iter().any(|p| p == "T" || p == "D"),
        })
    }
}

#[derive(Debug, Deserialize)]
struct Labeled {
    word: String,
    ops: Vec<RecordedOp>,
    phenomena: Vec<Phenomenon>,
    low_confidence: bool,
    boundary_link_next: bool,
    boundary_link_type: Option<LinkType>,
    lexical_form: Option<String>,
    #[serde(default)]
    lexical_expansion: Option<String>,
}

/// The words labeled otherwise; `None` when a phone is outside the inventory.
fn mislabeled(sentence: &Sentence, expected: &[Labeled]) -> Option<Vec<String>> {
    let phones: Vec<_> = sentence
        .words
        .iter()
        .map(|word| Some((timed(&word.canonical)?, timed(&word.real)?)))
        .collect::<Option<_>>()?;
    let spoken: Vec<_> = sentence
        .words
        .iter()
        .zip(&phones)
        .map(|(word, (canonical, realized))| SpokenWord {
            text: &word.word,
            start: word.start,
            end: word.end,
            canonical,
            realized,
            citation: word.citation(),
        })
        .collect();
    let found = rules::detect(
        &spoken,
        Setting {
            starts_utterance: sentence.first_in_segment,
            hears_unreleased: sentence.narrow,
        },
    );
    assert_eq!(found.len(), expected.len());
    let differs = |((found, spoken), expected): ((&rules::Labels, &SpokenWord<'_>), &Labeled)| {
        let ops = difference(&found.ops, spoken.canonical, spoken.realized, &expected.ops);
        let mut phenomena = expected.phenomena.clone();
        phenomena.sort();
        let same = ops.is_none()
            && found.phenomena.iter().eq(&phenomena)
            && found.low_confidence == expected.low_confidence
            && found.link == expected.boundary_link_type
            && found.link.is_some() == expected.boundary_link_next
            && found.contraction.map(|c| c.form) == expected.lexical_form.as_deref()
            && found.contraction.map(|c| c.expansion) == expected.lexical_expansion.as_deref();
        (!same).then(|| format!("{:?}: {found:?}, not {expected:?}", expected.word))
    };
    Some(
        found
            .iter()
            .zip(&spoken)
            .zip(expected)
            .filter_map(differs)
            .collect(),
    )
}

fn compare_sentences(name: &str) {
    let Some(calls) = read::<Vec<Call<Sentence, Vec<Labeled>>>>(name) else {
        return;
    };
    let (mut words, mut skipped) = (0, 0);
    for (n, call) in calls.iter().enumerate() {
        match mislabeled(&call.args, &call.result) {
            Some(differences) => {
                assert!(
                    differences.is_empty(),
                    "{n} {}: {differences:#?}",
                    call.test
                );
                words += call.result.len();
            }
            None => {
                println!("phones outside the inventory: {}", call.test);
                skipped += 1;
            }
        }
    }
    println!(
        "{name}: {words} words in {} sentences, and {skipped} sentences skipped",
        calls.len() - skipped
    );
}

#[test]
fn the_sentences_of_the_old_tests_are_labeled_alike() {
    compare_sentences("parity/cases/phenomena.detect.json");
}

#[test]
fn sentences_of_dictionary_words_are_labeled_alike() {
    compare_sentences("parity/cases/random.phenomena.detect.json");
}

/// The old tests only wrote the fields that `compute` read: fill in the ones it did not.
fn complete(mut analysis: Value) -> Analysis {
    fn fill(value: &mut Value, defaults: Value) {
        let object = value.as_object_mut().unwrap();
        for (key, default) in defaults.as_object().unwrap() {
            object.entry(key).or_insert_with(|| default.clone());
        }
    }
    fill(
        &mut analysis,
        json!({"meta": {}, "summary": {"phenomena_counts": {}}}),
    );
    fill(
        &mut analysis["meta"],
        json!({
            "source": "", "duration": 0.0, "language": "en", "phonotrainer_version": "",
            "models": {},
        }),
    );
    fill(
        &mut analysis["meta"]["models"],
        json!({"asr": "", "phones": "", "alignment": ""}),
    );
    for segment in analysis["segments"].as_array_mut().unwrap() {
        fill(
            segment,
            json!({
                "start": 0.0, "end": 0.0, "text": "", "f0_track": [], "emphasis_word_idx": null,
                "f0_stats": {"mean": null, "range": null, "final_contour": "flat"},
            }),
        );
        for word in segment["words"].as_array_mut().unwrap() {
            if let Some(form) = word.get_mut("form").filter(|form| form.is_object()) {
                fill(
                    form,
                    json!({"ipa": "", "strong_ipa": "", "weak": false, "scores": {}}),
                );
            }
        }
    }
    serde_json::from_value(analysis).unwrap()
}

#[test]
fn the_analyses_of_the_old_tests_measure_alike() {
    #[derive(Deserialize)]
    struct Args {
        analysis: Value,
    }
    #[derive(Deserialize)]
    struct Items {
        items: Vec<Option<Metrics>>,
    }

    let Some(calls) = read::<Vec<Call<Args, Value>>>("parity/cases/metrics.compute.json") else {
        return;
    };
    for call in &calls {
        let metrics = metrics::compute(&complete(call.args.analysis.clone()));
        assert_same_json(&metrics, &call.result, &call.test);
    }
    println!("{} analyses", calls.len());

    let Some(calls) = read::<Vec<Call<Items, Value>>>("parity/cases/metrics.aggregate.json") else {
        return;
    };
    for call in &calls {
        let items: Vec<_> = call.args.items.iter().flatten().collect();
        match metrics::pool(&items) {
            Some(pooled) => assert_same_json(&pooled, &call.result, &call.test),
            None => assert_eq!(call.result, Value::Null, "{}", call.test),
        }
    }
    println!("{} pools", calls.len());
}

/// Every `<clip>/<option>` folder that holds `file`.
fn clips(file: &str) -> Vec<PathBuf> {
    let folders = |dir: PathBuf| {
        let entries = fs::read_dir(dir).unwrap();
        let mut paths: Vec<_> = entries.map(|entry| entry.unwrap().path()).collect();
        paths.retain(|path| path.is_dir());
        paths.sort();
        paths
    };
    let Some(pipeline) = local("parity/pipeline") else {
        return Vec::new();
    };
    let options = folders(pipeline).into_iter().flat_map(folders);
    options.filter(|path| path.join(file).exists()).collect()
}

#[test]
fn the_segments_of_the_clips_are_labeled_alike() {
    #[derive(Deserialize)]
    struct Stages {
        realized: Vec<Heard>,
        buckets: Vec<Vec<Heard>>,
        detect_input: Sentence,
        detect_output: Vec<Labeled>,
    }

    let (mut segments, mut words) = (0, 0);
    for clip in clips("segments") {
        let mut stages: Vec<_> = fs::read_dir(clip.join("segments"))
            .unwrap()
            .map(|entry| entry.unwrap().path().join("stages.json"))
            .collect();
        stages.sort();
        for path in stages.iter().filter(|path| path.exists()) {
            let stages: Stages = read_path(path);
            let spans: Vec<_> = stages
                .detect_input
                .words
                .iter()
                .map(|w| (w.start, w.end))
                .collect();
            let buckets: Vec<_> = stages.buckets.iter().map(|b| timed(b).unwrap()).collect();
            let realized = timed(&stages.realized).unwrap();
            assert_eq!(
                diff::assign_to_words(&realized, &spans),
                buckets,
                "{}",
                path.display()
            );
            let differences = mislabeled(&stages.detect_input, &stages.detect_output).unwrap();
            assert!(
                differences.is_empty(),
                "{}: {differences:#?}",
                path.display()
            );
            segments += 1;
            words += spans.len();
        }
    }
    println!("{words} words in {segments} segments");
}

#[test]
fn the_analyses_of_the_clips_measure_alike() {
    let clips = clips("app/analysis.json");
    let mut words = 0;
    for clip in &clips {
        let context = clip.display().to_string();
        let document: Value = read_path(&clip.join("app/analysis.json"));
        let analysis: Analysis = serde_json::from_value(document.clone()).unwrap();
        let metrics = metrics::compute(&analysis);
        assert_same_json(&metrics, &document["summary"]["metrics"], &context);
        let counts = serde_json::to_string(&rules::count_phenomena(&analysis.segments)).unwrap();
        let expected = document["summary"]["phenomena_counts"].to_string();
        assert_eq!(counts, expected, "{context}");
        words += metrics.words.total;
    }
    println!("{words} words in {} analyses", clips.len());
}
