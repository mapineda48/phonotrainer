use super::*;
use crate::test_signals::{hush, noise, tone};

const RATE: u32 = 16_000;

fn audio(parts: &[Vec<f32>]) -> Audio {
    Audio {
        samples: parts.concat(),
        sample_rate: RATE,
    }
}

fn close(value: f64, expected: f64, tolerance: f64) {
    assert!(
        (value - expected).abs() <= tolerance,
        "{value} for {expected}"
    );
}

#[test]
fn a_rising_take() {
    let take = measure_take(&audio(&[
        hush(0.3, RATE),
        tone(110.0, 190.0, 1.0, RATE),
        hush(0.4, RATE),
    ]))
    .unwrap();
    let contour = &take.contour;
    assert_eq!(contour.final_contour, Some(Contour::Rising));
    assert!(contour.final_slope_st.unwrap() > 3.0);
    assert_eq!(contour.peak.unwrap().place, PeakPlace::Late);
    // Silence before and after is left out: the voice runs from 0.3 to 1.3 s.
    let speech = contour.speech.unwrap();
    close(speech.start, 0.3, 0.05);
    close(speech.end, 1.3, 0.05);
    close(contour.speech_s.unwrap(), 1.0, 0.08);
    close(contour.voiced_s, 1.0, 0.1);
    assert_eq!(take.duration_s, 1.7);
    assert!((110.0..190.0).contains(&contour.median_hz.unwrap()));
    assert!(contour.range_st.unwrap() > 5.0);
    assert!(contour.pauses.is_empty());
    // Nothing is interpolated: unvoiced frames have no pitch.
    let first = contour.track[0];
    assert!(first.time < 0.1 && first.hz.is_none() && first.st.is_none());
    let voiced: Vec<f64> = contour.track.iter().filter_map(|p| p.st).collect();
    assert!(voiced.len() > 80);
    close(Sorted::new(voiced).median().unwrap(), 0.0, 0.3);
}

#[test]
fn a_falling_take() {
    let take = measure_take(&audio(&[
        hush(0.2, RATE),
        tone(260.0, 160.0, 0.8, RATE),
        hush(0.3, RATE),
    ]))
    .unwrap();
    assert_eq!(take.contour.final_contour, Some(Contour::Falling));
    assert_eq!(take.contour.peak.unwrap().place, PeakPlace::Early);
    close(take.contour.speech.unwrap().start, 0.2, 0.05);
}

#[test]
fn semitones_make_two_voices_comparable() {
    let say = |from, to| {
        measure_take(&audio(&[
            hush(0.2, RATE),
            tone(from, to, 0.9, RATE),
            hush(0.2, RATE),
        ]))
        .unwrap()
        .contour
    };
    let (low, high) = (say(100.0, 160.0), say(200.0, 320.0));
    close(high.median_hz.unwrap() / low.median_hz.unwrap(), 2.0, 0.1);
    close(high.range_st.unwrap(), low.range_st.unwrap(), 0.5);
    let comparison = crate::learner::compare(&low, &high);
    let both: Vec<(f64, f64)> = comparison
        .overlay
        .iter()
        .filter_map(|p| p.native_st.zip(p.take_st))
        .collect();
    assert!(both.len() > 50);
    assert!(both.iter().all(|(n, t)| (n - t).abs() < 1.0));
}

#[test]
fn what_is_not_a_take() {
    let refused = |parts: &[Vec<f32>]| measure_take(&audio(parts)).unwrap_err();
    let silence = |seconds| vec![vec![0.0; (seconds * 16_000.0) as usize]];
    assert_eq!(refused(&silence(30.6)), TakeError::TooLong);
    assert_eq!(
        refused(&[tone(150.0, 150.0, 0.12, RATE)]),
        TakeError::TooShort
    );
    assert_eq!(refused(&[]), TakeError::TooShort);
    assert_eq!(refused(&silence(1.0)), TakeError::NoVoice);
    let muted = refused(&[noise(0.05, 1.0, RATE)]);
    assert_eq!((&muted, muted.code()), (&TakeError::NoVoice, "no_voice"));
}

#[test]
fn a_stretch_of_the_clip_keeps_its_times() {
    let clip = audio(&[
        hush(1.0, RATE),
        tone(240.0, 150.0, 0.8, RATE),
        hush(1.2, RATE),
    ]);
    let turn = TimeSpan::new(0.8, 2.1);
    let native = measure_clip(&clip, TimeSpan::new(0.9, 1.9), Some(turn)).unwrap();
    assert_eq!((native.start, native.end), (0.9, 1.9));
    let speech = native.speech.unwrap();
    close(speech.start, 1.0, 0.05);
    close(speech.end, 1.8, 0.05);
    assert_eq!(native.final_contour, Some(Contour::Falling));
    assert_eq!(native.peak.unwrap().place, PeakPlace::Early);
    let (first, last) = (native.track[0], native.track[native.track.len() - 1]);
    assert!(first.time >= 0.9 && last.time <= 1.9);
}

#[test]
fn a_bad_span() {
    for (start, end) in [
        (-1.0, 1.0),
        (2.0, 1.0),
        (1.0, 1.0),
        (0.0, 31.0),
        (f64::NAN, 1.0),
        (1.0, 1.01),
    ] {
        let error = check_span(TimeSpan::new(start, end)).unwrap_err();
        assert_eq!(error.code(), "bad_span");
    }
    let clip = audio(&[hush(1.0, RATE)]);
    assert_eq!(
        measure_clip(&clip, TimeSpan::new(5.0, 6.0), None),
        Err(TakeError::SpanOutsideAudio)
    );
}

// --- the speech span

/// Frames 10 ms apart, voiced and sounding where the ranges say.
fn frames(n: usize, voiced: &[(usize, usize)], sounding: &[(usize, usize)]) -> Vec<Frame> {
    let inside = |i: usize, ranges: &[(usize, usize)]| ranges.iter().any(|r| r.0 <= i && i < r.1);
    (0..n)
        .map(|i| Frame {
            time: round_ms(i as f64 * TIME_STEP),
            hz: inside(i, voiced).then_some(150.0),
            db: 60.0,
            sounding: inside(i, sounding),
        })
        .collect()
}

#[test]
fn the_speech_keeps_unvoiced_edges_and_drops_clicks() {
    // An /s/ before the voicing, a release after a short closure, and a click much later.
    let frames = frames(200, &[(50, 120)], &[(35, 120), (124, 128), (180, 186)]);
    assert_eq!(speech_span(&frames), Some(TimeSpan::new(0.35, 1.27)));
}

#[test]
fn a_long_silence_is_not_bridged() {
    let frames = frames(200, &[(50, 100)], &[(50, 100), (115, 120)]);
    assert_eq!(speech_span(&frames), Some(TimeSpan::new(0.5, 0.99)));
}

#[test]
fn without_voicing_the_speech_is_what_sounds() {
    let click_then_whisper = frames(100, &[], &[(10, 12), (30, 60)]);
    assert_eq!(
        speech_span(&click_then_whisper),
        Some(TimeSpan::new(0.3, 0.59))
    );
    let two_runs = frames(100, &[], &[(10, 20), (30, 60), (80, 82)]);
    assert_eq!(speech_span(&two_runs), Some(TimeSpan::new(0.1, 0.59)));
    assert_eq!(speech_span(&frames(100, &[], &[])), None);
    assert_eq!(speech_span(&[]), None);
}

#[test]
fn a_silence_inside_the_speech_is_a_pause() {
    let frames = frames(100, &[], &[(0, 20), (40, 50), (75, 100)]);
    assert_eq!(pauses(&frames), [TimeSpan::new(0.5, 0.74)]);
}

// --- the peak

#[test]
fn the_peak_falls_in_thirds() {
    let speech = TimeSpan::new(0.0, 1.0);
    for (position, place) in [
        (0.0, PeakPlace::Early),
        (0.32, PeakPlace::Early),
        (0.34, PeakPlace::Middle),
        (0.66, PeakPlace::Middle),
        (0.67, PeakPlace::Late),
        (1.0, PeakPlace::Late),
    ] {
        let voiced: Vec<(f64, f64)> = (0..=100)
            .map(|i| round_to(f64::from(i) * 0.01, 2))
            .map(|time| (time, -(time - position).abs() * 10.0))
            .collect();
        assert_eq!(peak(&voiced, speech).unwrap().place, place, "{position}");
    }
}

#[test]
fn a_one_frame_glitch_is_not_the_peak() {
    let mut voiced: Vec<(f64, f64)> = (0..100)
        .map(|i| (f64::from(i) * 0.01, 3.0 - 6.0 * f64::from(i) / 99.0))
        .collect();
    voiced[90].1 = 12.0;
    let peak = peak(&voiced, TimeSpan::new(0.0, 0.99)).unwrap();
    assert_eq!(peak.place, PeakPlace::Early);
}

#[test]
fn a_contour_reads_as_the_interface_expects() {
    let json = serde_json::to_value(ContourPoint {
        time: 0.5,
        hz: None,
        st: None,
        db: 40.1,
    })
    .unwrap();
    assert_eq!(json, serde_json::json!([0.5, null, null, 40.1]));
}
