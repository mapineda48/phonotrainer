use std::time::Duration;

use hyper::{
    StatusCode,
    header::{HeaderValue, RETRY_AFTER},
};
use pt_domain::ports::phone_library::PhoneError;
use serde::Serialize;
use serde_json::{Map, Value};
use tokio::task::JoinError;

use crate::answer::{Answer, Refusal, json};

/// An answer that is not what was asked for: a [`Refusal`] or an error of the library, with what
/// the route adds to it.
#[derive(Debug)]
pub(super) struct Refused {
    status: StatusCode,
    content: Map<String, Value>,
    retry_after: Option<Duration>,
}

impl Refused {
    fn new(status: StatusCode, detail: String, code: Value) -> Self {
        let content = [("detail".into(), detail.into()), ("code".into(), code)];
        Self {
            status,
            content: content.into_iter().collect(),
            retry_after: None,
        }
    }

    pub(super) fn with(mut self, name: &str, value: impl Serialize) -> Self {
        let value = serde_json::to_value(value).unwrap_or_default();
        self.content.insert(name.into(), value);
        self
    }

    pub(super) fn saying(self, detail: &str) -> Self {
        self.with("detail", detail)
    }

    pub(super) fn retry_after(self, wait: Duration) -> Self {
        Self {
            retry_after: Some(wait),
            ..self
        }
    }
}

impl From<Refusal> for Refused {
    fn from(refusal: Refusal) -> Self {
        let code = serde_json::to_value(refusal).unwrap_or_default();
        Self::new(refusal.status(), refusal.detail().into(), code)
    }
}

impl From<PhoneError> for Refused {
    fn from(error: PhoneError) -> Self {
        use PhoneError::*;
        // `android/docs/server-contract.md`, 8.1.
        let status = match error {
            UnknownJob | UnknownRequest | UnknownArtifact => StatusCode::NOT_FOUND,
            InvalidRequest | InvalidUrl | RefusedAddress | UnsupportedType | InvalidOption => {
                StatusCode::BAD_REQUEST
            }
            CannotCheckLink => StatusCode::SERVICE_UNAVAILABLE,
            TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            NoSpace => StatusCode::INSUFFICIENT_STORAGE,
            NotOwnJob => StatusCode::FORBIDDEN,
            ArtifactNotReady | KeyConflict | AlreadyFinished | NotDeletable | NotRerunnable
            | LibraryChanged | NotFinished => StatusCode::CONFLICT,
            SourceGone => StatusCode::GONE,
            ServerError => StatusCode::INTERNAL_SERVER_ERROR,
        };
        Self::new(status, error.to_string(), error.code().into())
    }
}

/// What was being done for the phone panicked, or the program is closing.
impl From<JoinError> for Refused {
    fn from(_: JoinError) -> Self {
        Refusal::ServerError.into()
    }
}

impl From<Refused> for Answer {
    fn from(refused: Refused) -> Self {
        let mut answer = json(refused.status, &refused.content);
        if let Some(wait) = refused.retry_after {
            // Never sooner than it is worth.
            let seconds = wait.as_secs_f64().ceil() as u64;
            let headers = answer.headers_mut();
            headers.insert(RETRY_AFTER, HeaderValue::from(seconds.max(1)));
        }
        answer
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONTRACT: &str = include_str!("../../../../android/docs/server-contract.md");

    #[test]
    fn every_error_has_the_status_of_the_contract() {
        let refusals = [
            Refusal::RateLimited,
            Refusal::LengthRequired,
            Refusal::DifferentComputer,
            Refusal::UnknownUpload,
            Refusal::UploadBusy,
            Refusal::LengthMismatch,
            Refusal::ChecksumMismatch,
            Refusal::OffsetMismatch,
            Refusal::ChunkTooLarge,
            Refusal::InvalidRequest,
            Refusal::TooLarge,
            Refusal::UnknownRoute,
        ];
        let refused = PhoneError::ALL.map(Refused::from).into_iter();
        for refused in refused.chain(refusals.map(Refused::from)) {
            let code = refused.content["code"].as_str().unwrap();
            // The table gives this one with any 5xx.
            if code == "server_error" {
                assert_eq!(refused.status, StatusCode::INTERNAL_SERVER_ERROR);
                continue;
            }
            let row = CONTRACT
                .lines()
                .skip_while(|line| !line.starts_with("### 8.1"))
                .find(|line| {
                    let cells = line.split('|').nth(1);
                    cells.is_some_and(|codes| codes.contains(&format!("`{code}`")))
                });
            let status = row.unwrap().split('|').nth(2).unwrap().trim();
            assert_eq!(status, refused.status.as_str(), "{code}");
        }
    }
}
