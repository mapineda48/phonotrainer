use super::*;
use crate::{
    TimeSpan,
    learner::{ContourPoint, Peak},
};

/// A contour with what the comparison reads; each test changes what it is about.
fn contour() -> PitchContour {
    PitchContour {
        start: 0.0,
        end: 1.0,
        speech: Some(TimeSpan::new(0.0, 1.0)),
        speech_s: Some(1.0),
        voiced_s: 1.0,
        median_hz: Some(150.0),
        f0_floor: 50.0,
        f0_ceiling: 800.0,
        range_st: Some(6.0),
        final_contour: Some(Contour::Falling),
        final_slope_st: None,
        peak: peak_at(PeakPlace::Early),
        pauses: Vec::new(),
        track: Vec::new(),
    }
}

fn peak_at(place: PeakPlace) -> Option<Peak> {
    Some(Peak {
        time: 0.0,
        position: 0.0,
        place,
        st: 3.0,
    })
}

fn speaking(start: f64, end: f64) -> PitchContour {
    PitchContour {
        speech: Some(TimeSpan::new(start, end)),
        speech_s: Some(round_ms(end - start)),
        ..contour()
    }
}

fn ending_in(contour_: Option<Contour>) -> PitchContour {
    PitchContour {
        final_contour: contour_,
        ..contour()
    }
}

fn with_range(st: Option<f64>) -> PitchContour {
    PitchContour {
        range_st: st,
        ..contour()
    }
}

fn pausing(times: usize) -> PitchContour {
    PitchContour {
        pauses: vec![TimeSpan::new(0.4, 0.7); times],
        ..contour()
    }
}

fn observation(native: &PitchContour, take: &PitchContour, key: ObservationKey) -> Observation {
    compare(native, take)
        .observations
        .into_iter()
        .find(|o| o.key == key)
        .unwrap()
}

#[test]
fn the_ending() {
    let of = |native, take| {
        let o = observation(&ending_in(native), &ending_in(take), ObservationKey::Ending);
        (o.kind, o.text)
    };
    let (falling, rising, flat) = (
        Some(Contour::Falling),
        Some(Contour::Rising),
        Some(Contour::Flat),
    );
    assert_eq!(
        of(falling, rising),
        (
            ObservationKind::Mismatch,
            "The original falls at the end; yours rises.".to_owned()
        )
    );
    assert_eq!(of(flat, flat).1, "Both stay level at the end.");
    assert_eq!(of(falling, falling).1, "Both fall at the end.");
    let (kind, text) = of(falling, None);
    assert_eq!(kind, ObservationKind::Unmeasured);
    assert!(text.contains("your take"));
}

#[test]
fn the_length() {
    use ObservationKind::*;
    for (seconds, kind) in [
        (1.0, Similar),
        (1.2, Similar),
        // Shown as 1.2×: the decision follows what is shown.
        (1.24, Similar),
        (1.26, Longer),
        (1.6, Longer),
        (0.86, Similar),
        (0.84, Shorter),
        (0.5, Shorter),
    ] {
        let o = observation(
            &speaking(0.0, 1.0),
            &speaking(0.0, seconds),
            ObservationKey::Length,
        );
        assert_eq!(o.kind, kind, "{seconds}");
        assert!((o.ratio.unwrap() - seconds).abs() <= 0.01);
    }
}

#[test]
fn the_length_reads_plainly() {
    let o = observation(
        &speaking(0.0, 0.8),
        &speaking(0.3, 1.58),
        ObservationKey::Length,
    );
    assert_eq!(
        o.text,
        "You took 1.6× as long: 1.28 s, against 0.80 s in the original."
    );
}

#[test]
fn the_pitch_range() {
    use ObservationKind::*;
    for (native, take, kind) in [
        (1.0, Some(1.8), Similar),
        (6.0, Some(3.0), Narrower),
        (6.0, Some(8.0), Similar),
        (1.0, Some(2.5), Similar),
        (6.0, Some(9.0), Wider),
        (6.0, None, Unmeasured),
    ] {
        let o = observation(
            &with_range(Some(native)),
            &with_range(take),
            ObservationKey::Range,
        );
        assert_eq!(o.kind, kind, "{native} {take:?}");
    }
}

#[test]
fn the_peak() {
    let of = |native: &PitchContour, take: &PitchContour| {
        observation(native, take, ObservationKey::Peak)
    };
    let peaking = |place| PitchContour {
        peak: peak_at(place),
        ..contour()
    };
    let level = PitchContour {
        peak: None,
        range_st: Some(1.0),
        ..contour()
    };
    let o = of(&contour(), &peaking(PeakPlace::Late));
    assert_eq!(o.kind, ObservationKind::Different);
    assert_eq!(
        o.text,
        "The original's pitch peaks early; yours peaks late."
    );
    let middle = peaking(PeakPlace::Middle);
    assert_eq!(
        of(&middle, &middle).text,
        "Both reach their highest pitch in the middle."
    );
    assert_eq!(
        of(&contour(), &level).text,
        "The original's pitch peaks early; yours stays fairly level."
    );
    assert_eq!(
        of(&contour(), &with_range(None)).kind,
        ObservationKind::Unmeasured
    );
}

#[test]
fn pauses_are_mentioned_only_when_they_differ() {
    let of = |native, take| {
        compare(&pausing(native), &pausing(take))
            .observations
            .into_iter()
            .find(|o| o.key == ObservationKey::Pauses)
    };
    let more = of(0, 1).unwrap();
    assert_eq!(more.kind, ObservationKind::More);
    assert_eq!(
        more.text,
        "You paused once inside it (0.31 s in all); the original runs straight through."
    );
    assert_eq!(of(1, 1), None);
    assert_eq!(
        of(2, 0).unwrap().text,
        "The original pauses twice; you ran straight through."
    );
}

fn track(seconds: f64, st: impl Fn(f64) -> Option<f64>) -> Vec<ContourPoint> {
    (0..=(seconds * 100.0).round() as usize)
        .map(|i| round_to(i as f64 * 0.01, 2))
        .map(|time| ContourPoint {
            time,
            hz: st(time).map(|_| 150.0),
            st: st(time).map(|v| round_to(v, 2)),
            db: 60.0,
        })
        .collect()
}

#[test]
fn the_overlay_stretches_the_take_uniformly() {
    // The clip speaks for one second and the take, twice as slow, from 0.5 to 2.5 s.
    let native = PitchContour {
        track: track(1.0, |t| Some(t * 4.0)),
        ..contour()
    };
    let take = PitchContour {
        track: track(3.0, |t| Some((t - 0.5) * 2.0)),
        ..speaking(0.5, 2.5)
    };
    let result = compare(&native, &take);
    assert_eq!(result.time_scale, Some(2.0));
    assert_eq!(result.overlay.len(), 101);
    for point in &result.overlay {
        assert!((point.native_st.unwrap() - point.x * 4.0).abs() <= 0.02);
        assert!((point.take_st.unwrap() - point.x * 4.0).abs() <= 0.05);
    }
}

#[test]
fn unvoiced_stretches_stay_empty_in_the_overlay() {
    let native = PitchContour {
        track: track(1.0, |_| Some(0.0)),
        ..contour()
    };
    let take = PitchContour {
        track: track(1.0, |t| (!(0.4..=0.6).contains(&t)).then_some(0.0)),
        ..contour()
    };
    let gaps: Vec<f64> = compare(&native, &take)
        .overlay
        .iter()
        .filter(|p| p.take_st.is_none())
        .map(|p| p.x)
        .collect();
    assert!(!gaps.is_empty());
    assert!(gaps.iter().all(|x| (0.39..=0.61).contains(x)));
}

#[test]
fn no_overlay_without_speech() {
    let silent = PitchContour {
        speech: None,
        speech_s: None,
        ..contour()
    };
    let result = compare(&contour(), &silent);
    assert!(result.overlay.is_empty());
    assert_eq!(result.time_scale, None);
    let length = observation(&contour(), &silent, ObservationKey::Length);
    assert_eq!(length.kind, ObservationKind::Unmeasured);
}

#[test]
fn nothing_in_the_comparison_is_a_score() {
    let take = PitchContour {
        final_contour: Some(Contour::Rising),
        peak: peak_at(PeakPlace::Late),
        ..contour()
    };
    let text = serde_json::to_string(&compare(&contour(), &take))
        .unwrap()
        .to_lowercase();
    for word in [
        "score", "correct", "wrong", "error", "accuracy", "percent", "grade",
    ] {
        assert!(!text.contains(word), "{word}");
    }
}

#[test]
fn an_observation_reads_as_the_interface_expects() {
    let json = serde_json::to_value(observation(
        &pausing(0),
        &pausing(1),
        ObservationKey::Pauses,
    ))
    .unwrap();
    assert_eq!(json["key"], "pauses");
    assert_eq!(json["kind"], "more");
    assert_eq!((&json["native"], &json["take"]), (&0.into(), &1.into()));
    let level = with_range(Some(1.0));
    let level = PitchContour {
        peak: None,
        ..level
    };
    let json = serde_json::to_value(observation(&level, &contour(), ObservationKey::Peak)).unwrap();
    assert_eq!(
        (&json["native"], &json["take"]),
        (&"level".into(), &"early".into())
    );
}
