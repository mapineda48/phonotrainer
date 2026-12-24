//! Random input, exported by `tools/parity-rules/export.py` into `/.local/parity-rules`.

use std::collections::BTreeMap;

use pt_domain::{Analysis, LinkType, Phenomenon, Phone, TimedPhone, analysis::Metrics};
use pt_phonetics::{
    diff, lexicon, metrics, reference,
    rules::{self, Citation, Setting, SpokenWord},
};
use serde::Deserialize;
use serde_json::Value;

use crate::{assert_same_json, op_name, read};

#[derive(Deserialize)]
struct Row(Phone, f64, f64);

fn timed(rows: &[Row]) -> Vec<TimedPhone> {
    rows.iter()
        .map(|&Row(phone, start, end)| TimedPhone {
            phone,
            start,
            end,
            score: 1.0,
        })
        .collect()
}

#[test]
fn phones_are_classified_and_priced_alike() {
    #[derive(Deserialize)]
    struct Phones {
        symbols: Vec<Facts>,
        cost_symbols: Vec<String>,
        costs: Vec<Vec<String>>,
    }
    #[derive(Deserialize)]
    struct Facts {
        symbol: Phone,
        vowel: bool,
        schwa_like: bool,
        full_vowel: bool,
        diphthong: bool,
        syllabic: bool,
    }

    let Some(phones) = read::<Phones>("parity-rules/phones.json") else {
        return;
    };
    assert_eq!(phones.symbols.len(), Phone::ALL.len());
    for facts in &phones.symbols {
        let phone = facts.symbol;
        assert_eq!(phone.is_vowel(), facts.vowel, "{phone}");
        assert_eq!(phone.is_schwa_like(), facts.schwa_like, "{phone}");
        assert_eq!(phone.is_full_vowel(), facts.full_vowel, "{phone}");
        assert_eq!(phone.is_diphthong(), facts.diphthong, "{phone}");
        assert_eq!(phone.is_syllabic(), facts.syllabic, "{phone}");
    }

    let mut compared = 0;
    for (a, costs) in phones.cost_symbols.iter().zip(&phones.costs) {
        for (b, cost) in phones.cost_symbols.iter().zip(costs) {
            // The starts of the diphthongs are not phones: the rules and the metrics cover them.
            let (Ok(a), Ok(b)) = (a.parse(), b.parse()) else {
                continue;
            };
            let expected: f64 = cost.parse().unwrap();
            assert_eq!(diff::phone_cost(a, b), expected, "{a} {b}");
            compared += 1;
        }
    }
    assert_eq!(compared, Phone::ALL.len().pow(2));
}

#[derive(Deserialize)]
struct Case {
    first_in_segment: bool,
    narrow: bool,
    words: Vec<CaseWord>,
}

#[derive(Deserialize)]
struct CaseWord {
    word: String,
    start: f64,
    end: f64,
    canonical: Vec<Row>,
    real: Vec<Row>,
    dict_syllables: Option<usize>,
    dict_has_td: bool,
    ops: Vec<(String, Option<usize>, Option<usize>, f64)>,
    diff_cost: f64,
    phenomena: Vec<Phenomenon>,
    low_confidence: bool,
    link: Option<LinkType>,
    link_next: bool,
    lexical_form: Option<String>,
    lexical_expansion: Option<String>,
}

#[test]
fn random_words_get_the_same_operations_and_labels() {
    let Some(cases) = read::<Vec<Case>>("parity-rules/detect.json") else {
        return;
    };
    let mut words = 0;
    let mut labeled = BTreeMap::<_, u32>::new();
    let mut mismatches = Vec::new();
    for (n, case) in cases.iter().enumerate() {
        let phones: Vec<_> = case
            .words
            .iter()
            .map(|word| (timed(&word.canonical), timed(&word.real)))
            .collect();
        let spoken: Vec<_> = case
            .words
            .iter()
            .zip(&phones)
            .map(|(word, (canonical, realized))| SpokenWord {
                text: &word.word,
                start: word.start,
                end: word.end,
                canonical,
                realized,
                citation: word.dict_syllables.map(|syllables| Citation {
                    syllables,
                    has_t_or_d: word.dict_has_td,
                }),
            })
            .collect();
        let setting = Setting {
            starts_utterance: case.first_in_segment,
            hears_unreleased: case.narrow,
        };
        let labels = rules::detect(&spoken, setting);
        assert_eq!(labels.len(), case.words.len());

        for ((expected, spoken), found) in case.words.iter().zip(&spoken).zip(&labels) {
            words += 1;
            for label in &expected.phenomena {
                *labeled.entry(label.key()).or_default() += 1;
            }
            let ops: Vec<_> = found
                .ops
                .iter()
                .map(|&op| {
                    (
                        op_name(op).to_owned(),
                        op.canonical(),
                        op.realized(),
                        op.cost(spoken.canonical, spoken.realized),
                    )
                })
                .collect();
            let divergence = diff::divergence(&found.ops, spoken.canonical, spoken.realized);
            let phenomena: Vec<_> = found.phenomena.iter().copied().collect();
            let same = ops == expected.ops
                && divergence == expected.diff_cost
                && phenomena == expected.phenomena
                && found.low_confidence == expected.low_confidence
                && found.link == expected.link
                && found.link.is_some() == expected.link_next
                && found.contraction.map(|c| c.form) == expected.lexical_form.as_deref()
                && found.contraction.map(|c| c.expansion) == expected.lexical_expansion.as_deref();
            if !same {
                mismatches.push(format!(
                    "case {n}, {:?}: {phenomena:?} {:?} {:?} {divergence}, not {:?} {:?} {:?} {}",
                    expected.word,
                    found.link,
                    found.contraction,
                    expected.phenomena,
                    expected.link,
                    expected.lexical_form,
                    expected.diff_cost,
                ));
            }
        }
    }
    println!("{words} words in {} sequences: {labeled:?}", cases.len());
    assert_eq!(labeled.len(), Phenomenon::ALL.len(), "every label is tried");
    assert!(
        mismatches.is_empty(),
        "{} words differ, such as\n{}",
        mismatches.len(),
        mismatches[..mismatches.len().min(20)].join("\n")
    );
}

#[test]
fn phones_are_shared_out_to_the_same_words() {
    #[derive(Deserialize)]
    struct Case {
        words: Vec<(f64, f64)>,
        phones: Vec<Row>,
        assigned: Vec<Vec<usize>>,
    }

    let Some(cases) = read::<Vec<Case>>("parity-rules/assign.json") else {
        return;
    };
    for (n, case) in cases.iter().enumerate() {
        let phones = timed(&case.phones);
        let expected: Vec<Vec<_>> = case
            .assigned
            .iter()
            .map(|word| word.iter().map(|&k| phones[k]).collect())
            .collect();
        assert_eq!(
            diff::assign_to_words(&phones, &case.words),
            expected,
            "case {n}"
        );
    }
    println!("{} segments", cases.len());
}

#[derive(Deserialize)]
struct Measured {
    analysis: Analysis,
    metrics: Value,
}

#[test]
fn random_analyses_get_the_same_metrics() {
    let Some(documents) = read::<Vec<Measured>>("parity-rules/metrics.json") else {
        return;
    };
    let mut computed = Vec::new();
    for (n, document) in documents.iter().enumerate() {
        let metrics = metrics::compute(&document.analysis);
        assert_same_json(&metrics, &document.metrics, &format!("analysis {n}"));
        let counts = rules::count_phenomena(&document.analysis.segments);
        assert_eq!(
            counts.as_slice(),
            document.analysis.summary.phenomena_counts.as_slice(),
            "analysis {n}"
        );
        computed.push(metrics);
    }
    println!("{} analyses", computed.len());

    #[derive(Deserialize)]
    struct Pool {
        analyses: Vec<usize>,
        by_engine: Vec<(String, Value)>,
    }
    let Some(pools) = read::<Vec<Pool>>("parity-rules/corpus.json") else {
        return;
    };
    for (n, pool) in pools.iter().enumerate() {
        let analyses: Vec<&Metrics> = pool.analyses.iter().map(|&i| &computed[i]).collect();
        let by_engine = metrics::pool_by_engine(analyses);
        assert_eq!(by_engine.len(), pool.by_engine.len(), "pool {n}");
        for ((engine, found), (expected_engine, expected)) in by_engine.iter().zip(&pool.by_engine)
        {
            assert_eq!(engine, expected_engine, "pool {n}");
            assert_same_json(found, expected, &format!("pool {n}, {engine}"));
        }
    }
    println!("{} pools", pools.len());
}

#[test]
fn the_texts_and_the_word_lists_are_the_same() {
    #[derive(Deserialize)]
    struct Lexicon {
        function_words: Vec<String>,
        content_words: Vec<String>,
    }

    let Some(expected) = read::<Value>("parity-rules/reference.json") else {
        return;
    };
    let taxonomy = serde_json::to_value(reference::taxonomy()).unwrap();
    for (key, found) in taxonomy.as_object().unwrap() {
        if key == "ipa_tokens" {
            // Python left the order between symbols of the same length to chance.
            let sorted = |value: &Value| {
                let mut tokens: Vec<_> = value.as_array().unwrap().clone();
                tokens.sort_by_key(ToString::to_string);
                tokens
            };
            assert_eq!(sorted(found), sorted(&expected[key]));
        } else {
            assert_eq!(found.to_string(), expected[key].to_string(), "{key}");
        }
    }

    let Some(words) = read::<Lexicon>("parity-rules/lexicon.json") else {
        return;
    };
    for word in &words.function_words {
        assert!(lexicon::is_function_word(word), "{word}");
    }
    for word in &words.content_words {
        assert!(!lexicon::is_function_word(word), "{word}");
    }
}
