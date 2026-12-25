use std::{f64::consts::TAU, fs, path::Path};

use hound::WavWriter;
use pt_domain::analysis::DialogueSeparation;
use tempfile::TempDir;

use super::*;
use crate::test_support::analysis;

const RATE: u32 = 16_000;

/// A voice that falls, `hz` high at its start, with silence around it.
fn voice(hz: f64, seconds: f64, silence: f64) -> Audio {
    let rate = f64::from(RATE);
    let mut phase = 0.0;
    let count = ((seconds + 2.0 * silence) * rate) as usize;
    let samples = (0..count).map(|i| {
        let time = i as f64 / rate - silence;
        if !(0.0..seconds).contains(&time) {
            return 0.0;
        }
        phase += TAU * hz * (1.0 - 0.3 * time / seconds) / rate;
        let harmonics = (1..=8).map(|h| (phase * f64::from(h)).sin() / f64::from(h));
        (0.2 * harmonics.sum::<f64>()) as f32
    });
    Audio {
        samples: samples.collect(),
        sample_rate: RATE,
    }
}

fn write(path: &Path, audio: &Audio, channels: u16) {
    let spec = WavSpec {
        channels,
        sample_rate: audio.sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::create(path, spec).unwrap();
    for sample in &audio.samples {
        writer.write_sample((sample * 32_767.0) as i16).unwrap();
    }
    writer.finalize().unwrap();
}

/// Two phrases, from 0 to 1.2 s and from 2 to 3 s.
struct Clip {
    _directory: TempDir,
    folder: AnalysisFolder,
}

impl Clip {
    fn new(separated: Option<bool>) -> Self {
        let directory = tempfile::tempdir().unwrap();
        let folder = AnalysisFolder::new(directory.path());
        let mut analysis = analysis("clip.wav");
        analysis.meta.dialogue_separation = separated.map(|applied| DialogueSeparation {
            applied,
            ..serde_json::from_str(r#"{"applied": false}"#).unwrap()
        });
        let json = serde_json::to_vec(&analysis).unwrap();
        fs::write(folder.document(), json).unwrap();
        write(&folder.track(Track::Mix), &voice(220.0, 3.0, 0.0), 1);
        Self {
            _directory: directory,
            folder,
        }
    }

    fn code(&self, span: (f64, f64)) -> &'static str {
        contour(&self.folder, TimeSpan::new(span.0, span.1))
            .unwrap_err()
            .code()
    }
}

#[test]
fn a_stretch_is_measured_from_the_part_of_the_file_that_holds_it() {
    let clip = Clip::new(None);
    let whole = {
        let mut reader = WavReader::open(clip.folder.track(Track::Mix)).unwrap();
        let samples = reader.samples::<i16>();
        let samples = samples.map(|v| f32::from(v.unwrap()) / 32_768.0).collect();
        Audio {
            samples,
            sample_rate: RATE,
        }
    };
    for (span, segment, turn) in [
        ((0.1, 0.9), Some(0), Some((0.0, 1.2))),
        ((2.1, 2.8), Some(1), Some((2.0, 3.0))),
        ((1.3, 1.9), None, None),
        // Past the end of the audio.
        ((2.5, 3.4), Some(1), Some((2.0, 3.0))),
    ] {
        let span = TimeSpan::new(span.0, span.1);
        let turn = turn.map(|(start, end)| TimeSpan::new(start, end));
        let ours = contour(&clip.folder, span).unwrap();
        assert_eq!(ours.segment, segment);
        assert_eq!(ours.audio, Track::Mix);
        assert_eq!(
            ours.contour,
            learner::measure_clip(&whole, span, turn).unwrap()
        );
        assert!(ours.contour.median_hz.is_some());
    }
}

#[test]
fn the_phrase_is_the_one_that_shares_the_most() {
    let analysis = analysis("clip.wav");
    let segment = |start, end| turn(&analysis, TimeSpan::new(start, end)).map(|(i, _)| i);
    assert_eq!(segment(1.0, 2.5), Some(1));
    assert_eq!(segment(0.5, 2.5), Some(0));
    // 0.25 s of each.
    assert_eq!(segment(0.95, 2.25), Some(0));
    assert_eq!(segment(1.2, 2.0), None);
}

#[test]
fn the_dialogue_is_measured_when_it_was_analyzed() {
    let dialogue = voice(110.0, 3.0, 0.0);
    let span = TimeSpan::new(0.1, 1.0);
    for (separated, expected) in [
        (Some(true), Track::Dialogue),
        // Left there by something else: this analysis did not read it.
        (Some(false), Track::Mix),
        (None, Track::Mix),
    ] {
        let clip = Clip::new(separated);
        write(&clip.folder.track(Track::Dialogue), &dialogue, 1);
        let measured = contour(&clip.folder, span).unwrap();
        assert_eq!(measured.audio, expected);
        let median = measured.contour.median_hz.unwrap();
        assert_eq!(median < 150.0, expected == Track::Dialogue, "{median}");
    }
    // Deleted to save space.
    let measured = contour(&Clip::new(Some(true)).folder, span).unwrap();
    assert_eq!(measured.audio, Track::Mix);
}

#[test]
fn a_take_is_put_next_to_the_clip() {
    let clip = Clip::new(None);
    let span = TimeSpan::new(0.1, 1.1);
    let files = || fs::read_dir(clip._directory.path()).unwrap().count();
    let before = files();
    let take = voice(330.0, 1.0, 0.4);
    let compared = compare(&clip.folder, span, &take).unwrap();
    assert_eq!(compared.native, contour(&clip.folder, span).unwrap());
    assert_eq!(compared.take, measure_take(&take).unwrap());
    let expected = learner::compare(&compared.native.contour, &compared.take.contour);
    assert_eq!(compared.comparison, expected);
    assert!(!compared.comparison.observations.is_empty());
    assert_eq!(files(), before);

    let json = serde_json::to_value(&compared).unwrap();
    assert_eq!(json["native"]["audio"], "mix");
    assert_eq!(json["native"]["segment"], 0);
    assert!(json["native"]["track"].is_array() && json["take"]["duration_s"].is_number());
}

#[test]
fn what_cannot_be_measured_has_a_code() {
    let clip = Clip::new(None);
    for span in [
        (1.0, 1.0),
        (2.0, 1.0),
        (-1.0, 1.0),
        (0.0, 31.0),
        (0.5, 0.52),
        (5.0, 6.0),
        (f64::NAN, 1.0),
    ] {
        assert_eq!(clip.code(span), "bad_span", "{span:?}");
    }
    let compared = |take: &Audio| {
        let span = TimeSpan::new(0.1, 1.1);
        compare(&clip.folder, span, take).unwrap_err().code()
    };
    assert_eq!(compared(&voice(200.0, 0.1, 0.0)), "too_short");
    assert_eq!(compared(&voice(200.0, 60.0, 0.0)), "too_long");
    assert_eq!(compared(&voice(200.0, 0.0, 0.5)), "no_voice");
    // The stretch is looked at first: it is what the interface can put right.
    let nothing = voice(200.0, 0.0, 0.5);
    let both = compare(&clip.folder, TimeSpan::new(2.0, 1.0), &nothing).unwrap_err();
    assert_eq!(both.code(), "bad_span");
}

#[test]
fn an_analysis_without_audio_has_nothing_to_compare_with() {
    let clip = Clip::new(Some(true));
    fs::remove_file(clip.folder.track(Track::Mix)).unwrap();
    assert_eq!(clip.code((0.1, 1.0)), "no_audio");
    fs::remove_file(clip.folder.document()).unwrap();
    assert_eq!(clip.code((0.1, 1.0)), "internal");
}

#[test]
fn a_damaged_recording_is_an_error() {
    let clip = Clip::new(None);
    let path = clip.folder.track(Track::Mix);
    let span = TimeSpan::new(2.1, 2.9);
    let whole = fs::read(&path).unwrap();
    for contents in [&b"RIFF"[..], &whole[..whole.len() / 2]] {
        fs::write(&path, contents).unwrap();
        let error = contour(&clip.folder, span).unwrap_err();
        assert!(
            matches!(error, PracticeError::UnreadableAudio { .. }),
            "{error:?}"
        );
        assert_eq!(error.code(), "internal");
    }
    write(&path, &voice(200.0, 3.0, 0.0), 2);
    let error = contour(&clip.folder, span).unwrap_err();
    assert!(
        matches!(error, PracticeError::UnexpectedAudio { .. }),
        "{error:?}"
    );
}
