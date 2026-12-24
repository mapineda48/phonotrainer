//! Which parts of a recording hold speech, and how they map to what the model hears.
//!
//! Whisper invents text for silence and music, so it only gets the stretches where Silero VAD
//! found speech, joined one after another. [`Timeline`] takes the times back to the recording.

use std::ops::Range;

use pt_domain::audio::ANALYSIS_RATE;

/// Samples behind each speech probability.
pub(crate) const VAD_WINDOW: usize = 512;

const RATE: usize = ANALYSIS_RATE as usize;
/// Speech starts at this probability and lasts until it falls under the lower one.
const SPEECH_STARTS: f32 = 0.5;
const SPEECH_ENDS: f32 = 0.35;
/// Shorter silences stay: the pauses inside a turn help the model to punctuate.
const LONG_SILENCE: usize = 2 * RATE;
/// Kept around each stretch, so a soft onset or a final consonant is not cut.
const PADDING: usize = RATE * 2 / 5;

/// A stretch of the recording that the model hears.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Piece {
    /// Samples of the recording, padding included.
    heard: Range<usize>,
    /// The same without the padding.
    speech: Range<usize>,
    /// Where `heard` starts in the joined audio.
    joined_at: usize,
}

/// A span of the joined audio, back in the recording.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Placed {
    /// The stretch of speech it belongs to. Two stretches are at least two seconds apart.
    pub(crate) piece: usize,
    pub(crate) start: f64,
    pub(crate) end: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Timeline {
    pieces: Vec<Piece>,
    /// Start of every VAD window with speech, in samples of the joined audio.
    voiced: Vec<usize>,
}

impl Timeline {
    /// `probabilities` holds one value per [`VAD_WINDOW`] of a recording of `samples` samples.
    pub(crate) fn new(probabilities: &[f32], samples: usize) -> Self {
        let mut pieces: Vec<Piece> = Vec::new();
        let mut joined_at = 0;
        for speech in stretches(probabilities, samples) {
            let heard = speech.start.saturating_sub(PADDING)..(speech.end + PADDING).min(samples);
            let length = heard.len();
            pieces.push(Piece {
                heard,
                speech,
                joined_at,
            });
            joined_at += length;
        }
        let voiced = pieces
            .iter()
            .flat_map(|piece| {
                let windows =
                    piece.speech.start / VAD_WINDOW..piece.speech.end.div_ceil(VAD_WINDOW);
                windows
                    .filter(|&window| {
                        probabilities
                            .get(window)
                            .is_some_and(|&p| p >= SPEECH_STARTS)
                    })
                    .map(|window| window * VAD_WINDOW - piece.heard.start + piece.joined_at)
            })
            .collect();
        Self { pieces, voiced }
    }

    pub(crate) fn is_silent(&self) -> bool {
        self.pieces.is_empty()
    }

    /// The speech of `recording`, one stretch after another.
    pub(crate) fn join(&self, recording: &[f32]) -> Vec<f32> {
        self.pieces
            .iter()
            .filter_map(|piece| recording.get(piece.heard.clone()))
            .flatten()
            .copied()
            .collect()
    }

    /// Seconds of speech in the joined audio from `time` on.
    pub(crate) fn speech_after(&self, time: f64) -> f64 {
        let heard = self.voiced.partition_point(|&start| seconds(start) < time);
        seconds((self.voiced.len() - heard) * VAD_WINDOW)
    }

    /// Finds a span of the joined audio in the recording. Nothing is placed in silence: a span
    /// that reaches over a join belongs to the stretch whose speech it covers most, and is cut
    /// there. Stretches before `earliest` are left out, so that words keep their order. `None`
    /// when there is no such stretch.
    pub(crate) fn place(&self, start: f64, end: f64, earliest: usize) -> Option<Placed> {
        let middle = f64::midpoint(start, end);
        let (piece, found) =
            self.pieces
                .iter()
                .enumerate()
                .skip(earliest)
                .max_by(|(_, a), (_, b)| {
                    let closeness = |piece: &Piece| {
                        let speech = piece.joined_speech();
                        let covered = end.min(speech.end) - start.max(speech.start);
                        let distance = (speech.start - middle).max(middle - speech.end).max(0.0);
                        (covered.max(0.0), -distance)
                    };
                    let (a, b) = (closeness(a), closeness(b));
                    a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1))
                })?;
        let heard = seconds(found.heard.start)..seconds(found.heard.end);
        let offset = heard.start - seconds(found.joined_at);
        Some(Placed {
            piece,
            start: (start + offset).clamp(heard.start, heard.end),
            end: (end + offset).clamp(heard.start, heard.end),
        })
    }

    /// Where a stretch of speech starts in the recording, with its padding.
    pub(crate) fn start_of(&self, piece: usize) -> f64 {
        self.pieces
            .get(piece)
            .map_or(0.0, |piece| seconds(piece.heard.start))
    }
}

impl Piece {
    fn joined_speech(&self) -> Range<f64> {
        let at = |sample: usize| seconds(sample - self.heard.start + self.joined_at);
        at(self.speech.start)..at(self.speech.end)
    }
}

/// Speech between long silences, without padding.
fn stretches(probabilities: &[f32], samples: usize) -> Vec<Range<usize>> {
    let mut stretches = Vec::new();
    let mut speech_from = None;
    let mut silent_from = None;
    for (window, &probability) in probabilities.iter().enumerate() {
        let at = window * VAD_WINDOW;
        let Some(start) = speech_from else {
            speech_from = (probability >= SPEECH_STARTS).then_some(at);
            continue;
        };
        if probability >= SPEECH_STARTS {
            silent_from = None;
        } else if probability < SPEECH_ENDS {
            let end = *silent_from.get_or_insert(at);
            if at - end >= LONG_SILENCE {
                stretches.push(start..end);
                speech_from = None;
                silent_from = None;
            }
        }
    }
    if let Some(start) = speech_from {
        stretches.push(start..silent_from.unwrap_or(samples).min(samples));
    }
    stretches
}

fn seconds(samples: usize) -> f64 {
    samples as f64 / RATE as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One probability per window: `(windows, probability)` runs.
    fn probabilities(runs: &[(usize, f32)]) -> Vec<f32> {
        runs.iter()
            .flat_map(|&(windows, probability)| std::iter::repeat_n(probability, windows))
            .collect()
    }

    fn timeline(runs: &[(usize, f32)]) -> Timeline {
        let probabilities = probabilities(runs);
        Timeline::new(&probabilities, probabilities.len() * VAD_WINDOW)
    }

    /// Windows in a number of seconds.
    const fn windows(seconds: usize) -> usize {
        seconds * RATE / VAD_WINDOW
    }

    #[test]
    fn silence_is_not_heard() {
        assert!(timeline(&[(windows(60), 0.1)]).is_silent());
        assert!(Timeline::new(&[], 0).is_silent());
        assert_eq!(timeline(&[(100, 0.1)]).place(1.0, 2.0, 0), None);
    }

    #[test]
    fn a_pause_inside_a_turn_is_kept_and_a_long_silence_is_not() {
        let speech = timeline(&[
            (windows(3), 0.0),
            (windows(2), 0.9),
            (windows(1), 0.0),
            (windows(2), 0.9),
            (windows(10), 0.0),
            (windows(2), 0.9),
            (windows(5), 0.0),
        ]);
        let heard: Vec<_> = speech.pieces.iter().map(|p| p.heard.clone()).collect();
        let at = |seconds: usize| windows(seconds) * VAD_WINDOW;
        assert_eq!(heard.len(), 2);
        assert_eq!(heard[0].start, at(3) - PADDING);
        assert_eq!(heard[0].end, at(3) + 2 * at(2) + at(1) + PADDING);
        assert_eq!(heard[1].len(), at(2) + 2 * PADDING);
    }

    #[test]
    fn a_probability_between_the_thresholds_continues_speech_but_does_not_start_it() {
        assert!(timeline(&[(windows(5), 0.45)]).is_silent());
        let speech = timeline(&[(10, 0.9), (windows(5), 0.45), (10, 0.9)]);
        assert_eq!(speech.pieces.len(), 1);
    }

    #[test]
    fn padding_stays_inside_the_recording() {
        let probabilities = [0.9; 10];
        let samples = 10 * VAD_WINDOW - 100;
        let speech = Timeline::new(&probabilities, samples);
        assert_eq!(speech.pieces[0].heard, 0..samples);
        assert_eq!(speech.join(&vec![0.5; samples]).len(), samples);
    }

    #[test]
    fn joined_audio_maps_back_to_the_same_samples() {
        let runs = [
            (windows(4), 0.0),
            (windows(1), 0.9),
            (windows(7), 0.0),
            (windows(3), 0.9),
            (windows(3), 0.0),
            (windows(2), 0.9),
        ];
        let speech = timeline(&runs);
        // Each sample holds its own position.
        let recording: Vec<f32> = (0..probabilities(&runs).len() * VAD_WINDOW)
            .map(|sample| sample as f32)
            .collect();
        let joined = speech.join(&recording);
        assert_eq!(speech.pieces.len(), 3);
        for piece in &speech.pieces {
            let middle = piece.joined_at + piece.heard.len() / 2;
            let time = seconds(middle);
            let placed = speech.place(time, time, 0).unwrap();
            assert!((placed.start - f64::from(joined[middle]) / RATE as f64).abs() < 1e-9);
        }
    }

    #[test]
    fn a_span_over_a_join_goes_where_most_of_its_speech_is() {
        // Two seconds of speech, ten of silence, two of speech: joined, the first stretch ends
        // at 2.4 s and the speech of the second one starts at 2.8 s.
        let speech = timeline(&[(windows(2), 0.9), (windows(10), 0.0), (windows(2), 0.9)]);
        let first_end = seconds(speech.pieces[0].heard.end);
        let second_start = seconds(speech.pieces[1].heard.start);

        // The last word before the silence, which took the silence too.
        let before = speech.place(1.5, 2.7, 0).unwrap();
        assert_eq!(before.piece, 0);
        assert!((before.start - 1.5).abs() < 1e-9);
        assert_eq!(before.end, first_end);

        // The first word after it, which started too early.
        let after = speech.place(2.1, 3.1, 0).unwrap();
        assert_eq!(after.piece, 1);
        assert_eq!(after.start, second_start);
        assert!(after.end > second_start);

        // Nothing goes back to a stretch already left.
        assert_eq!(speech.place(0.5, 1.0, 1).unwrap().piece, 1);
    }

    #[test]
    fn a_span_in_the_padding_goes_to_the_nearest_speech() {
        let speech = timeline(&[(windows(2), 0.9), (windows(10), 0.0), (windows(2), 0.9)]);
        assert_eq!(speech.place(2.05, 2.1, 0).unwrap().piece, 0);
        assert_eq!(speech.place(2.7, 2.75, 0).unwrap().piece, 1);
    }

    #[test]
    fn speech_left_is_measured_without_its_pauses() {
        let speech = timeline(&[(windows(2), 0.9), (windows(1), 0.0), (windows(2), 0.9)]);
        let window = seconds(VAD_WINDOW);
        assert!((speech.speech_after(0.0) - 2.0 * seconds(windows(2) * VAD_WINDOW)).abs() < 1e-9);
        assert!((speech.speech_after(2.5) - 2.0).abs() <= window);
        assert_eq!(speech.speech_after(60.0), 0.0);
    }
}
