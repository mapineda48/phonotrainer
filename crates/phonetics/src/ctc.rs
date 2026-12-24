//! Forced alignment: where in the emissions a known sequence of labels was said.
//!
//! Viterbi over the usual CTC states, a blank before, between and after the targets, with the
//! results of torchaudio's `forced_align` and `merge_tokens`.

use pt_domain::Emissions;

/// A label held for some frames, `start..end`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Span {
    pub column: usize,
    pub start: usize,
    pub end: usize,
    /// Mean probability over its frames.
    pub score: f64,
}

/// Why a sequence of labels cannot be placed in the audio.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Infeasible {
    #[error("{frames} frames cannot hold {needed} labels")]
    TooShort { frames: usize, needed: usize },
    #[error("the emissions rule the labels out")]
    NoPath,
}

/// How a state was reached: how many states back the frame before was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
enum Move {
    Stay = 0,
    Next = 1,
    /// Over the optional blank between two different labels.
    Skip = 2,
}

/// One [`Move`] per frame and state, two bits each.
struct Moves {
    bytes: Vec<u8>,
    bytes_per_frame: usize,
}

impl Moves {
    fn new(frames: usize, states: usize) -> Self {
        let bytes_per_frame = states.div_ceil(4);
        Self {
            bytes: vec![0; frames * bytes_per_frame],
            bytes_per_frame,
        }
    }

    /// Each state can be set once.
    fn set(&mut self, frame: usize, state: usize, step: Move) {
        self.bytes[frame * self.bytes_per_frame + state / 4] |= (step as u8) << (state % 4 * 2);
    }

    fn states_back(&self, frame: usize, state: usize) -> usize {
        let byte = self.bytes[frame * self.bytes_per_frame + state / 4];
        usize::from(byte >> (state % 4 * 2) & 0b11)
    }
}

/// Place `targets` (columns of `emissions`, never the blank) in order, one span each.
///
/// `blank` is the log-probability of the blank in every frame. It is given apart because the
/// recognizer spreads it over several columns.
pub(crate) fn force(
    emissions: &Emissions,
    blank: &[f32],
    targets: &[usize],
) -> Result<Vec<Span>, Infeasible> {
    let Some(&first) = targets.first() else {
        return Ok(Vec::new());
    };
    // Two equal labels in a row need a blank between them, or they would be one.
    let repeats = targets.windows(2).filter(|pair| pair[0] == pair[1]).count();
    let (frames, needed) = (emissions.frames(), targets.len() + repeats);
    if frames < needed {
        return Err(Infeasible::TooShort { frames, needed });
    }

    // Odd states are the targets, even states the blanks around them.
    let states = 2 * targets.len() + 1;
    let mut moves = Moves::new(frames, states);
    let mut before = vec![f32::NEG_INFINITY; states];
    let mut now = before.clone();
    before[0] = blank[0];
    before[1] = emissions.row(0)[first];
    for (frame, (row, blank)) in emissions.rows().zip(blank).enumerate().skip(1) {
        for state in 0..states {
            let target = (state % 2 == 1).then_some(state / 2);
            let stay = before[state];
            let next = match state {
                0 => f32::NEG_INFINITY,
                _ => before[state - 1],
            };
            let skip = match target {
                Some(k) if k > 0 && targets[k] != targets[k - 1] => before[state - 2],
                _ => f32::NEG_INFINITY,
            };
            // On an exact tie between `next` and `skip` torchaudio stays, even where that scores
            // less. Real emissions do not tie; the rule is kept so that results match in tests.
            let (best, step) = if skip > next && skip > stay {
                (skip, Move::Skip)
            } else if next > stay && next > skip {
                (next, Move::Next)
            } else {
                (stay, Move::Stay)
            };
            now[state] = best + target.map_or(*blank, |k| row[targets[k]]);
            moves.set(frame, state, step);
        }
        std::mem::swap(&mut before, &mut now);
    }

    let mut state = if before[states - 1] > before[states - 2] {
        states - 1
    } else {
        states - 2
    };
    if !before[state].is_finite() {
        return Err(Infeasible::NoPath);
    }

    // Backwards through the frames; every target is on the path, because only blanks are skipped.
    let mut spans: Vec<Span> = Vec::with_capacity(targets.len());
    let mut open = None;
    for frame in (0..frames).rev() {
        if state % 2 == 1 {
            let column = targets[state / 2];
            let probability = f64::from(emissions.row(frame)[column].exp());
            match spans.last_mut() {
                Some(span) if open == Some(state) => {
                    span.start = frame;
                    span.score += probability;
                }
                _ => spans.push(Span {
                    column,
                    start: frame,
                    end: frame + 1,
                    score: probability,
                }),
            }
            open = Some(state);
        }
        state -= moves.states_back(frame, state);
    }
    spans.reverse();
    for span in &mut spans {
        span.score /= (span.end - span.start) as f64;
    }
    Ok(spans)
}

#[cfg(test)]
mod tests {
    use super::*;

    const YES: f32 = -0.1;
    const NO: f32 = -5.0;

    /// Emissions over the columns blank, 1 and 2 whose best column in each frame is given.
    fn place(best: &[usize], targets: &[usize]) -> Result<Vec<(usize, usize, usize)>, Infeasible> {
        let scores: Vec<f32> = best
            .iter()
            .flat_map(|&b| (0..3).map(move |c| if c == b { YES } else { NO }))
            .collect();
        let emissions = Emissions::new(scores, 3, best.len() * 320, 16_000).unwrap();
        let blank: Vec<f32> = emissions.rows().map(|row| row[0]).collect();
        let spans = force(&emissions, &blank, targets)?;
        Ok(spans.iter().map(|s| (s.column, s.start, s.end)).collect())
    }

    #[test]
    fn labels_are_placed_where_they_were_said() {
        assert_eq!(
            place(&[0, 1, 1, 0, 0, 2, 0], &[1, 2]),
            Ok(vec![(1, 1, 3), (2, 5, 6)])
        );
        assert_eq!(place(&[1, 2, 2], &[1, 2]), Ok(vec![(1, 0, 1), (2, 1, 3)]));
        assert_eq!(place(&[1], &[]), Ok(vec![]));
    }

    #[test]
    fn a_repeated_label_needs_a_blank_between() {
        assert_eq!(place(&[1, 0, 1], &[1, 1]), Ok(vec![(1, 0, 1), (1, 2, 3)]));
        assert_eq!(place(&[1, 1, 1], &[1, 1]), Ok(vec![(1, 0, 1), (1, 2, 3)]));
        assert_eq!(
            place(&[1, 1], &[1, 1]),
            Err(Infeasible::TooShort {
                frames: 2,
                needed: 3
            })
        );
    }

    #[test]
    fn the_score_is_the_mean_probability() {
        let scores = [0.5_f32, 0.25].map(f32::ln).into_iter();
        let emissions = Emissions::new(scores.flat_map(|s| [-9.0, s]).collect(), 2, 2, 1).unwrap();
        let spans = force(&emissions, &[-9.0, -9.0], &[1]).unwrap();
        assert!((spans[0].score - 0.375).abs() < 1e-6);
    }

    #[test]
    fn impossible_labels_have_no_path() {
        let emissions = Emissions::new(vec![f32::NEG_INFINITY; 6], 2, 3, 1).unwrap();
        let blank = [f32::NEG_INFINITY; 3];
        assert_eq!(force(&emissions, &blank, &[1]), Err(Infeasible::NoPath));
    }
}
