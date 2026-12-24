//! A learner records a phrase of a clip and sees the two pitches together.
//!
//! The recording lives in memory only: nothing here writes it.

#[cfg(test)]
mod tests;

use std::{io, path::PathBuf};

use hound::{SampleFormat, WavReader, WavSpec};
use pt_domain::{Analysis, Audio};
use pt_dsp::{
    Sound, TimeSpan,
    learner::{
        self, Comparison, PitchContour, Take, TakeError, check_span, clip_part, measure_excerpt,
        measure_take,
    },
};
use serde::Serialize;

use crate::store::{AnalysisFolder, StoreError, Track};

/// The pitch of a stretch of a clip.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct NativeContour {
    #[serde(flatten)]
    pub contour: PitchContour,
    /// What was measured: the dialogue alone if that is what was analyzed.
    #[cfg_attr(feature = "typescript", ts(type = "\"mix\" | \"dialogue\""))]
    pub audio: Track,
    /// The phrase the stretch belongs to, if any.
    pub segment: Option<usize>,
}

/// A recording of the learner next to the stretch it imitates.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[cfg_attr(feature = "typescript", derive(ts_rs::TS))]
pub struct TakeComparison {
    pub native: NativeContour,
    pub take: Take,
    pub comparison: Comparison,
}

#[derive(Debug, thiserror::Error)]
pub enum PracticeError {
    /// The stretch or the recording cannot be measured.
    #[error(transparent)]
    Take(#[from] TakeError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("this analysis has no audio to compare with")]
    NoAudio,
    #[error("could not read {}", path.display())]
    UnreadableAudio { path: PathBuf, source: hound::Error },
    #[error("{} is not a recording of one channel and 16 bits", path.display())]
    UnexpectedAudio { path: PathBuf },
}

impl PracticeError {
    /// A stable name for the interface, which chooses its own words for each.
    pub const fn code(&self) -> &'static str {
        match self {
            Self::Take(error) => error.code(),
            Self::NoAudio => "no_audio",
            Self::Store(_) | Self::UnreadableAudio { .. } | Self::UnexpectedAudio { .. } => {
                "internal"
            }
        }
    }
}

/// Measures a stretch of the clip of an analysis like a learner's recording.
pub fn contour(folder: &AnalysisFolder, span: TimeSpan) -> Result<NativeContour, PracticeError> {
    // Before anything is read from disk.
    check_span(span)?;
    let analysis = folder.read()?;
    let (mut recording, audio) = open(folder, &analysis)?;
    let turn = turn(&analysis, span);
    let contour = recording.measure(span, turn.map(|(_, turn)| turn))?;
    Ok(NativeContour {
        contour,
        audio,
        segment: turn.map(|(segment, _)| segment),
    })
}

/// Measures a learner's recording and puts it next to the stretch of the clip it imitates.
pub fn compare(
    folder: &AnalysisFolder,
    span: TimeSpan,
    take: &Audio,
) -> Result<TakeComparison, PracticeError> {
    check_span(span)?;
    let take = measure_take(take)?;
    let native = contour(folder, span)?;
    let comparison = learner::compare(&native.contour, &take.contour);
    Ok(TakeComparison {
        native,
        take,
        comparison,
    })
}

/// The phrase that shares the most time with a stretch, and the first of those that share as much.
fn turn(analysis: &Analysis, span: TimeSpan) -> Option<(usize, TimeSpan)> {
    let mut best = None;
    let mut most = 0.0;
    for (i, segment) in analysis.segments.iter().enumerate() {
        let shared = segment.end.min(span.end) - segment.start.max(span.start);
        if shared > most {
            most = shared;
            best = Some((i, TimeSpan::new(segment.start, segment.end)));
        }
    }
    best
}

/// The audio that was analyzed: the pitch of the document comes from it.
fn open(folder: &AnalysisFolder, analysis: &Analysis) -> Result<(Recording, Track), PracticeError> {
    let separation = analysis.meta.dialogue_separation.as_ref();
    if separation.is_some_and(|separation| separation.applied)
        && let Some(dialogue) = Recording::open(folder.track(Track::Dialogue))?
    {
        return Ok((dialogue, Track::Dialogue));
    }
    let mix = Recording::open(folder.track(Track::Mix))?.ok_or(PracticeError::NoAudio)?;
    Ok((mix, Track::Mix))
}

/// A track of an analysis, open on disk.
struct Recording {
    path: PathBuf,
    reader: WavReader<io::BufReader<std::fs::File>>,
}

impl Recording {
    /// `None` when there is no such file.
    fn open(path: PathBuf) -> Result<Option<Self>, PracticeError> {
        let reader = match WavReader::open(&path) {
            Ok(reader) => reader,
            Err(hound::Error::IoError(error)) if error.kind() == io::ErrorKind::NotFound => {
                return Ok(None);
            }
            Err(source) => return Err(PracticeError::UnreadableAudio { path, source }),
        };
        match reader.spec() {
            WavSpec {
                channels: 1,
                bits_per_sample: 16,
                sample_format: SampleFormat::Int,
                ..
            } => Ok(Some(Self { path, reader })),
            _ => Err(PracticeError::UnexpectedAudio { path }),
        }
    }

    /// Reads no more than it measures: a clip may last hours.
    fn measure(
        &mut self,
        span: TimeSpan,
        turn: Option<TimeSpan>,
    ) -> Result<PitchContour, PracticeError> {
        let rate = self.reader.spec().sample_rate;
        let part = clip_part(span, turn, rate, self.reader.duration() as usize)?;
        let start = part.start as f64 / f64::from(rate);
        let samples = self.samples(part.start, part.len()).map_err(|source| {
            let path = self.path.clone();
            PracticeError::UnreadableAudio { path, source }
        })?;
        let excerpt = Sound::starting_at(&samples, rate, start);
        Ok(measure_excerpt(&excerpt, span, turn)?)
    }

    fn samples(&mut self, start: usize, count: usize) -> hound::Result<Vec<f32>> {
        // A WAV file has fewer than 2^32 samples.
        self.reader.seek(u32::try_from(start).unwrap_or(u32::MAX))?;
        let samples = self.reader.samples::<i16>().take(count);
        samples
            .map(|sample| Ok(f32::from(sample?) / 32_768.0))
            .collect()
    }
}
