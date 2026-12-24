//! What a command answers when it cannot do what it was asked.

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
}

/// The one shape in which every command fails: `ApiError` in `web/src/api.ts`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, thiserror::Error)]
#[cfg_attr(test, derive(ts_rs::TS))]
#[error("{message}")]
pub(crate) struct CommandError {
    pub(crate) code: ErrorCode,
    pub(crate) message: String,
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
        Self {
            code,
            message: error.to_string(),
        }
    }
}

impl From<tauri::Error> for CommandError {
    fn from(error: tauri::Error) -> Self {
        Self {
            code: ErrorCode::Internal,
            message: error.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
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
            })
        );
    }
}
