//! Which phrase keeps a phone.
//!
//! Every phrase is decoded with some context on each side, so it also hears the edges of its
//! neighbors, and a sound near a boundary is decoded twice.

use pt_domain::TimedPhone;
use pt_dsp::TimeSpan;
use pt_phonetics::align::{Alignment, Placement};

use super::phrase::Acoustics;

/// Seconds outside its phrase within which a phone still belongs to it.
const MARGIN: f64 = 0.05;
/// Two phones closer than this, one of each neighbor, are the same sound heard twice: the peaks of
/// one sound land within a frame or two of each other, and different phones are 40 ms apart or
/// more.
const SAME_SOUND: f64 = 0.03;

/// From where to where a phrase was said: its bounds in the transcript, widened as far as its
/// aligned words reach. The transcriber often closes a phrase before its last consonant ("scene!"
/// closed at 5.36 s, and its /n/ peaks at 5.47 s). Words that were not placed from the audio say
/// nothing about it.
fn reach(transcribed: TimeSpan, alignment: &Alignment) -> TimeSpan {
    let mut phones = alignment.words.iter().flatten();
    match (alignment.placement, phones.next()) {
        (Placement::Forced, Some(first)) => TimeSpan::new(
            transcribed.start.min(first.start),
            transcribed.end.max(phones.next_back().unwrap_or(first).end),
        ),
        _ => transcribed,
    }
}

/// Leaves to each phrase its own phones, of all those decoded in its window. `phrases` are their
/// bounds in the transcript, in order, and `heard` is parallel to them.
pub(super) fn keep_own_phones(phrases: &[TimeSpan], heard: &mut [Acoustics]) {
    let reaches: Vec<TimeSpan> = phrases
        .iter()
        .zip(heard.iter())
        .map(|(phrase, heard)| reach(*phrase, &heard.alignment))
        .collect();
    for (reach, heard) in reaches.iter().zip(heard.iter_mut()) {
        let window = reach.start - MARGIN..=reach.end + MARGIN;
        heard
            .phones
            .retain(|phone| window.contains(&phone.midpoint()));
    }
    for (i, pair) in reaches.windows(2).enumerate() {
        if let [previous, next] = &mut heard[i..=i + 1] {
            let hand_over = hand_over(pair[0], pair[1]);
            keep_once(&mut previous.phones, &mut next.phones, hand_over);
        }
    }
}

/// Where a phrase hands its phones over to the next one: halfway between the last aligned phone
/// of the first and the first of the second.
///
/// The transcriber's own boundary is off either way: it closed "scene!" before its /n/, and
/// opened "blowing" after its /b/. Each alignment knows its own words but may stretch into the
/// neighbor's context, so where the two overlap, or leave a gap, the difference is split.
fn hand_over(previous: TimeSpan, next: TimeSpan) -> f64 {
    (previous.end + next.start) / 2.0
}

/// Of a sound that both neighbors decoded, keeps the phone of the side of `hand_over` it is on.
///
/// A phone that only one of them heard stays with it: the other one had it at the edge of its
/// window and may simply have missed it.
fn keep_once(previous: &mut Vec<TimedPhone>, next: &mut Vec<TimedPhone>, hand_over: f64) {
    let mut has_twin = vec![false; next.len()];
    let mut dropped_from_previous = vec![false; previous.len()];
    let mut dropped_from_next = vec![false; next.len()];
    for (i, phone) in previous.iter().enumerate() {
        let time = phone.midpoint();
        let twin = next
            .iter()
            .enumerate()
            .filter(|&(j, _)| !has_twin[j])
            .map(|(j, other)| (j, other.midpoint()))
            .filter(|(_, other)| (other - time).abs() <= SAME_SOUND)
            .min_by(|(_, a), (_, b)| (a - time).abs().total_cmp(&(b - time).abs()));
        let Some((j, other)) = twin else {
            continue;
        };
        has_twin[j] = true;
        if (time + other) / 2.0 <= hand_over {
            dropped_from_next[j] = true;
        } else {
            dropped_from_previous[i] = true;
        }
    }
    remove(previous, &dropped_from_previous);
    remove(next, &dropped_from_next);
}

/// `dropped` is parallel to `phones`.
fn remove(phones: &mut Vec<TimedPhone>, dropped: &[bool]) {
    let mut dropped = dropped.iter();
    phones.retain(|_| dropped.next() != Some(&true));
}

#[cfg(test)]
mod tests {
    use pt_domain::Phone;
    use pt_phonetics::align::Infeasible;

    use super::*;

    fn phone(symbol: &str, start: f64, end: f64) -> TimedPhone {
        TimedPhone {
            phone: symbol.parse().unwrap(),
            start,
            end,
            score: 1.0,
        }
    }

    fn aligned(placement: Placement, spans: &[(f64, f64)]) -> Alignment {
        let word = |&(start, end): &(f64, f64)| vec![phone("n", start, end)];
        Alignment {
            placement,
            words: spans.iter().map(word).collect(),
        }
    }

    fn symbols(phones: &[TimedPhone]) -> Vec<&'static str> {
        phones.iter().map(|timed| timed.phone.symbol()).collect()
    }

    const NOT_PLACED: Placement = Placement::Uniform(Infeasible::NoPath);

    #[test]
    fn a_phrase_reaches_as_far_as_its_aligned_words() {
        let transcribed = TimeSpan::new(3.88, 5.36);
        let words = [(3.87, 3.9), (5.2, 5.49)];
        assert_eq!(
            reach(transcribed, &aligned(Placement::Forced, &words)),
            TimeSpan::new(3.87, 5.49)
        );
        assert_eq!(
            reach(transcribed, &aligned(Placement::Forced, &[(3.7, 5.5)])),
            TimeSpan::new(3.7, 5.5)
        );
        assert_eq!(
            reach(transcribed, &aligned(NOT_PLACED, &words)),
            transcribed
        );
        assert_eq!(
            reach(transcribed, &aligned(Placement::Forced, &[])),
            transcribed
        );
    }

    #[test]
    fn a_phone_outside_its_phrase_is_dropped() {
        let mut heard = [Acoustics {
            alignment: aligned(NOT_PLACED, &[(0.0, 9.0)]),
            phones: vec![
                phone("t", 0.9, 0.92),
                phone("s", 0.95, 0.97),
                phone("n", 2.03, 2.05),
                phone("d", 2.05, 2.07),
            ],
        }];
        keep_own_phones(&[TimeSpan::new(1.0, 2.0)], &mut heard);
        assert_eq!(symbols(&heard[0].phones), ["s", "n"]);
    }

    /// "scene! Blowing": both windows hold the /n/, only the first heard the glottal stop.
    #[test]
    fn a_sound_both_neighbors_decoded_is_kept_once() {
        let mut heard = [
            Acoustics {
                alignment: aligned(Placement::Forced, &[(3.9, 3.95), (5.4, 5.52)]),
                phones: vec![
                    phone("æ", 5.29, 5.31),
                    phone("n", 5.41, 5.43),
                    phone("ʔ", 5.49, 5.51),
                ],
            },
            Acoustics {
                alignment: aligned(Placement::Forced, &[(5.4, 5.46), (6.0, 6.9)]),
                phones: vec![
                    phone("n", 5.42, 5.44),
                    phone("b", 5.54, 5.56),
                    phone("ɪ", 5.61, 5.63),
                ],
            },
        ];
        let phrases = [TimeSpan::new(3.88, 5.36), TimeSpan::new(5.45, 7.0)];
        keep_own_phones(&phrases, &mut heard);
        assert_eq!(symbols(&heard[0].phones), ["æ", "n", "ʔ"]);
        assert_eq!(symbols(&heard[1].phones), ["b", "ɪ"]);
    }

    #[test]
    fn past_the_hand_over_the_next_phrase_keeps_the_sound() {
        let mut previous = vec![phone("n", 5.49, 5.51)];
        let mut next = vec![phone("n", 5.5, 5.52)];
        keep_once(&mut previous, &mut next, 5.46);
        assert!(previous.is_empty());
        assert_eq!(next[0].phone, Phone::N);
    }

    #[test]
    fn a_phone_is_the_twin_of_one_other_at_most() {
        let mut previous = vec![phone("n", 1.0, 1.02), phone("t", 1.01, 1.03)];
        let mut next = vec![phone("n", 1.01, 1.03)];
        keep_once(&mut previous, &mut next, 2.0);
        assert_eq!(symbols(&previous), ["n", "t"]);
        assert!(next.is_empty());
    }
}
