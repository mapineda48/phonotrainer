//! Transcribes 16 kHz mono WAV files and writes each transcript as JSON next to the others.
//!
//! ```text
//! transcribe <models directory> <output directory> <cpu | gpu index> <tiny|base|small|medium> <wav>...
//! ```
//!
//! With `gpus` as its only argument, lists the devices a Vulkan build can use.
#![allow(clippy::print_stdout)]

use std::{error::Error, fs, path::Path, time::Instant};

use pt_asr::{Compute, WhisperCpp, gpus};
use pt_domain::{
    Audio,
    job::WhisperModel,
    ports::{SpeechToText, Unmonitored},
};

fn main() -> Result<(), Box<dyn Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (models, output, device, model, files) = match arguments.as_slice() {
        [command] if command == "gpus" => {
            for gpu in gpus() {
                println!("{gpu:?}");
            }
            return Ok(());
        }
        [models, output, device, model, files @ ..] => (models, output, device, model, files),
        _ => return Err("see the comment at the top of this example".into()),
    };
    let compute = match device.as_str() {
        "cpu" => Compute::Cpu,
        index => Compute::Gpu(index.parse()?),
    };
    let model = [
        WhisperModel::Tiny,
        WhisperModel::Base,
        WhisperModel::Small,
        WhisperModel::Medium,
    ]
    .into_iter()
    .find(|known| known.key() == model)
    .ok_or("no such model")?;

    fs::create_dir_all(output)?;
    let mut engine = WhisperCpp::new(models, compute);
    for file in files {
        let audio = read(file)?;
        let started = Instant::now();
        let transcript = engine.transcribe(&audio, model, "en", &Unmonitored)?;
        let elapsed = started.elapsed().as_secs_f64();
        let name = Path::new(file).with_extension("json");
        let name = name.file_name().ok_or("not a file")?;
        fs::write(
            Path::new(output).join(name),
            serde_json::to_vec_pretty(&transcript)?,
        )?;
        println!(
            "{file}: {:.1} s of audio in {elapsed:.2} s",
            audio.duration()
        );
        for segment in &transcript.segments {
            println!(
                "  [{:.2} {:.2}] {}",
                segment.start, segment.end, segment.text
            );
        }
    }
    Ok(())
}

fn read(file: &str) -> Result<Audio, Box<dyn Error>> {
    let mut reader = hound::WavReader::open(file)?;
    let spec = reader.spec();
    if spec.channels != 1 || spec.bits_per_sample != 16 {
        return Err("only mono 16-bit files".into());
    }
    let samples = reader
        .samples::<i16>()
        .map(|sample| sample.map(|value| f32::from(value) / 32_768.0))
        .collect::<Result<_, _>>()?;
    Ok(Audio {
        samples,
        sample_rate: spec.sample_rate,
    })
}
