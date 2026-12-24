//! Pronunciations for words the dictionary lacks, predicted from their spelling.
//!
//! The inference half of g2p_en 2.1.0: a character-level encoder and decoder, one GRU layer each,
//! with its published weights. The weights stay in single precision because the figures decide
//! by a hair: in half precision one unknown word in 400 came out different.

use crate::{BadAsset, arpabet::ArpabetPhone, dictionary::Dictionary};

const MAGIC: &[u8] = b"ptg2p001";

/// Width of the embeddings and of the hidden state.
const WIDTH: usize = 256;
/// Reset gate, update gate and candidate state, stacked in this order.
const GATES: usize = 3;

/// `<pad>`, `<unk>`, `</s>` and the alphabet.
const GRAPHEMES: usize = 29;
const UNKNOWN_GRAPHEME: usize = 1;
const END_OF_WORD: usize = 2;
const LETTER_A: usize = 3;

/// `<pad>`, `<unk>`, `<s>`, `</s>` and the 70 phones.
const OUTPUTS: usize = 74;
const START: usize = 2;
const END: usize = 3;
const FIRST_PHONE: usize = 4;

const MAX_PHONES: usize = 20;

/// `word|mask|reading 1|reading 2`; see [`homograph`].
const HOMOGRAPHS: &str = include_str!("../assets/homographs.txt");
/// The tokenizer of g2p_en shortens any longer run of apostrophes to this many.
const MAX_QUOTES: usize = 3;

#[derive(Debug)]
pub struct SpellingModel {
    encoder_inputs: Vec<Row>,
    encoder: Gru,
    decoder_inputs: Vec<Row>,
    decoder: Gru,
    output: Vec<Row>,
    output_bias: Vec<f32>,
}

impl SpellingModel {
    pub fn embedded() -> Result<Self, BadAsset> {
        Self::from_bytes(include_bytes!("../assets/g2p.bin"))
    }

    pub fn from_bytes(data: &[u8]) -> Result<Self, BadAsset> {
        let parse = || {
            let mut weights = Weights(data.strip_prefix(MAGIC)?);
            let model = Self {
                encoder_inputs: weights.matrix(GRAPHEMES)?,
                encoder: weights.gru()?,
                decoder_inputs: weights.matrix(OUTPUTS)?,
                decoder: weights.gru()?,
                output: weights.matrix(OUTPUTS)?,
                output_bias: weights.vector(OUTPUTS)?,
            };
            weights.0.is_empty().then_some(model)
        };
        parse().ok_or(BadAsset("spelling model"))
    }

    /// What g2p_en answers for a word (lowercase letters and apostrophes) that `dictionary` lacks.
    ///
    /// Of everything g2p_en does before predicting, only this much can happen to such a word. Its
    /// steps for digits, accents, abbreviations and punctuation never apply, because nothing but
    /// letters and apostrophes gets this far. Its tokenizer splits off the apostrophes around the
    /// word ('hello' → ' hello '), and what is left may be a homograph or a dictionary word after
    /// all. g2p_en also returns those apostrophes among the phones, where nothing reads them; here
    /// they are left out.
    pub fn guess(&self, word: &str, dictionary: &Dictionary) -> Vec<ArpabetPhone> {
        let opened = word.trim_start_matches('\'');
        let core = opened.trim_end_matches('\'');
        if core.is_empty() {
            return Vec::new();
        }
        let before = (word.len() - opened.len()).min(MAX_QUOTES);
        let after = (opened.len() - core.len()).min(MAX_QUOTES);
        let core = shorten_quotes(core);
        if let Some(phones) = homograph(&core, before, after) {
            return phones;
        }
        match dictionary
            .get(&core)
            .and_then(|entry| entry.pronunciations().next())
        {
            Some(phones) => phones.collect(),
            None => self.predict(&core),
        }
    }

    fn predict(&self, word: &str) -> Vec<ArpabetPhone> {
        let mut hidden = [0.0; WIDTH];
        for letter in word.bytes() {
            let grapheme = match letter {
                b'a'..=b'z' => LETTER_A + usize::from(letter - b'a'),
                _ => UNKNOWN_GRAPHEME,
            };
            hidden = self.encoder.step(&self.encoder_inputs[grapheme], &hidden);
        }
        hidden = self
            .encoder
            .step(&self.encoder_inputs[END_OF_WORD], &hidden);

        let mut phones = Vec::new();
        let mut last = START;
        for _ in 0..MAX_PHONES {
            hidden = self.decoder.step(&self.decoder_inputs[last], &hidden);
            let scores = product(&self.output, &hidden, &self.output_bias);
            last = argmax(&scores);
            if last == END {
                break;
            }
            // The other control symbols are not phones either, but the word goes on after them.
            phones.extend(
                last.checked_sub(FIRST_PHONE)
                    .and_then(ArpabetPhone::from_code),
            );
        }
        phones
    }
}

/// Runs of more than three apostrophes become three.
fn shorten_quotes(word: &str) -> String {
    let mut run = 0;
    word.chars()
        .filter(|&c| {
            run = if c == '\'' { run + 1 } else { 0 };
            run <= MAX_QUOTES
        })
        .collect()
}

/// The reading g2p_en picks for a word spelled like another ("record").
///
/// It asks NLTK's part-of-speech tagger, which here never sees more than the word and the
/// apostrophes around it. Its answers for those few cases are tabulated: bit
/// `4 * before + after` of the mask tells whether the first reading applies.
fn homograph(word: &str, before: usize, after: usize) -> Option<Vec<ArpabetPhone>> {
    let line = HOMOGRAPHS
        .lines()
        .find_map(|line| line.strip_prefix(word)?.strip_prefix('|'))?;
    let (mask, readings) = line.split_once('|')?;
    let (first, second) = readings.split_once('|')?;
    let mask = u16::from_str_radix(mask, 16).ok()?;
    let reading = if mask >> (4 * before + after) & 1 == 1 {
        first
    } else {
        second
    };
    reading.split(' ').map(|phone| phone.parse().ok()).collect()
}

fn argmax(values: &[f32]) -> usize {
    let mut best = 0;
    for (k, value) in values.iter().enumerate() {
        if *value > values[best] {
            best = k;
        }
    }
    best
}

type Row = [f32; WIDTH];

#[derive(Debug)]
struct Gru {
    input: Vec<Row>,
    hidden: Vec<Row>,
    input_bias: Vec<f32>,
    hidden_bias: Vec<f32>,
}

impl Gru {
    fn step(&self, input: &Row, hidden: &Row) -> Row {
        let from_input = product(&self.input, input, &self.input_bias);
        let from_hidden = product(&self.hidden, hidden, &self.hidden_bias);
        let sigmoid = |k: usize| 1.0 / (1.0 + (-(from_input[k] + from_hidden[k])).exp());
        std::array::from_fn(|k| {
            let reset = sigmoid(k);
            let update = sigmoid(WIDTH + k);
            let candidate = 2 * WIDTH + k;
            let new = (from_input[candidate] + reset * from_hidden[candidate]).tanh();
            (1.0 - update) * new + update * hidden[k]
        })
    }
}

/// `matrix · vector + bias`.
fn product(matrix: &[Row], vector: &Row, bias: &[f32]) -> Vec<f32> {
    std::iter::zip(matrix, bias)
        .map(|(row, bias)| dot(row, vector) + bias)
        .collect()
}

/// Summed in lanes, which the compiler turns into vector instructions.
fn dot(a: &Row, b: &Row) -> f32 {
    const LANES: usize = 16;
    let mut sums = [0.0; LANES];
    for (a, b) in std::iter::zip(a.as_chunks::<LANES>().0, b.as_chunks::<LANES>().0) {
        for ((sum, a), b) in sums.iter_mut().zip(a).zip(b) {
            *sum += a * b;
        }
    }
    sums.iter().sum()
}

/// The little-endian floats still to read.
struct Weights<'a>(&'a [u8]);

impl Weights<'_> {
    fn vector(&mut self, len: usize) -> Option<Vec<f32>> {
        let (bytes, rest) = self.0.split_at_checked(len * size_of::<f32>())?;
        self.0 = rest;
        let (floats, _) = bytes.as_chunks();
        Some(floats.iter().copied().map(f32::from_le_bytes).collect())
    }

    fn matrix(&mut self, rows: usize) -> Option<Vec<Row>> {
        let values = self.vector(rows * WIDTH)?;
        Some(values.as_chunks().0.to_vec())
    }

    fn gru(&mut self) -> Option<Gru> {
        Some(Gru {
            input: self.matrix(GATES * WIDTH)?,
            hidden: self.matrix(GATES * WIDTH)?,
            input_bias: self.vector(GATES * WIDTH)?,
            hidden_bias: self.vector(GATES * WIDTH)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guess(word: &str) -> String {
        let model = SpellingModel::embedded().unwrap();
        let phones = model.guess(word, &Dictionary::embedded().unwrap());
        phones
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn an_unknown_word_is_spelled_out() {
        // the example of g2p_en's own documentation
        assert_eq!(guess("activationist"), "AE2 K T IH0 V EY1 SH AH0 N IH0 S T");
    }

    #[test]
    fn quotes_around_a_word_do_not_hide_it() {
        assert_eq!(guess("'hello'"), "HH AH0 L OW1");
        assert_eq!(guess("''''"), "");
    }

    #[test]
    fn a_quoted_homograph_takes_the_reading_of_its_list() {
        assert_eq!(guess("'record'"), "R EH1 K ER0 D");
    }

    #[test]
    fn every_homograph_has_two_readings() {
        for line in HOMOGRAPHS.lines() {
            let word = line.split('|').next().unwrap();
            assert!(homograph(word, 0, 0).is_some(), "{line}");
            assert_eq!(line.matches('|').count(), 3, "{line}");
        }
    }

    #[test]
    fn long_runs_of_apostrophes_are_shortened() {
        assert_eq!(shorten_quotes("a''''b'c"), "a'''b'c");
    }

    #[test]
    fn a_truncated_model_is_refused() {
        let whole = include_bytes!("../assets/g2p.bin");
        assert!(SpellingModel::from_bytes(&whole[..whole.len() - 4]).is_err());
        assert!(SpellingModel::from_bytes(b"ptdict01").is_err());
    }
}
