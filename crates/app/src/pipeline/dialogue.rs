//! Dialogue apart from music and effects, before anything listens to the recording.
//!
//! The phone recognizer reads a film score as phones, or as nothing. But an analysis of the
//! original mix is better than none, so whatever goes wrong here is noted in the document and
//! the analysis goes on without it. Only a cancellation stops it.

use std::{error::Error, iter::successors, path::Path, time::Instant};

use pt_domain::{
    Audio,
    analysis::DialogueSeparation,
    num::round_to,
    ports::{DialogueSeparator, Monitor, PortError},
};

use crate::store::{Draft, Track};

/// Longer recordings are analyzed as they are: the separator holds the whole track, at a higher
/// rate than any other engine, and three hours of it are what a laptop can spare.
const MAX_HOURS: f64 = 3.0;

/// The dialogue of `source`, kept in the draft too, or `None` when `mix` is all there is to
/// analyze. Either way, what the document says about it.
pub(super) fn separate(
    separator: Option<&mut (dyn DialogueSeparator + 'static)>,
    source: &Path,
    mix: &Audio,
    draft: &mut Draft<'_>,
    monitor: &dyn Monitor,
) -> Result<(Option<Audio>, DialogueSeparation), PortError> {
    let model = separator.as_ref().map(|s| s.model_id().to_owned());
    let started = Instant::now();
    match try_to_separate(separator, source, mix, draft, monitor) {
        Ok(dialogue) => {
            let report = DialogueSeparation {
                applied: true,
                model,
                audio: Some(Track::Dialogue.file_name().to_owned()),
                seconds: Some(round_to(started.elapsed().as_secs_f64(), 1)),
                error: None,
            };
            Ok((Some(dialogue), report))
        }
        Err(NotSeparated::Engine(PortError::Cancelled)) => Err(PortError::Cancelled),
        Err(reason) => {
            tracing::warn!(
                error = with_causes(&reason),
                "dialogue not separated: analyzing the original mix"
            );
            let report = DialogueSeparation {
                model,
                error: Some(reason.for_the_document()),
                ..not_asked_for()
            };
            Ok((None, report))
        }
    }
}

#[derive(Debug, thiserror::Error)]
enum NotSeparated {
    #[error("{minutes:.0} min of audio is past the {MAX_HOURS} h limit")]
    TooLong { minutes: f64 },
    #[error(transparent)]
    Engine(#[from] PortError),
}

impl NotSeparated {
    /// The document travels, also to a phone: where things are in this computer and what a
    /// program printed stay in the log.
    fn for_the_document(&self) -> String {
        match self {
            Self::TooLong { .. } => self.to_string(),
            Self::Engine(PortError::Unavailable { .. }) => NOT_INSTALLED.to_owned(),
            Self::Engine(PortError::Blocked { .. }) => BLOCKED.to_owned(),
            Self::Engine(_) => FAILED.to_owned(),
        }
    }
}

const NOT_INSTALLED: &str = "something it needs is not installed";
const BLOCKED: &str = "Windows did not let one of the tools run";
const FAILED: &str = "the separator failed";

/// Whether a document says this with our words. Older ones have those of what failed.
pub(crate) fn is_for_the_document(reason: &str) -> bool {
    let is_too_long = || {
        let limit = format!(" min of audio is past the {MAX_HOURS} h limit");
        let minutes = reason.strip_suffix(&*limit);
        minutes.is_some_and(|minutes| minutes.bytes().all(|digit| digit.is_ascii_digit()))
    };
    [NOT_INSTALLED, BLOCKED, FAILED].contains(&reason) || is_too_long()
}

pub(super) fn not_asked_for() -> DialogueSeparation {
    DialogueSeparation {
        applied: false,
        model: None,
        audio: None,
        seconds: None,
        error: None,
    }
}

fn try_to_separate(
    separator: Option<&mut (dyn DialogueSeparator + 'static)>,
    source: &Path,
    mix: &Audio,
    draft: &mut Draft<'_>,
    monitor: &dyn Monitor,
) -> Result<Audio, NotSeparated> {
    let separator = separator.ok_or_else(|| PortError::Unavailable {
        what: "the dialogue separator".to_owned(),
        reason: "it is not installed".to_owned(),
    })?;
    if mix.duration() > MAX_HOURS * 3600.0 {
        return Err(NotSeparated::TooLong {
            minutes: mix.duration() / 60.0,
        });
    }
    // From the media and not from `mix`, which lacks the upper band the separator relies on.
    let mut dialogue = separator.separate(source, monitor)?;
    draft
        .keep(Track::Dialogue, &mut dialogue)
        .map_err(|error| PortError::failed("the dialogue could not be kept", error))?;
    Ok(dialogue)
}

/// An error and what caused it, in one line.
fn with_causes(error: &(dyn Error + 'static)) -> String {
    let causes: Vec<String> = successors(Some(error), |&error| error.source())
        .map(ToString::to_string)
        .collect();
    causes.join(": ")
}

#[cfg(test)]
mod tests {
    use pt_domain::ports::Unmonitored;

    use super::*;
    use crate::store::AnalysisFolder;

    struct Echo;

    impl DialogueSeparator for Echo {
        fn model_id(&self) -> &str {
            "echo"
        }

        fn separate(&mut self, _: &Path, _: &dyn Monitor) -> Result<Audio, PortError> {
            Ok(Audio {
                samples: vec![0.5; 16],
                sample_rate: 16_000,
            })
        }
    }

    fn separate_a_mix_of(hours: usize) -> (Option<Audio>, DialogueSeparation) {
        let folder = tempfile::tempdir().unwrap();
        let folder = AnalysisFolder::new(folder.path());
        // One sample per second, to hold hours in little memory.
        let mix = Audio {
            samples: vec![0.0; hours * 3600],
            sample_rate: 1,
        };
        let mut draft = folder.draft().unwrap();
        separate(
            Some(&mut Echo),
            Path::new("clip.mp4"),
            &mix,
            &mut draft,
            &Unmonitored,
        )
        .unwrap()
    }

    #[test]
    fn a_recording_past_the_limit_is_analyzed_as_it_is() {
        let (dialogue, report) = separate_a_mix_of(3);
        assert!(dialogue.is_some() && report.applied);
        assert_eq!(report.audio.as_deref(), Some("audio_dialogue.wav"));

        let (dialogue, report) = separate_a_mix_of(4);
        assert!(dialogue.is_none() && !report.applied);
        assert_eq!(report.model.as_deref(), Some("echo"));
        assert_eq!(
            report.error.as_deref(),
            Some("240 min of audio is past the 3 h limit")
        );
        assert!(report.error.as_deref().is_some_and(is_for_the_document));
    }

    #[test]
    fn an_error_is_told_with_its_cause() {
        let error = PortError::failed("the model failed", "no memory left");
        assert_eq!(with_causes(&error), "the model failed: no memory left");
        let told = NotSeparated::from(error).for_the_document();
        assert_eq!(told, "the separator failed");
        assert!(is_for_the_document(&told));
        assert!(!is_for_the_document("no memory left"));
    }
}
