//! What a command answers when it cannot do what it was asked.

use pt_app::{
    library::{LibraryError, NotReady, OpenError},
    store::StoreError,
};
use pt_domain::ports::PortError;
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
