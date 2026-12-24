use pt_domain::analysis::{
    Contour, F0Stats, Models, PhoneCleanup, Rhythm, Segment, Summary, WordForm,
};

use super::*;

fn word(text: &str, canonical: &str, realized: &str) -> Word {
    let aligned = |spaced: &str| {
        spaced
            .split_whitespace()
            .enumerate()
            .map(|(k, symbol)| {
                let start = k as f64 * 0.06;
                AlignedPhone(symbol.to_owned(), start, start + 0.05)
            })
            .collect()
    };
    Word {
        word: text.to_owned(),
        start: 0.0,
        end: 0.3,
        canonical_ipa: canonical.replace(' ', ""),
        canonical_aligned: aligned(canonical),
        realized_ipa: realized.replace(' ', ""),
        realized_aligned: aligned(realized),
        realized_raw_ipa: String::new(),
        attracted_count: 0,
        diff_cost: 0.0,
        dict_ipa: canonical.replace(' ', ""),
        oov: false,
        canonical_text: None,
        no_canonical: false,
        phenomena: Vec::new(),
        low_confidence: false,
        boundary_link_next: false,
        boundary_link_type: None,
        lexical_form: None,
        lexical_expansion: None,
        alignment_fallback: false,
        form: None,
        variant_labels: Vec::new(),
    }
}

/// With another dictionary form and the labels the rules gave it.
fn labeled(word: Word, dict_ipa: &str, phenomena: &[Phenomenon]) -> Word {
    Word {
        dict_ipa: dict_ipa.to_owned(),
        phenomena: phenomena.to_vec(),
        ..word
    }
}

fn scored(word: Word, weak_margin: f64, h_drop_margin: Option<f64>) -> Word {
    Word {
        form: Some(WordForm {
            ipa: String::new(),
            strong_ipa: String::new(),
            weak: false,
            weak_margin: Some(weak_margin),
            scores: IndexMap::new(),
            h_dropped: None,
            h_drop_margin,
        }),
        ..word
    }
}

fn analysis(words: Vec<Word>) -> Analysis {
    Analysis {
        meta: Meta {
            source: "clip.wav".to_owned(),
            duration: 1.0,
            language: "en".to_owned(),
            phonotrainer_version: "0.1.0".to_owned(),
            rules_version: None,
            phone_engine: None,
            models: Models {
                asr: String::new(),
                phones: String::new(),
                alignment: String::new(),
            },
            attraction: false,
            dialogue_separation: None,
            form_scoring: None,
            phone_cleanup: PhoneCleanup::default(),
        },
        segments: vec![Segment {
            start: 0.0,
            end: 1.0,
            text: String::new(),
            f0_stats: F0Stats {
                mean: None,
                range: None,
                final_contour: Contour::Flat,
                range_st: None,
                final_slope_st: None,
                f0_floor: None,
                f0_ceiling: None,
            },
            f0_track: Vec::new(),
            emphasis_word_idx: None,
            prominence: Vec::new(),
            word_classes: Vec::new(),
            intonation_units: Vec::new(),
            rhythm: None,
            words,
        }],
        summary: Summary {
            phenomena_counts: IndexMap::new(),
            metrics: None,
        },
    }
}

fn measure(words: Vec<Word>) -> Metrics {
    compute(&analysis(words))
}

fn figure(count: u32, of: u32, pct: f64) -> Ratio {
    Ratio {
        count,
        of,
        pct: Some(pct),
    }
}

#[test]
fn losses_are_counted_per_word() {
    let m = measure(vec![
        word("does", "d ʌ z", "d ə z"),
        word("that", "ð æ t", "ð æ"),
        word("work", "w ɝ k", "w ɝ k"),
        labeled(
            word("probably", "p ɹ ɑː b ə b l i", "p ɹ ɑː b l i"),
            "pɹˈɑbəbli",
            &[],
        ),
    ]);
    assert_eq!(m.words.analyzed, 4);
    assert_eq!(m.deviate, figure(3, 4, 75.0));
    assert_eq!(m.segment_loss, figure(2, 4, 50.0));
    assert_eq!(m.syllable_loss, figure(1, 4, 25.0));
}

#[test]
fn words_nobody_heard_only_count_as_words() {
    let the = Word {
        low_confidence: true,
        ..word("the", "ð ə", "")
    };
    let m = measure(vec![the, word("dog", "d ɔ ɡ", "d ɔ ɡ")]);
    assert_eq!(m.words.total, 2);
    assert_eq!(m.words.analyzed, 1);
    assert_eq!(m.words.low_confidence, 1);
    assert_eq!(m.words.low_confidence_pct, Some(50.0));
    assert_eq!(m.function_words, figure(1, 2, 50.0));
    assert_eq!(m.segment_loss.of, 1);
}

#[test]
fn words_with_nothing_to_compare_against_carry_no_labels() {
    let percent = labeled(word("%", "", "p ɚ"), "", &[Phenomenon::Linking]);
    let nine = Word {
        no_canonical: true,
        ..word("9", "n aɪ n", "n aɪ n")
    };
    let m = measure(vec![percent, nine]);
    assert_eq!((m.words.total, m.words.no_canonical), (2, 2));
    assert_eq!(m.deviate.of, 0);
    assert!(m.labels.is_empty());
}

#[test]
fn a_guessed_dictionary_form_is_no_reference_for_syllables() {
    let guess = Word {
        oov: true,
        ..word("poopsikins", "p uː p s ɪ k ɪ n z", "p uː p s k ɪ n z")
    };
    assert_eq!(measure(vec![guess]).syllable_loss, Ratio::default());
}

#[test]
fn an_empty_analysis_has_no_percentages() {
    let m = measure(Vec::new());
    assert_eq!(m.deviate, Ratio::default());
    assert!(m.labels_per_100_words.is_empty());
    assert_eq!(m.rhythm, None);
}

#[test]
fn weak_forms_are_counted_as_heard_and_as_scored() {
    let words = vec![
        scored(word("of", "ʌ v", "ə"), 2.5, None),
        scored(word("you", "j uː", "j uː"), -3.0, None),
        scored(word("him", "h ɪ m", "ɪ m"), 0.1, Some(6.0)),
        // Already weak in the canonical.
        word("the", "ð ə", "ð ə"),
        word("dog", "d ɔ ɡ", "d ə ɡ"),
    ];
    let m = measure(words);
    assert_eq!(m.weak_forms.greedy, figure(2, 3, 66.7));
    assert_eq!(m.weak_forms.variant, Some(variant_ratio(2, 1, 0)));

    let unscored = measure(vec![word("of", "ʌ v", "ə")]);
    assert_eq!(unscored.weak_forms.variant, None);
}

#[test]
fn flapping_is_over_the_words_where_it_can_happen() {
    let m = measure(vec![
        labeled(
            word("water", "w ɔː t ɚ", "w ɔː ɾ ɚ"),
            "wˈɔtɚ",
            &[Phenomenon::Flapping],
        ),
        labeled(word("city", "s ɪ t i", "s ɪ t i"), "sˈɪti", &[]),
        labeled(
            word("atomic", "ɐ t ɑː m ɪ k", "ɐ t ɑː m ɪ k"),
            "ətˈɑmɪk",
            &[],
        ),
    ]);
    assert_eq!(m.flapping, figure(1, 2, 50.0));
}

#[test]
fn a_final_t_before_a_vowel_is_told_by_what_became_of_it() {
    let m = measure(vec![
        labeled(
            word("get", "ɡ ɛ t", "ɡ ɛ ʔ"),
            "ɡˈɛt",
            &[Phenomenon::Glottalization],
        ),
        labeled(word("it", "ɪ t", "ɪ ɾ"), "ˈɪt", &[Phenomenon::Flapping]),
        labeled(word("out", "aʊ t", "aʊ t"), "ˈaʊt", &[]),
        labeled(word("of", "ʌ v", "ə"), "ˈʌv", &[]),
        labeled(word("what", "w ʌ t", "w ʌ t̚"), "wˈʌt", &[]),
        labeled(word("is", "ɪ z", "ɪ z"), "ˈɪz", &[]),
        // The last word: there is no vowel after it.
        labeled(word("that", "ð æ t", "ð æ t"), "ðˈæt", &[]),
    ]);
    assert_eq!(
        m.final_t_prevocalic,
        FinalTOutcomes {
            released: 1,
            flap: 1,
            glottal: 1,
            unreleased: 1,
            other: 0,
            of: 4,
        }
    );
    assert_eq!(m.glottal_prevocalic, figure(1, 4, 25.0));
}

#[test]
fn labels_go_by_frequency_and_then_by_appearance() {
    use Phenomenon::{Linking, TDeletion, VowelReduction};
    let with = |labels: &[Phenomenon]| labeled(word("dog", "d ɔ ɡ", "d ɔ ɡ"), "", labels);
    let m = measure(vec![
        with(&[VowelReduction]),
        with(&[TDeletion]),
        with(&[Linking, TDeletion]),
        with(&[]),
        with(&[]),
        with(&[]),
        with(&[]),
        with(&[]),
    ]);
    let labels: Vec<_> = m.labels.into_iter().collect();
    assert_eq!(labels, [(TDeletion, 2), (VowelReduction, 1), (Linking, 1)]);
    assert_eq!(m.labels_per_100_words[&TDeletion], 25.0);
    assert_eq!(m.labels_per_100_words[&Linking], 12.5);
}

#[test]
fn documents_older_than_the_engine_name_are_told_by_their_model() {
    let engine = |phone_engine: Option<&str>, phones: &str| {
        let mut analysis = analysis(Vec::new());
        analysis.meta.phone_engine = phone_engine.map(str::to_owned);
        analysis.meta.models.phones = phones.to_owned();
        compute(&analysis).engine.unwrap()
    };
    assert_eq!(engine(None, "some/wav2vec2-espeak"), "espeak");
    assert_eq!(engine(None, "some/timit-model"), "timit61");
    assert_eq!(engine(Some("wav2vec2"), ""), "espeak");
    assert_eq!(engine(Some("timit61"), ""), "timit61");
}

#[test]
fn a_corpus_adds_up_words_instead_of_averaging_percentages() {
    let dog = || word("dog", "d ɔ ɡ", "d ɔ ɡ");
    let one = measure(vec![word("that", "ð æ t", "ð æ")]);
    let three = measure(vec![dog(), dog(), dog()]);
    let pooled = pool(&[&one, &three]).unwrap();
    assert_eq!(pooled.analyses, 2);
    assert_eq!(pooled.segment_loss, figure(1, 4, 25.0));
    assert_eq!(pooled.words.total, 4);
    assert!(pooled.labels_per_100_words.is_empty());
    assert_eq!(pool(&[]), None);
}

#[test]
fn engines_and_rules_are_not_mixed_silently() {
    let mut old = analysis(vec![word("that", "ð æ t", "ð æ")]);
    let espeak = compute(&old);
    old.meta.phone_engine = Some("timit61".to_owned());
    old.meta.rules_version = Some(3);
    let timit = compute(&old);

    let by_engine = pool_by_engine([&espeak, &timit, &espeak]);
    assert_eq!(by_engine.keys().collect::<Vec<_>>(), ["timit61", "espeak"]);
    assert_eq!(by_engine["espeak"].analyses, 2);
    assert_eq!(by_engine["espeak"].engine.as_deref(), Some("espeak"));

    let mixed = pool(&[&timit, &espeak]).unwrap();
    assert_eq!(mixed.engine, None);
    assert_eq!(mixed.rules, [None, Some(3)]);
    assert!(mixed.mixed_rules);
    assert!(!pool(&[&timit, &timit]).unwrap().mixed_rules);
}

#[test]
fn rhythm_is_weighted_by_how_much_of_it_there_is() {
    let rhythm = |npvi, n_pairs, mean_ms| Rhythm {
        npvi,
        varco: None,
        n_intervals: n_pairs + 1,
        n_pairs,
        mean_ms,
        sd_ms: 0.0,
        approximate: true,
        method: String::new(),
    };
    let pooled = pool_rhythm([&rhythm(40.0, 3, 100.0), &rhythm(80.0, 1, 200.0)]).unwrap();
    assert_eq!(pooled.npvi, 50.0);
    assert_eq!((pooled.n_pairs, pooled.n_intervals), (4, 6));
    assert_eq!(pooled.mean_ms, 133.3);
    assert_eq!(pooled.sd_ms, 47.1);
    assert_eq!(pool_rhythm([]), None);
}
