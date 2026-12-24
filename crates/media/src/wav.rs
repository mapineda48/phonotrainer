//! The 16-bit mono WAV files kept next to an analysis.

use std::{
    io::{self, BufWriter},
    path::Path,
};

use hound::{SampleFormat, WavReader, WavSpec, WavWriter};
use pt_domain::{Audio, ports::PortError};
use tempfile::NamedTempFile;

#[derive(Debug, thiserror::Error)]
pub enum WavError {
    #[error("the WAV file could not be read or written")]
    Io(#[from] io::Error),
    #[error("not a valid WAV file")]
    Invalid(#[source] hound::Error),
    #[error(
        "a 16-bit mono WAV file was expected, and this one has {channels} channels of {bits} bits"
    )]
    OtherFormat { channels: u16, bits: u16 },
    #[error("the audio is too long for a WAV file")]
    TooLong,
}

impl From<hound::Error> for WavError {
    fn from(error: hound::Error) -> Self {
        match error {
            hound::Error::IoError(error) => Self::Io(error),
            error => Self::Invalid(error),
        }
    }
}

impl From<WavError> for PortError {
    fn from(error: WavError) -> Self {
        match error {
            WavError::Io(source) => Self::failed("the WAV file could not be used", source),
            error => Self::BadInput(error.to_string()),
        }
    }
}

/// Writes `audio` under a temporary name in the same folder and then renames it, so that `path`
/// only ever holds a complete file.
pub fn write(path: &Path, audio: &Audio) -> Result<(), WavError> {
    // The sizes in the header are 32-bit and include the header.
    if audio.samples.len() > (u32::MAX as usize - 64) / 2 {
        return Err(WavError::TooLong);
    }
    let folder = match path.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    };
    let mut file = NamedTempFile::new_in(folder)?;
    let spec = WavSpec {
        channels: 1,
        sample_rate: audio.sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let mut writer = WavWriter::new(BufWriter::new(&mut file), spec)?;
    for &sample in &audio.samples {
        // The inverse of `read`: what was decoded to 16 bits is written back unchanged.
        writer.write_sample((sample * 32768.0).round_ties_even() as i16)?;
    }
    writer.finalize()?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    Ok(())
}

pub fn read(path: &Path) -> Result<Audio, WavError> {
    let mut reader = WavReader::open(path)?;
    let spec = reader.spec();
    if (spec.channels, spec.bits_per_sample, spec.sample_format) != (1, 16, SampleFormat::Int) {
        return Err(WavError::OtherFormat {
            channels: spec.channels,
            bits: spec.bits_per_sample,
        });
    }
    let samples = reader
        .samples::<i16>()
        .map(|sample| Ok(f32::from(sample?) / 32768.0))
        .collect::<Result<_, hound::Error>>()?;
    Ok(Audio {
        samples,
        sample_rate: spec.sample_rate,
    })
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn audio(samples: Vec<f32>) -> Audio {
        Audio {
            samples,
            sample_rate: 16_000,
        }
    }

    #[test]
    fn every_16_bit_value_survives_the_round_trip() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("todo ñ 東京.wav");
        let all = audio(
            (i16::MIN..=i16::MAX)
                .map(|value| f32::from(value) / 32768.0)
                .collect(),
        );
        write(&path, &all).unwrap();
        assert_eq!(read(&path).unwrap(), all);
    }

    #[test]
    fn samples_out_of_range_are_clipped() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("loud.wav");
        write(&path, &audio(vec![1.5, -1.5, 1.0])).unwrap();
        let top = f32::from(i16::MAX) / 32768.0;
        assert_eq!(read(&path).unwrap().samples, [top, -1.0, top]);
    }

    #[test]
    fn writing_replaces_the_file_and_leaves_nothing_else() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("audio.wav");
        fs::write(&path, "an older file").unwrap();
        write(&path, &audio(vec![0.25; 100])).unwrap();
        assert_eq!(read(&path).unwrap().samples.len(), 100);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_write_that_fails_keeps_the_previous_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("audio.wav");
        fs::create_dir(&path).unwrap();
        assert!(matches!(
            write(&path, &audio(vec![0.0])),
            Err(WavError::Io(_))
        ));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn other_formats_are_named_rather_than_misread() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("stereo.wav");
        let spec = WavSpec {
            channels: 2,
            sample_rate: 16_000,
            bits_per_sample: 24,
            sample_format: SampleFormat::Int,
        };
        WavWriter::create(&path, spec).unwrap().finalize().unwrap();
        assert!(matches!(
            read(&path),
            Err(WavError::OtherFormat {
                channels: 2,
                bits: 24
            })
        ));
        fs::write(&path, "not a WAV file").unwrap();
        assert!(matches!(read(&path), Err(WavError::Invalid(_))));
    }
}
