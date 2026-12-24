//! A made-up analysis to index, review and measure.

use pt_domain::{Analysis, analysis::Word, job::JobId, num::round_ms};
use serde_json::{Value, json};

/// Any number gives a different job, in order.
pub(crate) fn job(number: u16) -> JobId {
    format!("20261224-120000-{number:04x}").parse().unwrap()
}

/// Phones are separated by spaces, 60 ms each.
pub(crate) fn word(text: &str, start: f64, canonical: &str, realized: &str) -> Word {
    let aligned = |phones: &str| -> Vec<Value> {
        let times = (0..).map(|i| start + 0.06 * f64::from(i));
        let phones = phones.split_whitespace().zip(times);
        phones
            .map(|(p, t)| json!([p, round_ms(t), round_ms(t + 0.05)]))
            .collect()
    };
    let phones = canonical
        .split_whitespace()
        .count()
        .max(realized.split_whitespace().count());
    let joined = |phones: &str| phones.replace(' ', "");
    serde_json::from_value(json!({
        "word": text,
        "start": start,
        "end": round_ms(start + 0.06 * phones as f64),
        "canonical_ipa": joined(canonical),
        "canonical_aligned": aligned(canonical),
        "realized_ipa": joined(realized),
        "realized_aligned": aligned(realized),
        "diff_cost": 0.0,
        "dict_ipa": joined(canonical),
        "phenomena": [],
    }))
    .unwrap()
}

/// "does that work", "wanna go": five words, three of them labeled, by the espeak engine.
pub(crate) fn analysis(source: &str) -> Analysis {
    let labeled = |mut word: Word, label: &str| {
        word.phenomena = serde_json::from_value(json!([label])).unwrap();
        word
    };
    let mut that = labeled(word("that", 0.4, "ð æ t", "ð æ"), "t_deletion");
    that.diff_cost = 0.8;
    let mut wanna = labeled(word("wanna", 2.0, "w ɑ n ə", "w ɑ n ə"), "contraction_lex");
    wanna.lexical_form = Some("want to".into());
    wanna.attracted_count = 1;
    let mut go = word("go", 2.6, "ɡ oʊ", "ɡ oʊ");
    go.low_confidence = true;
    let segment = |start: f64, end: f64, text: &str, words: Vec<Word>| {
        json!({
            "start": start, "end": end, "text": text,
            "f0_stats": {"mean": null, "range": null, "final_contour": "flat"},
            "f0_track": [], "emphasis_word_idx": null, "words": words,
        })
    };
    let does = labeled(word("does", 0.0, "d ʌ z", "d ə z"), "vowel_reduction");
    let first = vec![does, that, word("work", 0.8, "w ɝ k", "w ɝ k")];
    serde_json::from_value(json!({
        "meta": {
            "source": source, "duration": 3.0, "language": "en",
            "phonotrainer_version": "0.1.0", "attraction": true,
            "models": {
                "asr": "faster-whisper small (int8)",
                "phones": "facebook/wav2vec2-lv-60-espeak-cv-ft",
                "alignment": "torchaudio forced_align",
            },
        },
        "segments": [
            segment(0.0, 1.2, "does that work", first),
            segment(2.0, 3.0, "wanna go", vec![wanna, go]),
        ],
        "summary": {"phenomena_counts": {}},
    }))
    .unwrap()
}
