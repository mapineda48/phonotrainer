//! `review.json`. Whatever is in it stays: a verdict is only ever replaced by another one on the
//! same word of the same analysis.

use std::{
    collections::BTreeMap,
    fs, io,
    sync::{Mutex, PoisonError},
};

use pt_domain::Analysis;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    Agreement, DEFAULT_SAMPLE, DEFAULT_SEED, MAX_SAMPLE, Review, ReviewError, ReviewItem,
    ReviewRequest, sample::drawn,
};
use crate::store::{AnalysisFolder, StoreError};

#[derive(Deserialize)]
struct Stored {
    #[serde(default = "default_seed")]
    seed: i64,
    /// The previous application did not write it.
    n: Option<u32>,
    /// As they are, because not all of them may be readable: the oldest reviews had other
    /// verdicts.
    items: Vec<Value>,
}

const fn default_seed() -> i64 {
    DEFAULT_SEED
}

#[derive(Serialize)]
struct Written<'a> {
    #[serde(flatten)]
    agreement: Agreement,
    items: Vec<&'a Value>,
}

/// The review of an analysis, empty when there is none.
pub fn read(folder: &AnalysisFolder) -> Result<Review, ReviewError> {
    let analysis = folder.read()?;
    Ok(match stored(folder)? {
        Some(stored) => {
            let (verdicts, outdated) = current(stored.items, &analysis);
            let sample = (stored.seed, stored.n);
            review(&analysis, verdicts, outdated.len(), sample)
        }
        None => review(&analysis, Verdicts::new(), 0, (DEFAULT_SEED, None)),
    })
}

/// Adds verdicts to the review of an analysis. One on a word that already had one replaces it.
pub fn save(folder: &AnalysisFolder, request: &ReviewRequest) -> Result<Review, ReviewError> {
    // Two that read the same file would each write it without the verdicts of the other.
    static SAVING: Mutex<()> = Mutex::new(());
    let _saving = SAVING.lock().unwrap_or_else(PoisonError::into_inner);

    let analysis = folder.read()?;
    let items = stored(folder)?.map(|stored| stored.items);
    let (mut verdicts, outdated) = current(items.unwrap_or_default(), &analysis);
    for given in &request.verdicts {
        let place = (given.segment, given.word_idx);
        let segment = analysis.segments.get(given.segment);
        let word = segment.and_then(|segment| segment.words.get(given.word_idx));
        let word = word.ok_or(ReviewError::NoSuchWord {
            segment: given.segment,
            word_idx: given.word_idx,
        })?;
        verdicts.insert(place, ReviewItem::new(given, word));
    }
    let n = request.n.clamp(1, MAX_SAMPLE);
    let review = review(&analysis, verdicts, outdated.len(), (request.seed, Some(n)));
    write(folder, &review, &outdated)?;
    Ok(review)
}

/// By the place of their word.
type Verdicts = BTreeMap<(usize, usize), ReviewItem>;

/// The verdicts on what the analysis says, and the rest.
fn current(items: Vec<Value>, analysis: &Analysis) -> (Verdicts, Vec<Value>) {
    let mut verdicts = Verdicts::new();
    let mut outdated = Vec::new();
    for item in items {
        let known = ReviewItem::deserialize(&item).ok().filter(|known| {
            let segment = analysis.segments.get(known.segment);
            let word = segment.and_then(|segment| segment.words.get(known.word_idx));
            word.is_some_and(|word| known.is_about(word))
        });
        match known {
            // The last one, if the analysis was made again and then once more as it was.
            Some(known) => drop(verdicts.insert((known.segment, known.word_idx), known)),
            None => outdated.push(item),
        }
    }
    (verdicts, outdated)
}

fn review(
    analysis: &Analysis,
    verdicts: Verdicts,
    outdated: usize,
    (seed, n): (i64, Option<u32>),
) -> Review {
    let n = n.unwrap_or_else(|| size_of_sample(analysis, seed, &verdicts));
    let items: Vec<_> = verdicts.into_values().collect();
    Review {
        agreement: Agreement::of(&items, seed, n),
        outdated: u32::try_from(outdated).unwrap_or(u32::MAX),
        items,
    }
}

/// The smallest sample that has every word with a verdict. Fewer than the person asked for if
/// they did not get to the last ones, and enough for none to be missing.
fn size_of_sample(analysis: &Analysis, seed: i64, verdicts: &Verdicts) -> u32 {
    let drawn = drawn(analysis, seed);
    let last = drawn.iter().rposition(|place| verdicts.contains_key(place));
    last.map_or(DEFAULT_SAMPLE, |last| {
        u32::try_from(last + 1).map_or(MAX_SAMPLE, |n| n.min(MAX_SAMPLE))
    })
}

fn stored(folder: &AnalysisFolder) -> Result<Option<Stored>, ReviewError> {
    let path = folder.review();
    match fs::read(&path) {
        Ok(json) => serde_json::from_slice(&json)
            .map(Some)
            .map_err(|source| ReviewError::NotAReview { path, source }),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(source) => Err(StoreError::Read { path, source }.into()),
    }
}

/// The outdated ones go first: if the document says again what they are about, the later verdict
/// on the same word is the one that counts.
fn write(folder: &AnalysisFolder, review: &Review, outdated: &[Value]) -> Result<(), ReviewError> {
    let write = || -> io::Result<()> {
        let counted = review.items.iter().map(serde_json::to_value);
        let counted: Vec<Value> = counted.collect::<Result<_, _>>()?;
        folder.write_review(&Written {
            agreement: review.agreement,
            items: outdated.iter().chain(&counted).collect(),
        })
    };
    let path = folder.review();
    write().map_err(|source| StoreError::Write { path, source }.into())
}
