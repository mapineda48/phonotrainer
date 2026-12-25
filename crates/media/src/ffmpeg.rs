//! Decoding any media file to raw samples, and asking what a file holds.

use std::{
    ffi::OsString,
    fs::File,
    io::{self, Read},
    path::{Path, PathBuf},
    process::Command,
};

use pt_domain::{
    Audio,
    ports::{MediaDecoder, Monitor, PortError},
};
use serde::Deserialize;

use crate::process::{self, ToolError};

const FFMPEG: &str = "ffmpeg";
const FFPROBE: &str = "ffprobe";
/// The formats that hold what they play. The others (DASH, HLS, lists to join...) name files, and
/// ffmpeg knows a format by its content: a phone could send as `clip.mp4` a list that names
/// something else of this computer, and hear it. There are more here than extensions are accepted,
/// because many files have the extension of another format.
const SELF_CONTAINED: &str = "aac,ac3,aiff,amr,asf,au,avi,caf,eac3,flac,flv,matroska,\
                                         mov,mp3,mpeg,mpegts,ogg,wav,w64";
/// Bytes read from the pipe at a time: about 190 ms of 44.1 kHz stereo.
const BLOCK_BYTES: usize = 64 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error(transparent)]
    Tool(#[from] ToolError),
    #[error("cannot open {}", path.display())]
    Open {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{file} is not a media file this computer can read: {reason}")]
    Unreadable { file: String, reason: String },
    #[error("{file} has no audio")]
    NoAudio { file: String },
    /// Whoever was receiving the samples stopped the decoding.
    #[error(transparent)]
    Receiver(PortError),
}

impl From<MediaError> for PortError {
    fn from(error: MediaError) -> Self {
        match error {
            MediaError::Tool(error) => error.into(),
            MediaError::Receiver(error) => error,
            MediaError::Unreadable { .. } | MediaError::NoAudio { .. } => {
                Self::BadInput(error.to_string())
            }
            MediaError::Open { path, source } => {
                Self::failed(format!("cannot open {}", path.display()), source)
            }
        }
    }
}

/// What a media file holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MediaInfo {
    /// Seconds. Absent when neither the container nor its tracks say it.
    pub duration: Option<f64>,
    /// A cover picture is not video.
    pub has_video: bool,
    pub has_audio: bool,
}

#[derive(Clone, Debug)]
pub struct Ffmpeg {
    ffmpeg: PathBuf,
    ffprobe: PathBuf,
}

#[derive(Clone, Copy)]
enum Samples {
    S16,
    F32,
}

impl Ffmpeg {
    pub fn new(ffmpeg: impl Into<PathBuf>, ffprobe: impl Into<PathBuf>) -> Self {
        Self {
            ffmpeg: ffmpeg.into(),
            ffprobe: ffprobe.into(),
        }
    }

    pub fn probe(&self, media: &Path, monitor: &dyn Monitor) -> Result<MediaInfo, MediaError> {
        open(media)?;
        let mut command = Command::new(&self.ffprobe);
        command.args(probe_arguments(media));
        match process::output(FFPROBE, command, monitor) {
            Ok(json) => parse_probe(&json).map_err(|error| MediaError::Unreadable {
                file: file_name(media),
                reason: error.to_string(),
            }),
            Err(ToolError::Failed { stderr, .. }) => Err(MediaError::Unreadable {
                file: file_name(media),
                reason: stderr,
            }),
            Err(error) => Err(error.into()),
        }
    }

    /// Calls `on_block` with whole frames of raw samples, holding one block in memory.
    fn decode(
        &self,
        media: &Path,
        channels: u8,
        sample_rate: u32,
        samples: Samples,
        monitor: &dyn Monitor,
        mut on_block: impl FnMut(&[u8]) -> Result<(), PortError>,
    ) -> Result<(), MediaError> {
        open(media)?;
        let mut command = Command::new(&self.ffmpeg);
        command.args(decode_arguments(media, channels, sample_rate, samples));
        let mut decoded = false;
        let result = process::run(FFMPEG, command, monitor, |stdout| {
            let mut block = vec![0; BLOCK_BYTES];
            loop {
                let filled = fill(stdout, &mut block).map_err(|source| ToolError::Run {
                    tool: FFMPEG,
                    source,
                })?;
                if filled == 0 {
                    return Ok(());
                }
                decoded = true;
                on_block(&block[..filled]).map_err(MediaError::Receiver)?;
            }
        });
        match result {
            Ok(()) if decoded => Ok(()),
            Ok(()) => Err(MediaError::NoAudio {
                file: file_name(media),
            }),
            // ffmpeg says why only in prose, so ffprobe is asked what the file holds.
            Err(MediaError::Tool(ToolError::Failed { tool, code, stderr })) => {
                let info = self.probe(media, monitor)?;
                Err(if info.has_audio {
                    ToolError::Failed { tool, code, stderr }.into()
                } else {
                    MediaError::NoAudio {
                        file: file_name(media),
                    }
                })
            }
            Err(error) => Err(error),
        }
    }
}

impl MediaDecoder for Ffmpeg {
    fn decode_mono(
        &self,
        media: &Path,
        sample_rate: u32,
        monitor: &dyn Monitor,
    ) -> Result<Audio, PortError> {
        let mut samples = Vec::new();
        // Through 16 bits: these are the samples of the `audio.wav` written next to an analysis.
        self.decode(media, 1, sample_rate, Samples::S16, monitor, |bytes| {
            samples.extend(
                bytes
                    .as_chunks()
                    .0
                    .iter()
                    .map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32768.0),
            );
            Ok(())
        })?;
        Ok(Audio {
            samples,
            sample_rate,
        })
    }

    fn decode_stereo(
        &self,
        media: &Path,
        sample_rate: u32,
        monitor: &dyn Monitor,
        on_block: &mut dyn FnMut(&[f32]) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        let mut block = Vec::with_capacity(BLOCK_BYTES / 4);
        self.decode(media, 2, sample_rate, Samples::F32, monitor, |bytes| {
            block.clear();
            block.extend(bytes.as_chunks().0.iter().copied().map(f32::from_le_bytes));
            on_block(&block)
        })?;
        Ok(())
    }
}

/// Without `-map`, ffmpeg takes the audio track with the most channels, which is the one that both
/// the analysis and the separator must read.
fn decode_arguments(
    media: &Path,
    channels: u8,
    sample_rate: u32,
    samples: Samples,
) -> Vec<OsString> {
    let format = match samples {
        Samples::S16 => "s16le",
        Samples::F32 => "f32le",
    };
    let (channels, sample_rate) = (channels.to_string(), sample_rate.to_string());
    let mut arguments = input_options();
    arguments.extend(["-nostdin", "-i"].map(OsString::from));
    arguments.push(input(media));
    arguments.extend(
        [
            "-vn",
            "-ac",
            &channels,
            "-ar",
            &sample_rate,
            "-f",
            format,
            "pipe:1",
        ]
        .map(OsString::from),
    );
    arguments
}

fn probe_arguments(media: &Path) -> Vec<OsString> {
    let mut arguments = input_options();
    arguments.extend(
        [
            "-show_entries",
            "format=duration:stream=codec_type,duration:stream_disposition=attached_pic",
            "-of",
            "json",
            "-i",
        ]
        .map(OsString::from),
    );
    arguments.push(input(media));
    arguments
}

/// A media file may be a list that names others: it can reach neither them nor the network.
fn input_options() -> Vec<OsString> {
    [
        "-hide_banner",
        "-loglevel",
        "error",
        "-protocol_whitelist",
        "file,crypto,data",
        "-format_whitelist",
        SELF_CONTAINED,
    ]
    .map(OsString::from)
    .into()
}

/// With an explicit protocol, no file name is read as an option, a URL or the standard input.
fn input(media: &Path) -> OsString {
    let mut input = OsString::from("file:");
    input.push(media);
    input
}

#[derive(Deserialize)]
struct Probe {
    #[serde(default)]
    streams: Vec<ProbeStream>,
    format: Option<ProbeFormat>,
}

#[derive(Deserialize)]
struct ProbeFormat {
    duration: Option<String>,
}

#[derive(Deserialize)]
struct ProbeStream {
    codec_type: Option<String>,
    duration: Option<String>,
    disposition: Option<ProbeDisposition>,
}

#[derive(Deserialize)]
struct ProbeDisposition {
    #[serde(default)]
    attached_pic: u8,
}

fn parse_probe(json: &[u8]) -> Result<MediaInfo, serde_json::Error> {
    let probe: Probe = serde_json::from_slice(json)?;
    let seconds = |text: &Option<String>| {
        let seconds = text.as_deref()?.parse::<f64>().ok()?;
        (seconds.is_finite() && seconds >= 0.0).then_some(seconds)
    };
    let of_type = |kind: &'static str| {
        probe
            .streams
            .iter()
            .filter(move |stream| stream.codec_type.as_deref() == Some(kind))
    };
    let is_cover = |stream: &ProbeStream| {
        stream
            .disposition
            .as_ref()
            .is_some_and(|disposition| disposition.attached_pic != 0)
    };
    Ok(MediaInfo {
        duration: probe
            .format
            .as_ref()
            .and_then(|format| seconds(&format.duration))
            .or_else(|| {
                probe
                    .streams
                    .iter()
                    .filter_map(|stream| seconds(&stream.duration))
                    .reduce(f64::max)
            }),
        has_video: of_type("video").any(|stream| !is_cover(stream)),
        has_audio: of_type("audio").next().is_some(),
    })
}

/// Tells a file that is missing or locked from one that holds no media.
fn open(media: &Path) -> Result<(), MediaError> {
    match File::open(media) {
        Ok(_) => Ok(()),
        Err(source) => Err(MediaError::Open {
            path: media.to_owned(),
            source,
        }),
    }
}

fn file_name(media: &Path) -> String {
    media
        .file_name()
        .unwrap_or(media.as_os_str())
        .to_string_lossy()
        .into_owned()
}

/// Reads until `block` is full or the pipe ends, so that a block never splits a frame.
fn fill(source: &mut impl Read, block: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < block.len() {
        match source.read(&mut block[filled..]) {
            Ok(0) => break,
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(arguments: Vec<OsString>) -> String {
        let arguments: Vec<_> = arguments.iter().map(|a| a.to_string_lossy()).collect();
        arguments.join(" ")
    }

    #[test]
    fn a_file_name_is_never_an_option_nor_a_url() {
        for name in ["-y.mp4", "concat:a|b", "https://example.org/a.mp4", "-"] {
            let arguments = decode_arguments(Path::new(name), 1, 16_000, Samples::S16);
            let position = arguments.iter().position(|a| a == "-i").unwrap();
            assert_eq!(
                arguments[position + 1],
                OsString::from(format!("file:{name}"))
            );
            assert_eq!(
                *probe_arguments(Path::new(name)).last().unwrap(),
                OsString::from(format!("file:{name}"))
            );
        }
    }

    #[test]
    fn both_decodes_read_the_same_track() {
        let mono = text(decode_arguments(Path::new("a"), 1, 16_000, Samples::S16));
        let stereo = text(decode_arguments(Path::new("a"), 2, 44_100, Samples::F32));
        assert!(mono.ends_with("-i file:a -vn -ac 1 -ar 16000 -f s16le pipe:1"));
        assert!(stereo.ends_with("-i file:a -vn -ac 2 -ar 44100 -f f32le pipe:1"));
    }

    #[test]
    fn a_cover_picture_is_not_video() {
        let info = parse_probe(
            br#"{"streams": [
                {"codec_type": "audio", "duration": "12.5", "disposition": {"attached_pic": 0}},
                {"codec_type": "video", "duration": "12.6", "disposition": {"attached_pic": 1}}
            ], "format": {"duration": "12.55"}}"#,
        );
        assert_eq!(
            info.unwrap(),
            MediaInfo {
                duration: Some(12.55),
                has_video: false,
                has_audio: true
            }
        );
    }

    #[test]
    fn a_container_without_a_duration_lasts_as_long_as_its_longest_track() {
        let json = br#"{"streams": [
            {"codec_type": "video", "duration": "3.0"},
            {"codec_type": "audio", "duration": "N/A"},
            {"codec_type": "audio", "duration": "4.5"}], "format": {}}"#;
        let info = parse_probe(json).unwrap();
        assert_eq!(info.duration, Some(4.5));
        assert!(info.has_video && info.has_audio);
        assert_eq!(parse_probe(b"{}").unwrap().duration, None);
    }

    #[test]
    fn a_block_is_filled_across_short_reads() {
        struct Trickle(u8);
        impl Read for Trickle {
            fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
                if self.0 == 10 {
                    return Ok(0);
                }
                buffer[0] = self.0;
                self.0 += 1;
                Ok(1)
            }
        }
        let mut source = Trickle(0);
        let mut block = [0; 8];
        assert_eq!(fill(&mut source, &mut block).unwrap(), 8);
        assert_eq!(fill(&mut source, &mut block).unwrap(), 2);
        assert_eq!(fill(&mut source, &mut block).unwrap(), 0);
    }
}
