//! The CMU Pronouncing Dictionary, read in place.
//!
//! The embedded file is searched as it is: nothing is unpacked or indexed, so opening it costs
//! nothing and a lookup allocates nothing. `assets/build.py` writes it:
//!
//! ```text
//! "ptdict01"  u32 words  u32 offset of each block  blocks
//! block:  16 words in ascending order
//! word:   1 byte   bits 0–4 letters shared with the word before (0 for the first of a block)
//!                  bits 5–7 pronunciations, less one
//!         letters  the ones not shared; bit 7 marks the last
//!         phones   per pronunciation, one byte each; bit 7 marks the last
//! ```
//!
//! Integers are little-endian. Phones are numbered as in [`crate::arpabet`].

use std::cmp::Ordering;

use crate::{BadAsset, arpabet::ArpabetPhone};

const MAGIC: &[u8] = b"ptdict01";
const WORDS_PER_BLOCK: usize = 16;
const LAST: u8 = 0x80;
const SHARED: u8 = 0x1f;

#[derive(Clone, Copy, Debug)]
pub struct Dictionary {
    words: usize,
    offsets: &'static [u8],
    blocks: &'static [u8],
}

/// What the dictionary says of one word.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    pronunciations: usize,
    phones: Bytes,
}

impl Dictionary {
    /// CMUdict 0.7a as NLTK distributes it, less the keys that hold anything other than letters
    /// and apostrophes: no word is looked up under those.
    pub fn embedded() -> Result<Self, BadAsset> {
        Self::from_bytes(include_bytes!("../assets/cmudict.bin"))
    }

    pub fn from_bytes(data: &'static [u8]) -> Result<Self, BadAsset> {
        let parse = || {
            let (words, rest) = data.strip_prefix(MAGIC)?.split_first_chunk::<4>()?;
            let words = usize::try_from(u32::from_le_bytes(*words)).ok()?;
            let (offsets, blocks) = rest.split_at_checked(words.div_ceil(WORDS_PER_BLOCK) * 4)?;
            Some(Self {
                words,
                offsets,
                blocks,
            })
        };
        parse().ok_or(BadAsset("pronouncing dictionary"))
    }

    /// Number of words.
    pub fn len(&self) -> usize {
        self.words
    }

    pub fn is_empty(&self) -> bool {
        self.words == 0
    }

    /// `word` in lowercase letters and apostrophes.
    pub fn get(&self, word: &str) -> Option<Entry> {
        let word = word.as_bytes();
        let mut block = self.block_of(word)?;
        // How much of `word` the entry before this one spells.
        let mut matched = 0;
        for _ in 0..WORDS_PER_BLOCK {
            let (shared, letters, entry) = block.entry()?;
            // An entry that repeats more than that parts from `word` where the last one did.
            if shared > matched {
                continue;
            }
            let rest = word.get(shared..)?;
            match compare(letters, rest) {
                Ordering::Less => {
                    let same = letters
                        .iter()
                        .zip(rest)
                        .take_while(|(a, b)| **a & !LAST == **b);
                    matched = shared + same.count();
                }
                Ordering::Equal => return Some(entry),
                Ordering::Greater => return None,
            }
        }
        None
    }

    /// The only block that can hold `word`: the last whose first word is not after it.
    fn block_of(&self, word: &[u8]) -> Option<Bytes> {
        let (mut low, mut high) = (0, self.offsets.len() / 4);
        while low < high {
            let middle = low + (high - low) / 2;
            let (_, first, _) = self.block(middle)?.entry()?;
            if compare(first, word).is_gt() {
                high = middle;
            } else {
                low = middle + 1;
            }
        }
        self.block(low.checked_sub(1)?)
    }

    fn block(&self, index: usize) -> Option<Bytes> {
        let (offset, _) = self.offsets.get(index * 4..)?.split_first_chunk::<4>()?;
        let offset = usize::try_from(u32::from_le_bytes(*offset)).ok()?;
        self.blocks.get(offset..).map(Bytes)
    }
}

/// Compare the letters of an entry, whose last one is marked, with plain ones.
fn compare(letters: &[u8], word: &[u8]) -> Ordering {
    letters
        .iter()
        .map(|letter| letter & !LAST)
        .cmp(word.iter().copied())
}

impl Entry {
    /// Every pronunciation, the most usual first. There is always at least one.
    pub fn pronunciations(
        self,
    ) -> impl Iterator<Item = impl Iterator<Item = ArpabetPhone> + Clone> {
        let mut phones = self.phones;
        (0..self.pronunciations)
            .map_while(move |_| phones.run())
            .map(|run| {
                run.iter()
                    .filter_map(|code| ArpabetPhone::from_code(usize::from(code & !LAST)))
            })
    }
}

/// The bytes still to read.
#[derive(Clone, Copy, Debug)]
struct Bytes(&'static [u8]);

impl Bytes {
    /// Up to and including the next marked byte.
    fn run(&mut self) -> Option<&'static [u8]> {
        let last = self.0.iter().position(|byte| byte & LAST != 0)?;
        let (run, rest) = self.0.split_at_checked(last + 1)?;
        self.0 = rest;
        Some(run)
    }

    /// One word: how many letters it shares with the one before, the others, and its phones.
    fn entry(&mut self) -> Option<(usize, &'static [u8], Entry)> {
        let (head, rest) = self.0.split_first()?;
        self.0 = rest;
        let letters = self.run()?;
        let entry = Entry {
            pronunciations: usize::from(head >> 5) + 1,
            phones: *self,
        };
        for _ in 0..entry.pronunciations {
            self.run()?;
        }
        Some((usize::from(head & SHARED), letters, entry))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(word: &str) -> Vec<String> {
        let dictionary = Dictionary::embedded().unwrap();
        let Some(entry) = dictionary.get(word) else {
            return Vec::new();
        };
        entry
            .pronunciations()
            .map(|phones| phones.map(|p| p.to_string()).collect::<Vec<_>>().join(" "))
            .collect()
    }

    #[test]
    fn a_word_gives_its_pronunciations_in_order() {
        assert_eq!(all("better"), ["B EH1 T ER0"]);
        assert_eq!(all("a"), ["AH0", "EY1"]);
        assert_eq!(all("fire"), ["F AY1 ER0", "F AY1 R"]);
    }

    #[test]
    fn a_word_that_is_not_there_gives_nothing() {
        for word in ["", "'", "aaaa", "bettez", "betterr", "zzzz", "Better", "ñ"] {
            assert!(all(word).is_empty(), "{word:?}");
        }
    }

    /// Walk the whole file: every word is in order, is found by a lookup, and spells real phones.
    #[test]
    fn the_embedded_file_is_whole() {
        let dictionary = Dictionary::embedded().unwrap();
        let mut bytes = Bytes(dictionary.blocks);
        let (mut words, mut previous) = (0, Vec::new());
        while let Some((shared, letters, entry)) = bytes.entry() {
            assert!(shared == 0 || words % WORDS_PER_BLOCK != 0);
            let mut word = previous[..shared].to_vec();
            word.extend(letters.iter().map(|letter| letter & !LAST));
            assert!(word > previous);
            let found = dictionary.get(std::str::from_utf8(&word).unwrap()).unwrap();
            assert_eq!(found.phones.0.as_ptr(), entry.phones.0.as_ptr());
            for phones in entry.pronunciations() {
                assert!(phones.count() > 0);
            }
            previous = word;
            words += 1;
        }
        assert!(bytes.0.is_empty());
        assert_eq!(words, dictionary.len());
        assert_eq!(words, 122_787);
    }

    #[test]
    fn a_file_of_another_kind_is_refused() {
        for data in [
            &b""[..],
            b"ptdict01",
            b"ptg2p001\x01\0\0\0",
            b"ptdict01\xff\0\0\0ab",
        ] {
            assert!(Dictionary::from_bytes(data).is_err());
        }
    }
}
