//! What a command answers when it cannot do what it was asked.

use std::error::Error;

use pt_app::{
    corpus::CorpusError,
    library::{LibraryError, NotReady, OpenError},
    practice::PracticeError,
    review::ReviewError,
    store::StoreError,
};
use pt_domain::ports::PortError;
use pt_dsp::learner::TakeError;
use serde::Serialize;

/// Why a command failed, for code to act on. The message is for people and may change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[serde(rename_all = "snake_case")]
pub(crate) enum ErrorCode {
    /// The user cancelled it.
    Cancelled,
    /// Something it needs is not installed or not downloaded yet.
    Unavailable,
    /// The system refuses to start one of the tools.
    Blocked,
    /// What it was given cannot be processed.
    BadInput,
    /// It should have worked.
    Internal,
    /// There is no such job, or it was deleted meanwhile.
    NotFound,
    /// This version makes no analyses, whatever is installed.
    NoEngines,
    /// The components in `CommandError::components` have to be installed first.
    MissingComponents,
    SourceMissing,
    NotMedia,
    NotALink,
    NotAnAnalysis,
    NotRerunnable,
    SourceGone,
    /// The disk could not be read or written.
    Storage,
    /// Another PhonoTrainer has the library open.
    LibraryInUse,
    /// The folder the user chose for the library is not there.
    LibraryMissing,
    /// The folder has other things in it.
    NotALibrary,
    /// Not while an analysis runs or waits.
    Busy,
    /// The index of the library cannot be used. The library can.
    CorpusUnavailable,
    /// There is something in the place of the review that is not one. It stays there.
    NotAReview,
    /// The stretch of the clip cannot be measured.
    BadSpan,
    /// The recording of the learner cannot be measured.
    NoVoice,
    TooShort,
    TooLong,
    /// The analysis has no sound to compare with.
    NoAudio,
}

/// The one shape in which every command fails: `ApiError` in `web/src/api.ts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[error("{message}")]
pub(crate) struct CommandError {
    pub(crate) code: ErrorCode,
    pub(crate) message: String,
    /// The ids of what has to be installed, with `missing_components`.
    pub(crate) components: Vec<String>,
}

impl CommandError {
    pub(crate) fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            components: Vec::new(),
        }
    }

    /// For a failure of the disk, whose details are for the log.
    pub(crate) fn storage(what: &'static str, error: &std::io::Error) -> Self {
        tracing::error!(%error, "{what}");
        Self::new(ErrorCode::Storage, what)
    }
}

/// The text of an error of the library, which begins and ends as part of a longer one, as the
/// sentence that the page shows.
fn sentence(error: &impl std::error::Error) -> String {
    let text = error.to_string();
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).chain(['.']).collect(),
        None => text,
    }
}

impl From<PortError> for CommandError {
    fn from(error: PortError) -> Self {
        let code = match error {
            PortError::Cancelled => ErrorCode::Cancelled,
            PortError::Unavailable { .. } => ErrorCode::Unavailable,
            PortError::Blocked { .. } => ErrorCode::Blocked,
            PortError::BadInput(_) => ErrorCode::BadInput,
            PortError::Failed { .. } => ErrorCode::Internal,
        };
        Self::new(code, error.to_string())
    }
}

impl From<LibraryError> for CommandError {
    fn from(error: LibraryError) -> Self {
        let code = match &error {
            LibraryError::NotFound => ErrorCode::NotFound,
            LibraryError::SourceMissing => ErrorCode::SourceMissing,
            LibraryError::NotMedia => ErrorCode::NotMedia,
            LibraryError::NotALink => ErrorCode::NotALink,
            LibraryError::NotAnAnalysis => ErrorCode::NotAnAnalysis,
            LibraryError::NotReady(NotReady::NoEngines) => ErrorCode::NoEngines,
            LibraryError::NotReady(NotReady::Missing(components)) => {
                return Self {
                    components: components.iter().map(|c| c.id.clone()).collect(),
                    ..Self::new(ErrorCode::MissingComponents, sentence(&error))
                };
            }
            LibraryError::NotRerunnable => ErrorCode::NotRerunnable,
            LibraryError::SourceGone => ErrorCode::SourceGone,
            LibraryError::Storage(source) => {
                tracing::error!(error = %source, "the library could not be written");
                ErrorCode::Storage
            }
        };
        Self::new(code, sentence(&error))
    }
}

impl From<OpenError> for CommandError {
    fn from(error: OpenError) -> Self {
        let code = match &error {
            OpenError::InUse => ErrorCode::LibraryInUse,
            OpenError::Folder(source) => {
                tracing::error!(error = %source, "the library could not be opened");
                ErrorCode::Storage
            }
        };
        Self::new(code, sentence(&error))
    }
}

impl From<StoreError> for CommandError {
    fn from(error: StoreError) -> Self {
        match &error {
            StoreError::Read { source, .. } => {
                Self::storage("The files of this analysis cannot be read.", source)
            }
            StoreError::Write { source, .. } => {
                Self::storage("The files of this analysis cannot be written.", source)
            }
            StoreError::NotAnAnalysis { source, .. } => {
                tracing::error!(error = %source, "{error}");
                LibraryError::NotAnAnalysis.into()
            }
        }
    }
}

impl From<CorpusError> for CommandError {
    fn from(error: CorpusError) -> Self {
        tracing::error!(source = error.source(), "{error}");
        Self::new(
            ErrorCode::CorpusUnavailable,
            format!("{} Your analyses are not affected.", sentence(&error)),
        )
    }
}

impl From<ReviewError> for CommandError {
    fn from(error: ReviewError) -> Self {
        match error {
            ReviewError::Store(error) => error.into(),
            ReviewError::NotAReview { ref source, .. } => {
                tracing::error!(error = %source, "{error}");
                Self::new(
                    ErrorCode::NotAReview,
                    "The file with the review of this analysis cannot be read. It stays as it is.",
                )
            }
            ReviewError::NoSuchWord { .. } => Self::new(
                ErrorCode::BadInput,
                "The analysis has changed since these words were chosen. Take another sample.",
            ),
        }
    }
}

impl From<PracticeError> for CommandError {
    fn from(error: PracticeError) -> Self {
        let code = match &error {
            PracticeError::Take(error) => match error {
                TakeError::SpanOrder
                | TakeError::SpanTooLong
                | TakeError::SpanTooShort
                | TakeError::SpanOutsideAudio => ErrorCode::BadSpan,
                TakeError::TooLong => ErrorCode::TooLong,
                TakeError::TooShort | TakeError::Analysis(_) => ErrorCode::TooShort,
                TakeError::NoVoice => ErrorCode::NoVoice,
            },
            PracticeError::NoAudio => ErrorCode::NoAudio,
            PracticeError::Store(_)
            | PracticeError::UnreadableAudio { .. }
            | PracticeError::UnexpectedAudio { .. } => {
                tracing::error!(source = error.source(), "{error}");
                return Self::new(
                    ErrorCode::Storage,
                    "The files of this analysis cannot be read.",
                );
            }
        };
        Self::new(code, sentence(&error))
    }
}

impl From<tauri::Error> for CommandError {
    fn from(error: tauri::Error) -> Self {
        Self::new(ErrorCode::Internal, error.to_string())
    }
}

#[cfg(test)]
mod tests {
    use pt_app::library::Component;

    use super::*;

    #[test]
    fn an_error_of_the_application_keeps_its_kind_and_its_words() {
        let error = CommandError::from(PortError::Unavailable {
            what: "ffmpeg".into(),
            reason: "it is not installed".into(),
        });
        assert_eq!(
            serde_json::to_value(error).unwrap(),
            serde_json::json!({
                "code": "unavailable",
                "message": "ffmpeg is not available: it is not installed",
                "components": [],
            })
        );
    }

    /// The page chooses its words by the code.
    #[test]
    fn what_is_wrong_with_a_recording_keeps_its_code() {
        for error in [
            PracticeError::Take(TakeError::SpanOutsideAudio),
            PracticeError::Take(TakeError::TooLong),
            PracticeError::Take(TakeError::TooShort),
            PracticeError::Take(TakeError::NoVoice),
            PracticeError::NoAudio,
        ] {
            let code = error.code();
            let error = serde_json::to_value(CommandError::from(error)).unwrap();
            assert_eq!(error["code"], code);
        }
    }

    #[test]
    fn what_is_missing_can_be_installed_from_the_error() {
        let component = Component {
            id: "yt-dlp".into(),
            name: "yt-dlp".into(),
            size: 1,
        };
        let missing = NotReady::Missing(vec![component]);
        let error = CommandError::from(LibraryError::NotReady(missing));
        assert_eq!(error.code, ErrorCode::MissingComponents);
        assert_eq!(error.components, ["yt-dlp"]);
        assert_eq!(
            error.message,
            "Some components have to be installed first: yt-dlp."
        );
    }
}
