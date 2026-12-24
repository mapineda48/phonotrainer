//! Rhythm over several stretches of speech.

use pt_domain::{analysis::Rhythm, num::round_to};

use crate::sum::sum;

/// Pool the rhythm of several segments, or of several analyses: nPVI weighted by its pairs, which
/// is exactly the pooled mean, and Varco from the pooled mean and variance of the intervals.
pub fn pool_rhythm<'a>(rhythms: impl IntoIterator<Item = &'a Rhythm>) -> Option<Rhythm> {
    let rhythms: Vec<_> = rhythms.into_iter().collect();
    let n_pairs: u32 = rhythms.iter().map(|r| r.n_pairs).sum();
    let n_intervals: u32 = rhythms.iter().map(|r| r.n_intervals).sum();
    if n_pairs == 0 || n_intervals == 0 {
        return None;
    }
    let per_interval = |value: &dyn Fn(&Rhythm) -> f64| {
        sum(rhythms.iter().map(|r| value(r) * f64::from(r.n_intervals))) / f64::from(n_intervals)
    };
    let mean = per_interval(&|r| r.mean_ms);
    let mean_square = per_interval(&|r| r.sd_ms * r.sd_ms + r.mean_ms * r.mean_ms);
    let sd = (mean_square - mean * mean).max(0.0).sqrt();
    let npvi = sum(rhythms.iter().map(|r| r.npvi * f64::from(r.n_pairs))) / f64::from(n_pairs);
    Some(Rhythm {
        npvi: round_to(npvi, 1),
        varco: (mean > 0.0).then(|| round_to(100.0 * sd / mean, 1)),
        n_intervals,
        n_pairs,
        mean_ms: round_to(mean, 1),
        sd_ms: round_to(sd, 1),
        approximate: true,
        method: "inter-nucleus intervals (CTC peaks)".to_owned(),
    })
}
