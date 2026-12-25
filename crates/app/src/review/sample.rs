use pt_domain::{Analysis, analysis::Word};
use rand_mt::Mt;

use super::{MAX_SAMPLE, ReviewSample, SampleItem};

/// Draws `n` words, those the analysis was least sure about with more chances. The same seed
/// always gives the same words, and a larger `n` adds to them.
pub fn sample(analysis: &Analysis, n: u32, seed: i64) -> ReviewSample {
    let n = n.clamp(1, MAX_SAMPLE);
    let mut chosen = drawn(analysis, seed);
    chosen.truncate(n as usize);
    chosen.sort_unstable();
    let items = chosen.into_iter().filter_map(|(segment, word_idx)| {
        let phrase = analysis.segments.get(segment)?;
        Some(SampleItem {
            segment,
            word_idx,
            word: phrase.words.get(word_idx)?.clone(),
            segment_text: phrase.text.clone(),
            segment_start: phrase.start,
            segment_end: phrase.end,
        })
    });
    ReviewSample {
        seed,
        n,
        items: items.collect(),
    }
}

/// The place of every word, in the order in which they are drawn: a weighted sample without
/// replacement (Efraimidis and Spirakis, 2006) is the first few.
pub(super) fn drawn(analysis: &Analysis, seed: i64) -> Vec<(usize, usize)> {
    let mut random = Random::new(seed);
    let words = analysis
        .segments
        .iter()
        .enumerate()
        .flat_map(|(s, segment)| {
            let words = segment.words.iter().enumerate();
            words.map(move |(w, word)| ((s, w), word))
        });
    let mut keyed: Vec<_> = words
        .map(|(place, word)| (random.next().powf(1.0 / weight(word)), place))
        .collect();
    keyed.sort_by(|(a, _), (b, _)| b.total_cmp(a));
    keyed.into_iter().map(|(_, place)| place).collect()
}

/// More for the words the pipeline had a hand in, or that diverge a lot.
fn weight(word: &Word) -> f64 {
    let mut weight = 1.0;
    if word.attracted_count > 0 {
        weight += 3.0;
    }
    if word.low_confidence {
        weight += 3.0;
    }
    weight + 2.0 * word.diff_cost.min(1.5)
}

/// The generator of Python's `random.Random(seed)`: a review of the previous application is
/// reopened with its seed and has to find its words.
struct Random(Mt);

impl Random {
    fn new(seed: i64) -> Self {
        // It takes the size of the number in 32-bit words, without the empty ones.
        let size = seed.unsigned_abs();
        let (low, high) = (size as u32, (size >> 32) as u32);
        let key = [low, high];
        let used = if high == 0 { &key[..1] } else { &key[..] };
        Self(Mt::new_with_key(used.iter().copied()))
    }

    /// From 0 to 1, with the 53 bits that fit in the number.
    fn next(&mut self) -> f64 {
        let high = f64::from(self.0.next_u32() >> 5);
        let low = f64::from(self.0.next_u32() >> 6);
        (high * 67_108_864.0 + low) / 9_007_199_254_740_992.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `random.Random(seed)`, the first two numbers.
    #[test]
    fn the_numbers_are_those_of_python() {
        for (seed, expected) in [
            (48, [0.5481578284163297, 0.13189146337587565]),
            (0, [0.8444218515250481, 0.7579544029403025]),
            (-48, [0.5481578284163297, 0.13189146337587565]),
            (4_294_967_296, [0.11299430095636409, 0.41782886486292836]),
            (
                -1_099_511_640_121,
                [0.31036222241287226, 0.1148930862836336],
            ),
            (i64::MIN, [0.5534639983914199, 0.9406144709090462]),
            (i64::MAX, [0.3166448820870279, 0.631259308253863]),
        ] {
            let mut random = Random::new(seed);
            assert_eq!([random.next(), random.next()], expected, "{seed}");
        }
    }
}
