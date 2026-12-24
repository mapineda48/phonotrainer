//! Comparison with the Python application, on data exported from it.
//!
//! The data lives in `.local/` at the root of the repository, which is never committed; without
//! it these tests skip. `parity-lexicon/` was exported for this crate alone, by the scripts next
//! to it; `parity/` is the export every crate shares.

use std::{fs, path::PathBuf};

use pt_domain::{Emissions, TimedPhone};
use serde_json::Value;

use crate::{
    align::{Placement, WordToAlign, align_words},
    canonical::{Pronouncer, canonical_source, clean_word},
    ctc,
    numerals::{cardinal, expand_tokens, ordinal},
    timit::{TimitLabel, Unit, Vocabulary, merge_units},
};

/// Where an exported file or folder is; `None`, with a message, when it is absent.
fn local(name: &str) -> Option<PathBuf> {
    let found = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|root| root.join(".local").join(name))
        .find(|path| path.exists());
    if found.is_none() {
        println!("skipped: .local/{name} is absent");
    }
    found
}

fn exported(name: &str) -> Option<Vec<u8>> {
    local(name).map(|path| fs::read(path).unwrap())
}

fn json(name: &str) -> Option<Value> {
    exported(name).map(|bytes| serde_json::from_slice(&bytes).unwrap())
}

fn json_lines(name: &str) -> Option<Vec<Value>> {
    let bytes = exported(name)?;
    let lines = bytes.split(|b| *b == b'\n').filter(|line| !line.is_empty());
    Some(
        lines
            .map(|line| serde_json::from_slice(line).unwrap())
            .collect(),
    )
}

fn text(value: &Value) -> &str {
    value.as_str().unwrap()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().unwrap()
}

fn number(value: &Value) -> f64 {
    value.as_f64().unwrap()
}

fn index(value: &Value) -> usize {
    value.as_u64().unwrap() as usize
}

/// Count and show the cases that differ, then fail if there was any.
struct Tally {
    what: &'static str,
    cases: usize,
    different: usize,
}

impl Tally {
    fn new(what: &'static str) -> Self {
        Self {
            what,
            cases: 0,
            different: 0,
        }
    }

    fn check(&mut self, same: bool, describe: impl FnOnce() -> String) {
        self.cases += 1;
        if !same {
            self.different += 1;
            if self.different <= 20 {
                println!("{}: {}", self.what, describe());
            }
        }
    }

    fn finish(self) {
        println!("{}: {} of {} differ", self.what, self.different, self.cases);
        assert_eq!(self.different, 0, "{}", self.what);
    }
}

fn check_pronunciations(file: &str, what: &'static str) {
    let Some(rows) = json_lines(file) else { return };
    let pronouncer = Pronouncer::embedded().unwrap();
    let mut tally = Tally::new(what);
    for row in &rows {
        let said = pronouncer.pronounce(text(&row["source"]));
        // g2p_en leaves the apostrophes around a word among its phones.
        let expected = list(&row["arpabet"]).iter().map(text).filter(|p| *p != "'");
        let same = said.phones.iter().map(ToString::to_string).eq(expected)
            && said.ipa() == text(&row["ipa"])
            && said.out_of_vocabulary == row["oov"].as_bool().unwrap();
        tally.check(same, || {
            format!("{row} got {} {}", said.ipa(), said.out_of_vocabulary)
        });
    }
    tally.finish();
}

#[test]
fn every_dictionary_word_is_pronounced_alike() {
    check_pronunciations("parity-lexicon/dictionary.jsonl", "dictionary words");
}

#[test]
fn words_out_of_the_dictionary_are_guessed_alike() {
    check_pronunciations("parity-lexicon/guesses.jsonl", "guessed words");
}

#[test]
fn transcribed_words_are_looked_up_alike() {
    check_pronunciations("parity-lexicon/sources.jsonl", "transcribed words");
}

#[test]
fn numerals_are_said_alike() {
    let Some(rows) = json_lines("parity-lexicon/numerals.jsonl") else {
        return;
    };
    let mut tally = Tally::new("numerals");
    for row in &rows {
        let tokens: Vec<&str> = list(&row["tokens"]).iter().map(text).collect();
        let said = expand_tokens(&tokens);
        let same = said
            .iter()
            .map(Option::as_deref)
            .eq(list(&row["spoken"]).iter().map(Value::as_str));
        tally.check(same, || format!("{row} got {said:?}"));
    }
    tally.finish();

    let Some(rows) = json_lines("parity-lexicon/numbers.jsonl") else {
        return;
    };
    let mut tally = Tally::new("cardinals and ordinals");
    for row in &rows {
        let n = row["n"].as_u64().unwrap();
        let same = cardinal(n) == text(&row["cardinal"]) && ordinal(n) == text(&row["ordinal"]);
        tally.check(same, || format!("{row}"));
    }
    tally.finish();
}

/// Phones and times equal, scores within a thousandth.
fn same_phones(phones: &[TimedPhone], expected: &Value) -> bool {
    let expected = list(expected);
    phones.len() == expected.len()
        && phones.iter().zip(expected).all(|(phone, expected)| {
            phone.phone.symbol() == text(&expected["phone"])
                && phone.start == number(&expected["start"])
                && phone.end == number(&expected["end"])
                && (phone.score - number(&expected["score"])).abs() < 1.001e-3
        })
}

#[test]
fn labels_merge_into_phones_alike() {
    let Some(rows) = json("parity-lexicon/merge_units.json") else {
        return;
    };
    let mut tally = Tally::new("merged units");
    for row in list(&rows) {
        let units: Vec<Unit> = list(&row["units"])
            .iter()
            .map(|unit| Unit {
                label: TimitLabel::ALL
                    .iter()
                    .copied()
                    .find(|l| l.text() == text(&unit[0])),
                start: number(&unit[1]),
                end: number(&unit[2]),
                score: number(&unit[3]),
            })
            .collect();
        let phones = merge_units(&units);
        tally.check(same_phones(&phones, &row["phones"]), || {
            format!("{row} got {phones:?}")
        });
    }
    tally.finish();
}

/// Spans equal, scores within rounding.
fn same_spans(spans: &[ctc::Span], expected: &[Value]) -> bool {
    spans.len() == expected.len()
        && spans.iter().zip(expected).all(|(span, expected)| {
            span.column == index(&expected[0])
                && span.start == index(&expected[1])
                && span.end == index(&expected[2])
                && (span.score - number(&expected[3])).abs() < 1e-5
        })
}

#[test]
fn small_alignments_are_alike() {
    let Some(rows) = json("parity-lexicon/aligner.json") else {
        return;
    };
    let mut tallies = ["random", "tied", "quantized"].map(Tally::new);
    for row in list(&rows) {
        let labels = index(&row["labels"]);
        let scores: Vec<f32> = list(&row["log_probs"])
            .iter()
            .map(|x| number(x) as f32)
            .collect();
        let frames = scores.len() / labels;
        let emissions = Emissions::new(scores, labels, frames, 1).unwrap();
        let blank: Vec<f32> = emissions.rows().map(|row| row[0]).collect();
        let targets: Vec<usize> = list(&row["targets"]).iter().map(index).collect();
        let forced = ctc::force(&emissions, &blank, &targets);
        let same = match (&forced, row["spans"].as_array()) {
            (Ok(spans), Some(expected)) => same_spans(spans, expected),
            (Err(_), None) => true,
            _ => false,
        };
        tallies[index(&row["mode"])].check(same, || format!("{row} got {forced:?}"));
    }
    tallies.into_iter().for_each(Tally::finish);
}

fn floats(bytes: &[u8]) -> Vec<f32> {
    let (floats, rest) = bytes.as_chunks();
    assert!(rest.is_empty());
    floats.iter().copied().map(f32::from_le_bytes).collect()
}

/// A two-dimensional version 1 `.npy` file of little-endian floats: its values and its columns.
fn npy(path: PathBuf) -> (Vec<f32>, usize) {
    let bytes = fs::read(path).unwrap();
    let (header, values) =
        bytes[10..].split_at(usize::from(u16::from_le_bytes([bytes[8], bytes[9]])));
    let header = std::str::from_utf8(header).unwrap();
    let (_, shape) = header.split_once("'shape': (").unwrap();
    let (shape, _) = shape.split_once(')').unwrap();
    let (_, columns) = shape.split_once(", ").unwrap();
    (floats(values), columns.parse().unwrap())
}

/// The export names the labels of `vocab.json`; the model emits two more columns, for the
/// sentence marks its tokenizer adds.
fn vocabulary(labels: &Value, columns: usize) -> Vocabulary {
    let named = list(labels).iter().map(text);
    let labels: Vec<&str> = named.chain(["<s>", "</s>"]).take(columns).collect();
    assert_eq!(labels.len(), columns);
    Vocabulary::new(&labels).unwrap()
}

/// Align `words` as the application does and compare with what it wrote. Also tells whether it
/// fell back to spreading them.
fn aligned_alike(
    vocabulary: &Vocabulary,
    pronouncer: &Pronouncer,
    (emissions, offset): (&Emissions, f64),
    words: &Value,
    expected: &Value,
) -> (bool, bool) {
    let (words, expected) = (list(words), list(expected));
    let said: Vec<_> = words
        .iter()
        .map(|word| {
            let spoken = word.get("canonical_text").and_then(Value::as_str);
            pronouncer.pronounce(&canonical_source(text(&word["word"]), spoken))
        })
        .collect();
    let to_align: Vec<_> = std::iter::zip(words, &said)
        .map(|(word, said)| WordToAlign {
            phones: &said.phones,
            start: number(&word["start"]),
            end: number(&word["end"]),
        })
        .collect();
    let aligned = align_words(vocabulary, emissions, &to_align, offset).unwrap();
    let fallback = expected.iter().any(|word| word["fallback"] == true);
    let same = fallback == (aligned.placement != Placement::Forced)
        && aligned.words.len() == expected.len()
        && std::iter::zip(&aligned.words, expected)
            .all(|(phones, expected)| same_phones(phones, &expected["phones"]));
    (same, fallback)
}

#[test]
fn recordings_are_decoded_and_aligned_alike() {
    let (Some(data), Some(blob)) = (
        json("parity-lexicon/ctc.json"),
        exported("parity-lexicon/emissions.f32"),
    ) else {
        return;
    };
    let scores = floats(&blob);
    let columns = list(&data["labels"]).len();
    let vocabulary = vocabulary(&data["labels"], columns);
    let pronouncer = Pronouncer::embedded().unwrap();
    let mut greedy = Tally::new("recordings decoded");
    let mut forced = Tally::new("segments forced");
    let mut uniform = Tally::new("segments spread");
    let mut spans = Tally::new("raw spans");
    for clip in list(&data["clips"]) {
        let (first, frames) = (index(&clip["offset"]), index(&clip["frames"]));
        let scores = scores[first..first + frames * columns].to_vec();
        let samples = index(&clip["samples"]);
        let emissions = Emissions::new(scores, columns, samples, 16_000).unwrap();
        let offset = number(&clip["t_offset"]);
        let heard = vocabulary.decode(&emissions, offset).unwrap();
        greedy.check(same_phones(&heard, &clip["greedy"]), || {
            clip["id"].to_string()
        });

        for (k, case) in list(&clip["alignments"]).iter().enumerate() {
            let describe = || format!("{} case {k}", clip["id"]);
            let audio = (&emissions, offset);
            let (same, fallback) = aligned_alike(
                &vocabulary,
                &pronouncer,
                audio,
                &case["words"],
                &case["aligned"],
            );
            let tally = if fallback { &mut uniform } else { &mut forced };
            tally.check(same, describe);

            if let Some(expected) = case["spans"].as_array() {
                let targets: Vec<usize> = list(&case["words"])
                    .iter()
                    .flat_map(|w| vocabulary.spell(&pronouncer.pronounce(text(&w["word"])).phones))
                    .collect();
                let blank = vocabulary.blank_or_silence(&emissions);
                let got = ctc::force(&emissions, &blank, &targets).unwrap();
                spans.check(same_spans(&got, expected), describe);
            }
        }
    }
    for tally in [greedy, forced, uniform, spans] {
        tally.finish();
    }
}

#[test]
fn the_shared_tables_are_reproduced() {
    let pronouncer = Pronouncer::embedded().unwrap();
    if let Some(rows) = json("parity/tables/dict_pronunciation.json") {
        let mut tally = Tally::new("shared pronunciations");
        for row in list(&rows) {
            let said = pronouncer.pronounce(text(&row["word"]));
            let arpabet = list(&row["arpabet"]).iter().map(text).filter(|p| *p != "'");
            let same = said.phones.iter().map(ToString::to_string).eq(arpabet)
                && said.ipa() == text(&row["ipa"])
                && said.out_of_vocabulary == row["oov"].as_bool().unwrap()
                && clean_word(text(&row["word"])) == text(&row["clean_word"]);
            tally.check(same, || format!("{row} got {}", said.ipa()));
        }
        tally.finish();
    }
    if let Some(rows) = json("parity/tables/numerals.json") {
        let mut tally = Tally::new("shared numerals");
        for row in list(&rows) {
            let tokens: Vec<&str> = list(&row["tokens"]).iter().map(text).collect();
            // Python also reads the digits of other scripts. No transcript in English has them.
            if tokens
                .iter()
                .any(|t| t.contains(|c: char| c.is_numeric() && !c.is_ascii()))
            {
                continue;
            }
            // it fails on a few odd tokens, and there is nothing to compare with
            if row["result"].is_null() {
                continue;
            }
            let said = expand_tokens(&tokens);
            let expected = list(&row["result"]).iter().map(Value::as_str);
            let same = said.iter().map(Option::as_deref).eq(expected);
            tally.check(same, || format!("{row} got {said:?}"));
        }
        tally.finish();
    }
}

#[test]
fn the_shared_segments_are_decoded_and_aligned_alike() {
    let Some(labels) = json("parity/pipeline/vocabulary.json") else {
        return;
    };
    let labels = &labels["labels"];
    let pronouncer = Pronouncer::embedded().unwrap();

    if let Some(cases) = json("parity/tables/align_words.json") {
        let folder = local("parity/tables").unwrap();
        let mut tally = Tally::new("shared alignment cases");
        for case in list(&cases) {
            let (scores, columns) = npy(folder.join(text(&case["log_probs"])));
            let vocabulary = vocabulary(labels, columns);
            let samples = index(&case["samples"]);
            let emissions = Emissions::new(scores, columns, samples, 16_000).unwrap();
            let offset = number(&case["t_offset"]);
            let audio = (&emissions, offset);
            let (same, _) = aligned_alike(
                &vocabulary,
                &pronouncer,
                audio,
                &case["words"],
                &case["result"],
            );
            let heard = vocabulary.decode(&emissions, offset).unwrap();
            let greedy = &case["greedy_phones"];
            tally.check(
                same && (greedy.is_null() || same_phones(&heard, greedy)),
                || case["name"].to_string(),
            );
        }
        tally.finish();
    }

    let mut greedy = Tally::new("shared segments decoded");
    let mut aligned = Tally::new("shared segments aligned");
    let folders = |path: PathBuf| {
        fs::read_dir(path)
            .into_iter()
            .flatten()
            .map(|e| e.unwrap().path())
    };
    let recordings = folders(local("parity/pipeline").unwrap()).flat_map(folders);
    for recording in recordings {
        // Either file is absent while the export of the recording is unfinished.
        let read = |path: PathBuf| -> Option<Value> {
            Some(serde_json::from_slice(&fs::read(path).ok()?).unwrap())
        };
        let Some(spoken) = read(recording.join("segments_spoken.json")) else {
            continue;
        };
        for folder in folders(recording.join("segments")) {
            let Some(stages) = read(folder.join("stages.json")) else {
                continue;
            };
            let (scores, columns) = npy(folder.join("log_probs.npy"));
            let vocabulary = vocabulary(labels, columns);
            let samples = index(&stages["i1"]) - index(&stages["i0"]);
            let emissions = Emissions::new(scores, columns, samples, 16_000).unwrap();
            let offset = number(&stages["t0"]);
            let heard = vocabulary.decode(&emissions, offset).unwrap();
            let describe = || folder.display().to_string();
            greedy.check(same_phones(&heard, &stages["greedy_phones"]), describe);
            let words = &spoken[index(&stages["index"])]["words"];
            let audio = (&emissions, offset);
            let expected = &stages["canonical_words"];
            let (same, _) = aligned_alike(&vocabulary, &pronouncer, audio, words, expected);
            aligned.check(same, describe);
        }
    }
    greedy.finish();
    aligned.finish();
}
