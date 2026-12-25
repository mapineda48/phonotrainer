//! Prints the phones pronounced in a recording, with their times.
//!
//! ```text
//! phones <model.safetensors> <media> [library of the GPU provider]
//! ```
//!
//! ffmpeg and ffprobe must be on the PATH. The recording goes through the network in one piece:
//! this is for phrases, not for films.
#![allow(clippy::print_stdout)]

use std::{error::Error, path::Path, time::Instant};

use pt_domain::{
    audio::ANALYSIS_RATE,
    ports::{MediaDecoder, PhoneRecognizer, Unmonitored},
};
use pt_media::Ffmpeg;
use pt_onnx::Wav2Vec2;
use pt_phonetics::timit::Vocabulary;

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [weights, media, gpu @ ..] = arguments.as_slice() else {
        return Err("see the comment at the top of this example".into());
    };
    let audio = Ffmpeg::new("ffmpeg", "ffprobe").decode_mono(
        Path::new(media),
        ANALYSIS_RATE,
        &Unmonitored,
    )?;
    let mut recognizer = Wav2Vec2::new(weights);
    if let [provider] = gpu {
        recognizer = recognizer.with_gpu(provider);
    }
    let vocabulary = Vocabulary::new(recognizer.labels())?;
    // The first call also loads the network.
    for run in ["loading and hearing", "hearing"] {
        let started = Instant::now();
        recognizer.emissions(&audio.samples)?;
        let elapsed = started.elapsed().as_secs_f64();
        println!("{run} {:.1} s: {elapsed:.2} s", audio.duration());
    }
    let emissions = recognizer.emissions(&audio.samples)?;
    for phone in vocabulary.decode(&emissions, 0.0)? {
        println!(
            "{:7.3} {:7.3}  {:4.2}  {}",
            phone.start, phone.end, phone.score, phone.phone
        );
    }
    Ok(())
}
