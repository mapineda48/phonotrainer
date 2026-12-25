//! Writes the dialogue of any media file as a 16 kHz mono WAV.
//!
//! ```text
//! separate <955717e8.safetensors> <media> <output.wav> [library of the GPU provider]
//! ```
//!
//! ffmpeg and ffprobe must be on the PATH.
#![allow(clippy::print_stdout, clippy::print_stderr)]

use std::{error::Error, path::Path, time::Instant};

use pt_domain::ports::{DialogueSeparator, Monitor};
use pt_media::{Ffmpeg, wav};
use pt_onnx::HtDemucs;

struct Percent;

impl Monitor for Percent {
    fn progress(&self, fraction: f32) {
        eprint!("\r{:3.0} %", fraction * 100.0);
    }

    fn is_cancelled(&self) -> bool {
        false
    }
}

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let [weights, media, output, gpu @ ..] = arguments.as_slice() else {
        return Err("see the comment at the top of this example".into());
    };
    let mut separator = HtDemucs::new(weights, Box::new(Ffmpeg::new("ffmpeg", "ffprobe")));
    if let [provider] = gpu {
        separator = separator.with_gpu(provider);
    }
    let started = Instant::now();
    let dialogue = separator.separate(Path::new(media), &Percent)?;
    let elapsed = started.elapsed().as_secs_f64();
    println!("\r{:.1} s of audio in {elapsed:.1} s", dialogue.duration());
    wav::write(Path::new(output), &dialogue)?;
    Ok(())
}
