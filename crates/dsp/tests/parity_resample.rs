//! The resampler against torchaudio, on the dialogue that the previous application separated.
#![allow(clippy::unwrap_used, clippy::print_stderr)]

mod common;

use pt_dsp::resample::resample;

#[test]
fn separated_dialogue_is_resampled_as_torchaudio_does() {
    let Some(parity) = common::local("parity") else {
        return;
    };
    let mut compared = 0;
    for clip in std::fs::read_dir(parity.join("pipeline")).unwrap() {
        let folder = clip.unwrap().path().join("sep-on/separation");
        if !folder.is_dir() {
            continue;
        }
        let ours = resample(
            &common::npy_f32(&folder.join("speech_44k.npy")),
            44_100,
            16_000,
        );
        let ours = ours.unwrap();
        let theirs = common::npy_f32(&folder.join("speech_16k.npy"));
        assert_eq!(ours.len(), theirs.len());
        let worst = ours
            .iter()
            .zip(&theirs)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        eprintln!("{} samples, the worst off by {worst:.2e}", ours.len());
        // torchaudio computes the filter in single precision, and that is the whole difference:
        // a tenth of a step of 16-bit audio.
        assert!(worst < 5e-6, "off by {worst}");
        compared += 1;
    }
    assert!(compared > 0, "no separated clip in {parity:?}");
}
