use pt_domain::{
    Phone, TimedPhone,
    analysis::{Contour, Rhythm, UnitType},
};

use super::*;
use crate::test_signals::{line, noise, tone};

const RATE: u32 = 16_000;
const WHOLE: TimeSpan = TimeSpan::new(0.0, 1.2);

fn one_turn(samples: &[f32]) -> Prosody {
    Prosody::analyze_one_turn(&Sound::new(samples, RATE)).unwrap()
}

fn glide(from_hz: f64, to_hz: f64) -> Prosody {
    one_turn(&tone(from_hz, to_hz, 1.2, RATE))
}

fn frames(f0: &[Option<f64>]) -> Vec<PitchFrame> {
    f0.iter()
        .enumerate()
        .map(|(i, f0)| PitchFrame {
            time: i as f64 * TIME_STEP,
            f0: *f0,
        })
        .collect()
}

/// A recording whose pitch is known because it was written by hand.
fn with_pitch(f0: &[Option<f64>]) -> Prosody {
    Prosody {
        pitch: frames(f0),
        intensity: Vec::new(),
        ranges: Vec::new(),
    }
}

fn words<'a>(spec: &[(&'a str, f64, f64)]) -> Vec<SpokenWord<'a>> {
    spec.iter()
        .map(|&(text, start, end)| SpokenWord {
            text,
            start,
            end,
            canonical_phones: 0,
        })
        .collect()
}

// --- F0 range and final contour

#[test]
fn a_rising_glide() {
    let prosody = glide(110.0, 190.0);
    let stats = prosody.stats(WHOLE);
    assert_eq!(stats.final_contour, Contour::Rising);
    assert!(stats.final_slope_st.unwrap() > contour::FINAL_SLOPE_ST_PER_S);
    let mean = stats.mean.unwrap();
    assert!(100.0 < mean && mean < 200.0);
    assert!(stats.range.unwrap() > 40.0);
    assert!(stats.range_st.unwrap() > 5.0);
}

#[test]
fn a_falling_glide() {
    let stats = glide(190.0, 110.0).stats(WHOLE);
    assert_eq!(stats.final_contour, Contour::Falling);
}

#[test]
fn the_f0_track_has_no_gaps() {
    let track = glide(110.0, 190.0).f0_track(WHOLE);
    assert!(track.len() > 50);
    assert!(track.is_sorted_by(|a, b| a.0 < b.0));
    assert!(track.iter().all(|(_, hz)| 60.0 < *hz && *hz < 400.0));
    let gap = with_pitch(&[Some(100.0), None, Some(200.0)]);
    assert_eq!(gap.f0_track(WHOLE)[1], (0.01, 150.0));
    assert!(with_pitch(&[None; 5]).f0_track(WHOLE).is_empty());
}

#[test]
fn a_high_cartoon_voice_is_not_halved() {
    let stats = glide(450.0, 600.0).stats(WHOLE);
    let mean = stats.mean.unwrap();
    assert!(450.0 < mean && mean < 620.0);
    assert!(stats.f0_ceiling.unwrap() > 600.0);
}

#[test]
fn each_turn_gets_its_own_range() {
    // A short low voice (an adult) before a dominant high one (a child).
    let mut samples = tone(100.0, 110.0, 0.5, RATE);
    samples.extend(tone(430.0, 470.0, 1.5, RATE));
    let turns = [TimeSpan::new(0.0, 0.5), TimeSpan::new(0.5, 2.0)];
    let prosody = Prosody::analyze(&Sound::new(&samples, RATE), &turns).unwrap();
    let low = prosody.stats(TimeSpan::new(0.05, 0.45));
    let high = prosody.stats(TimeSpan::new(0.55, 1.95));
    assert!((95.0..115.0).contains(&low.mean.unwrap()));
    assert!((420.0..480.0).contains(&high.mean.unwrap()));
    assert!(low.f0_ceiling < high.f0_floor);
    // The reason it is per turn: the floor of the whole file, set by the high voice, erases
    // the low one.
    let whole_file = one_turn(&samples).stats(TimeSpan::new(0.05, 0.45));
    assert_eq!(whole_file.mean, None);
}

#[test]
fn without_turns_the_wide_range_stays() {
    let samples = tone(110.0, 190.0, 1.2, RATE);
    let prosody = Prosody::analyze(&Sound::new(&samples, RATE), &[]).unwrap();
    assert!(prosody.ranges().is_empty());
    assert_eq!(prosody.range_over(WHOLE), WIDE_RANGE);
}

#[test]
fn the_contour_is_speaker_independent() {
    // The same glide of 20 % in a low and in a high voice.
    let slope = |f0: f64| glide(f0, f0 * 1.2).final_slope(WHOLE).unwrap();
    let (low, high) = (slope(100.0), slope(300.0));
    assert!((low - high).abs() < 0.1 * high.abs(), "{low} {high}");
    assert_eq!(contour_of_slope(Some(low)), contour_of_slope(Some(high)));
}

#[test]
fn the_final_slope_ignores_a_blip_from_another_voice() {
    let mut f0 = line(220.0, 160.0, 40);
    f0.extend(line(330.0, 340.0, 6));
    let slope = with_pitch(&f0).final_slope(TimeSpan::new(0.0, 0.46));
    assert_eq!(contour_of_slope(slope), Contour::Falling);
}

#[test]
fn the_final_slope_reads_the_last_voiced_run() {
    // A fall, an unvoiced consonant, then a final syllable that rises.
    let mut f0 = line(220.0, 160.0, 30);
    f0.extend([None; 6]);
    f0.extend(line(150.0, 190.0, 20));
    let slope = with_pitch(&f0).final_slope(TimeSpan::new(0.0, 0.56));
    assert_eq!(contour_of_slope(slope), Contour::Rising);
}

fn steady(spec: &[(Option<f64>, usize)]) -> Vec<Option<f64>> {
    spec.iter().flat_map(|(hz, n)| vec![*hz; *n]).collect()
}

#[test]
fn short_octave_errors_are_folded_toward_the_median() {
    // Speech at 280 Hz with two bursts on harmonics and one on a subharmonic.
    let f0 = steady(&[
        (Some(560.0), 4),
        (Some(280.0), 10),
        (Some(600.0), 8),
        (Some(270.0), 12),
        (Some(70.0), 3),
    ]);
    let folded = fold_octave_errors(&frames(&f0));
    assert!(
        folded
            .iter()
            .all(|f| (200.0..400.0).contains(&f.f0.unwrap()))
    );
    assert_eq!(folded[4..14], frames(&f0)[4..14]);
}

#[test]
fn a_second_voice_is_not_an_octave_error() {
    let f0 = steady(&[(Some(110.0), 40), (None, 5), (Some(250.0), 30)]);
    assert_eq!(fold_octave_errors(&frames(&f0)), frames(&f0));
}

#[test]
fn octave_errors_do_not_inflate_the_ceiling_of_a_turn() {
    // Two frames in five of the first pass doubled: the ceiling must come from the real voice.
    let samples = tone(150.0, 150.0, 3.0, RATE);
    let turn = TimeSpan::new(0.5, 1.5);
    let mut first_pass = track(&Sound::new(&samples, RATE), WIDE_RANGE).unwrap();
    let start = first_pass.partition_point(|f| f.time < turn.start);
    let count = within(&first_pass, turn).len();
    for (i, frame) in first_pass[start..start + count].iter_mut().enumerate() {
        frame.f0 = Some(if i % 25 < 10 { 300.0 } else { 150.0 });
    }
    let (range, _) = retrack(&Sound::new(&samples, RATE), within(&first_pass, turn), turn).unwrap();
    assert!(
        range.ceiling_hz < 300.0 && range.floor_hz < 150.0,
        "{range:?}"
    );
}

#[test]
fn no_range_from_a_blip_of_voicing() {
    let mut f0 = vec![None; 20];
    f0.extend([200.0, 210.0, 205.0, 220.0, 215.0, 210.0].map(Some));
    f0.extend([None; 20]);
    let stats = with_pitch(&f0).stats(TimeSpan::new(0.0, 0.46));
    assert_eq!(stats.mean, Some(210.0));
    assert_eq!((stats.range, stats.range_st), (None, None));
}

#[test]
fn noise_has_statistics_too() {
    let stats = one_turn(&noise(0.1, 1.0, RATE)).stats(TimeSpan::new(0.0, 1.0));
    assert!(stats.f0_floor.is_some());
}

#[test]
fn a_sound_too_short_is_an_error() {
    let samples = tone(150.0, 150.0, 0.07, RATE);
    assert!(Prosody::analyze_one_turn(&Sound::new(&samples, RATE)).is_err());
}

// --- intonation units

#[test]
fn the_type_of_a_unit() {
    use UnitType::*;
    for (words, kind) in [
        ("I'm fine.", Statement),
        ("Wow!", Exclamation),
        ("Are you coming?", YesNoQuestion),
        ("What are you doing?", WhQuestion),
        ("So, why not?", WhQuestion),
        ("Randy, what?", WhQuestion),
        ("Oh how nice?", WhQuestion),
        ("Is that what you want?", YesNoQuestion),
        ("What's up?", WhQuestion),
        ("You're leaving?", YesNoQuestion),
        ("I think", Incomplete),
        ("I don't know...", Incomplete),
        ("I don't know…”", Incomplete),
        ("What?!", WhQuestion),
        ("(Left.)", Statement),
        ("Oh?", YesNoQuestion),
        ("", Incomplete),
    ] {
        let words: Vec<&str> = words.split_whitespace().collect();
        assert_eq!(unit_type(&words), kind, "{words:?}");
    }
}

#[test]
fn units_split_at_sentence_punctuation() {
    let units = split_units(["Mr.", "Smith", "left.", "Did", "he?", "Well"]);
    assert_eq!(units, [(0, 2), (3, 4), (5, 5)]);
    assert!(split_units([]).is_empty());
}

#[test]
fn units_are_read_against_the_contour_of_their_type() {
    // A statement that falls until 1.0 s, and a yes/no question that rises from 1.2 s.
    let mut f0 = line(200.0, 150.0, 100);
    f0.extend([None; 20]);
    f0.extend(line(150.0, 210.0, 90));
    let words = words(&[
        ("I", 0.0, 0.3),
        ("left", 0.35, 0.6),
        ("early.", 0.65, 0.95),
        ("Did", 1.2, 1.4),
        ("you?", 1.5, 1.85),
    ]);
    let units = with_pitch(&f0).intonation_units(&words, Some(2.1));
    let [first, second] = units.as_slice() else {
        panic!("{units:?}")
    };
    assert_eq!((first.kind, first.words), (UnitType::Statement, (0, 2)));
    assert_eq!(first.text, "I left early.");
    assert_eq!(first.final_contour, Contour::Falling);
    assert_eq!(first.matches_expected, Some(true));
    assert!(!first.uptalk);
    assert_eq!(second.kind, UnitType::YesNoQuestion);
    assert_eq!(second.expected_contour, Some(Contour::Rising));
    assert_eq!(second.final_contour, Contour::Rising);
    assert_eq!(second.matches_expected, Some(true));
}

#[test]
fn a_rising_statement_is_uptalk() {
    let words = words(&[
        ("I", 0.0, 0.2),
        ("live", 0.25, 0.5),
        ("in", 0.55, 0.65),
        ("Denver.", 0.7, 1.0),
    ]);
    let units = with_pitch(&line(150.0, 200.0, 110)).intonation_units(&words, Some(1.1));
    assert!(units[0].uptalk);
    assert_eq!(units[0].matches_expected, Some(false));
}

#[test]
fn a_rising_backchannel_is_not_uptalk() {
    let words = words(&[("Okay,", 0.0, 0.2), ("okay.", 0.25, 0.55)]);
    let units = with_pitch(&line(150.0, 200.0, 60)).intonation_units(&words, Some(0.6));
    assert_eq!(units[0].final_contour, Contour::Rising);
    assert!(!units[0].uptalk);
}

#[test]
fn an_incomplete_unit_expects_nothing() {
    let words = words(&[("and", 0.0, 0.2), ("then", 0.25, 0.55)]);
    let units = with_pitch(&line(150.0, 200.0, 60)).intonation_units(&words, None);
    assert_eq!(units[0].kind, UnitType::Incomplete);
    assert_eq!(units[0].expected_contour, None);
    assert_eq!(units[0].matches_expected, None);
}

// --- prominence

fn scaled(gain: f32, samples: Vec<f32>) -> Vec<f32> {
    samples.into_iter().map(|v| gain * v).collect()
}

#[test]
fn the_higher_and_louder_word_stands_out() {
    let samples = [
        scaled(0.25, tone(120.0, 120.0, 0.5, RATE)),
        vec![0.0; 1600],
        tone(220.0, 220.0, 0.5, RATE),
    ]
    .concat();
    let prominence = one_turn(&samples).prominence(&words(&[("a", 0.0, 0.5), ("b", 0.6, 1.1)]));
    assert_eq!(most_prominent(&prominence), Some(1));
}

#[test]
fn prominence_is_relative_to_the_phrase() {
    // The middle word is higher, louder and longer per phone than its neighbors.
    let gap = vec![0.0; 800];
    let samples = [
        scaled(0.2, tone(120.0, 120.0, 0.2, RATE)),
        gap.clone(),
        tone(180.0, 180.0, 0.45, RATE),
        gap,
        scaled(0.24, tone(125.0, 125.0, 0.2, RATE)),
    ]
    .concat();
    let word = |start, end, canonical_phones| SpokenWord {
        text: "",
        start,
        end,
        canonical_phones,
    };
    let prosody = one_turn(&samples);
    let scores = prosody.prominence(&[word(0.0, 0.2, 2), word(0.25, 0.7, 3), word(0.75, 0.95, 2)]);
    assert_eq!(scores[1], 1.0);
    assert!((0.0..1.0).contains(&scores[0]) && (0.0..1.0).contains(&scores[2]));
    assert_eq!(most_prominent(&scores), Some(1));
    assert!(prosody.prominence(&[]).is_empty());
}

#[test]
fn no_word_stands_out_of_nothing() {
    assert_eq!(most_prominent(&[]), None);
    assert_eq!(most_prominent(&[0.0, 0.0]), None);
    assert_eq!(most_prominent(&[0.2, 1.0, 1.0]), Some(1));
}

// --- rhythm

/// A word with a vowel peak at each time, and a consonant before each.
fn syllables(times: &[f64]) -> Vec<TimedPhone> {
    let phone = |phone, start, end| TimedPhone {
        phone,
        start,
        end,
        score: 1.0,
    };
    times
        .iter()
        .flat_map(|t| {
            [
                phone(Phone::T, t - 0.05, t - 0.03),
                phone(Phone::Schwa, t - 0.01, t + 0.01),
            ]
        })
        .collect()
}

fn rhythm_of(times: &[f64]) -> Option<Rhythm> {
    rhythm([RhythmWord {
        phones: &syllables(times),
        low_confidence: false,
    }])
}

#[test]
fn even_syllables_have_no_variability() {
    let rhythm = rhythm_of(&[0.2, 0.4, 0.6, 0.8, 1.0]).unwrap();
    assert_eq!(rhythm.npvi, 0.0);
    assert_eq!((rhythm.n_intervals, rhythm.n_pairs), (4, 3));
    assert!(rhythm.approximate);
}

#[test]
fn long_and_short_syllables_raise_npvi() {
    // 300, 100, 300, 100 ms: every pair differs by its own mean.
    let rhythm = rhythm_of(&[0.0, 0.3, 0.4, 0.7, 0.8]).unwrap();
    assert_eq!(rhythm.npvi, 100.0);
    assert_eq!(rhythm.mean_ms, 200.0);
}

#[test]
fn pauses_and_unreliable_words_break_the_stretch() {
    let parts = [
        (syllables(&[0.0, 0.2, 0.4]), false),
        (syllables(&[0.6, 0.8]), true),
        (syllables(&[2.0, 2.2, 2.4]), false),
    ];
    let words = parts.iter().map(|(phones, low_confidence)| RhythmWord {
        phones,
        low_confidence: *low_confidence,
    });
    let rhythm = rhythm(words).unwrap();
    assert_eq!((rhythm.n_intervals, rhythm.n_pairs), (4, 2));
    assert_eq!(rhythm_of(&[0.0, 0.2]), None);
}

#[test]
fn a_summary_pools_the_phrases() {
    let a = rhythm_of(&[0.0, 0.3, 0.4, 0.7]).unwrap();
    let b = rhythm_of(&[5.0, 5.2, 5.4, 5.6]).unwrap();
    let pooled = rhythm_summary([&a, &b]).unwrap();
    assert_eq!((pooled.n_intervals, pooled.n_pairs), (6, 4));
    // Intervals 300, 100, 300, 200, 200, 200 ms: mean 216.7, deviation 68.7.
    assert!((pooled.npvi - (a.npvi + b.npvi) / 2.0).abs() < 0.1);
    assert!((pooled.mean_ms - 216.7).abs() < 0.1);
    assert!((pooled.varco.unwrap() - 31.7).abs() < 0.2);
    assert_eq!(rhythm_summary([]), None);
}

#[test]
fn every_syllabic_consonant_is_a_nucleus() {
    for &phone in Phone::ALL.iter().filter(|p| p.is_syllabic()) {
        let mut phones = syllables(&[0.2, 0.4, 0.6]);
        phones[3].phone = phone;
        let word = RhythmWord {
            phones: &phones,
            low_confidence: false,
        };
        assert_eq!(rhythm([word]).unwrap().n_intervals, 2, "{phone}");
    }
}
