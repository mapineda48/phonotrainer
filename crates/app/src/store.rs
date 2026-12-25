//! A finished analysis in its folder: the document, the audio it describes and what is made from
//! them.

use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use hound::{SampleFormat, WavSpec, WavWriter};
use pt_domain::{Analysis, Audio};
use serde::Serialize;
use tempfile::NamedTempFile;

use crate::report;

const DOCUMENT: &str = "analysis.json";
const REVIEW: &str = "review.json";
const REPORT: &str = "report.html";

/// The recordings kept next to a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Track {
    /// The recording as it was, for playback.
    Mix,
    /// The dialogue alone. Only when it was separated, and then it is what was analyzed.
    Dialogue,
}

impl Track {
    pub const fn file_name(self) -> &'static str {
        match self {
            Self::Mix => "audio.wav",
            Self::Dialogue => "audio_dialogue.wav",
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("could not read {}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{} is not an analysis", path.display())]
    NotAnAnalysis {
        path: PathBuf,
        source: serde_json::Error,
    },
    #[error("could not write {}", path.display())]
    Write { path: PathBuf, source: io::Error },
}

/// The folder of one analysis.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AnalysisFolder(PathBuf);

impl AnalysisFolder {
    /// The folder need not exist yet.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self(path.into())
    }

    pub fn document(&self) -> PathBuf {
        self.0.join(DOCUMENT)
    }

    pub fn track(&self, track: Track) -> PathBuf {
        self.0.join(track.file_name())
    }

    /// What a person said of the analysis: see [`crate::review`]. It is there once someone has.
    pub fn review(&self) -> PathBuf {
        self.0.join(REVIEW)
    }

    /// The page of the analysis, as [`Self::write_report`] last left it.
    pub fn report(&self) -> PathBuf {
        self.0.join(REPORT)
    }

    /// The document, whichever version wrote it.
    pub fn read(&self) -> Result<Analysis, StoreError> {
        let path = self.document();
        let json = match fs::read(&path) {
            Ok(json) => json,
            Err(source) => return Err(StoreError::Read { path, source }),
        };
        serde_json::from_slice(&json).map_err(|source| StoreError::NotAnAnalysis { path, source })
    }

    /// Starts a new analysis in this folder, which it creates. Until [`Draft::publish`] an
    /// earlier one stays as it is.
    pub(crate) fn draft(&self) -> Result<Draft<'_>, StoreError> {
        fs::create_dir_all(&self.0).map_err(writing(&self.0))?;
        Ok(Draft {
            folder: self,
            mix: None,
            dialogue: None,
        })
    }

    /// An earlier review is there until the new one is whole.
    pub(crate) fn write_review(&self, contents: &impl Serialize) -> io::Result<()> {
        let file = self.partial(REVIEW)?;
        write_json(&file, contents)?;
        file.persist(self.review())
            .map(drop)
            .map_err(io::Error::from)
    }

    /// Makes the page of the document that is here now, in the place of an earlier one, and says
    /// where it is.
    pub fn write_report(&self) -> Result<PathBuf, StoreError> {
        let page = report::render(&self.read()?);
        let path = self.report();
        self.partial(REPORT)
            .and_then(|mut file| file.write_all(page.as_bytes()).map(|()| file))
            .and_then(|file| file.persist(&path).map(drop).map_err(io::Error::from))
            .map_err(writing(&path))?;
        Ok(path)
    }

    fn partial(&self, file_name: &str) -> io::Result<NamedTempFile> {
        tempfile::Builder::new()
            .prefix(&format!("{file_name}."))
            .suffix(".partial")
            .tempfile_in(&self.0)
    }
}

fn writing(path: &Path) -> impl FnOnce(io::Error) -> StoreError {
    let path = path.to_owned();
    |source| StoreError::Write { path, source }
}

/// An analysis on its way into a folder, under temporary names. Dropped, it leaves nothing.
#[derive(Debug)]
pub(crate) struct Draft<'a> {
    folder: &'a AnalysisFolder,
    mix: Option<NamedTempFile>,
    dialogue: Option<NamedTempFile>,
}

impl Draft<'_> {
    /// Writes a track in 16 bits and leaves in `audio` exactly what the file holds, so that what
    /// is analyzed now and what is measured later from the file agree.
    pub(crate) fn keep(&mut self, track: Track, audio: &mut Audio) -> Result<(), StoreError> {
        let written = self
            .folder
            .partial(track.file_name())
            .and_then(|file| write_wav(&file, audio).map(|()| file))
            .map_err(writing(&self.folder.track(track)))?;
        *self.slot(track) = Some(written);
        Ok(())
    }

    /// Gives every file its name. The document goes in last, and an earlier one goes out first:
    /// a folder with a document always holds the audio that document was made from. If the disk
    /// fails halfway there is no document, rather than one that describes another audio.
    pub(crate) fn publish(mut self, analysis: &Analysis) -> Result<(), StoreError> {
        let path = self.folder.document();
        let document = self
            .folder
            .partial(DOCUMENT)
            .and_then(|file| write_json(&file, analysis).map(|()| file))
            .map_err(writing(&path))?;
        remove_if_there(&path).map_err(writing(&path))?;
        for track in [Track::Mix, Track::Dialogue] {
            let path = self.folder.track(track);
            match self.slot(track).take() {
                Some(file) => file.persist(&path).map(drop).map_err(io::Error::from),
                // Left by an earlier analysis: it would be played as the dialogue of this one.
                None => remove_if_there(&path),
            }
            .map_err(writing(&path))?;
        }
        document
            .persist(&path)
            .map(drop)
            .map_err(|error| writing(&path)(error.into()))
    }

    fn slot(&mut self, track: Track) -> &mut Option<NamedTempFile> {
        match track {
            Track::Mix => &mut self.mix,
            Track::Dialogue => &mut self.dialogue,
        }
    }
}

fn remove_if_there(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

fn write_json(file: &NamedTempFile, contents: &impl Serialize) -> io::Result<()> {
    let mut writer = io::BufWriter::new(file.as_file());
    serde_json::to_writer_pretty(&mut writer, contents)?;
    writer.into_inner()?.sync_all()
}

fn write_wav(file: &NamedTempFile, audio: &mut Audio) -> io::Result<()> {
    let spec = WavSpec {
        channels: 1,
        sample_rate: audio.sample_rate,
        bits_per_sample: 16,
        sample_format: SampleFormat::Int,
    };
    let as_io = |error| match error {
        hound::Error::IoError(error) => error,
        error => io::Error::other(error),
    };
    let mut writer = WavWriter::new(io::BufWriter::new(file.as_file()), spec).map_err(as_io)?;
    for sample in &mut audio.samples {
        let stored = to_16_bits(*sample);
        writer.write_sample(stored).map_err(as_io)?;
        *sample = f32::from(stored) / 32_768.0;
    }
    writer.finalize().map_err(as_io)?;
    file.as_file().sync_all()
}

/// The upper half of the sample in 32 bits, which is how libsndfile wrote the dialogue tracks of
/// the previous application: rounding to the nearest instead moves the last decimal of some
/// pitches. A sample that already comes from 16 bits is not altered.
fn to_16_bits(sample: f32) -> i16 {
    // The cast holds what is louder than the full scale at its limits.
    let wide = (sample * 2_147_483_648.0).round_ties_even() as i32;
    (wide >> 16) as i16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_track_holds_exactly_the_audio_that_is_analyzed() {
        let folder = tempfile::tempdir().unwrap();
        let folder = AnalysisFolder::new(folder.path().join("job"));
        let mut draft = folder.draft().unwrap();
        let step = 1.0 / 32_768.0;
        let mut audio = Audio {
            samples: vec![0.0, 0.25, 0.6 * step, -0.4 * step, 1.5, -1.5],
            sample_rate: 16_000,
        };
        draft.keep(Track::Mix, &mut audio).unwrap();
        assert_eq!(audio.samples, [0.0, 0.25, 0.0, -step, 1.0 - step, -1.0]);

        let written = draft.mix.as_ref().unwrap().path();
        let mut reader = hound::WavReader::open(written).unwrap();
        let stored: Vec<i16> = reader.samples().map(Result::unwrap).collect();
        assert_eq!(stored, [0, 8192, 0, -1, i16::MAX, i16::MIN]);
        assert_eq!(reader.spec().sample_rate, 16_000);
    }

    #[test]
    fn a_sample_that_comes_from_16_bits_is_not_altered() {
        for stored in i16::MIN..=i16::MAX {
            assert_eq!(to_16_bits(f32::from(stored) / 32_768.0), stored);
        }
    }

    #[test]
    fn the_report_is_always_of_the_document_that_is_there() {
        let files = tempfile::tempdir().unwrap();
        let folder = AnalysisFolder::new(files.path());
        assert!(matches!(
            folder.write_report(),
            Err(StoreError::Read { .. })
        ));
        fs::write(folder.report(), "of an earlier version").unwrap();
        let document = include_str!("../tests/pipeline/fixtures/oldest.json");
        for source in ["first.mp4", "second.mp4"] {
            let mut analysis: Analysis = serde_json::from_str(document).unwrap();
            source.clone_into(&mut analysis.meta.source);
            fs::write(folder.document(), serde_json::to_vec(&analysis).unwrap()).unwrap();
            assert_eq!(folder.write_report().unwrap(), folder.report());
            let page = fs::read_to_string(folder.report()).unwrap();
            assert_eq!(page, report::render(&analysis));
        }
        assert_eq!(fs::read_dir(files.path()).unwrap().count(), 2);
    }

    #[test]
    fn a_dropped_draft_leaves_nothing() {
        let folder = tempfile::tempdir().unwrap();
        let store = AnalysisFolder::new(folder.path());
        let mut audio = Audio {
            samples: vec![0.0; 100],
            sample_rate: 16_000,
        };
        let mut draft = store.draft().unwrap();
        draft.keep(Track::Dialogue, &mut audio).unwrap();
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        drop(draft);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
