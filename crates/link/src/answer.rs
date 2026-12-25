//! What the computer answers: JSON, and the stable codes of
//! `android/docs/server-contract.md`, section 8.

use std::time::Duration;

use http_body_util::{BodyExt as _, Full, LengthLimitError, Limited, combinators::UnsyncBoxBody};
use hyper::{
    Response, StatusCode,
    body::{Body as HttpBody, Bytes},
    header::{CACHE_CONTROL, CONTENT_TYPE, HeaderValue},
};
use serde::{Serialize, de::DeserializeOwned};
use tokio::time::timeout;

/// Whole or in pieces. A handler that fails in the middle of one ends its stream with the error.
pub type Body = UnsyncBoxBody<Bytes, Box<dyn std::error::Error + Send + Sync>>;
pub type Answer = Response<Body>;

/// The limits of the contract, 4.7, for a request in JSON.
pub(crate) const JSON_LIMIT: usize = 16 * 1024;
const JSON_TIME: Duration = Duration::from_secs(10);

/// Why a request is refused. The phone acts on the code; the sentence is for whoever reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    DeviceRevoked,
    InvalidRequest,
    ServerError,
    TooLarge,
    UnknownRoute,
    /// Pairing: the proof is not of this code, or there is no code.
    CodeInvalid,
    CodeExpired,
    /// Pairing: too many starts.
    CodeLocked,
    /// Pairing: another phone used the code first.
    CodeUsed,
    /// Pairing: the person said no on the computer, or nothing in time.
    NotConfirmed,
    RateLimited,
    LengthRequired,
    /// Something to delete was named for another computer.
    DifferentComputer,
    /// Of the contract, this one has the status and no code.
    RangeNotSatisfiable,
    /// Uploads, from here on: there is no such upload.
    UnknownUpload,
    /// Another one is arriving, or there are too many without an end.
    UploadBusy,
    LengthMismatch,
    ChecksumMismatch,
    OffsetMismatch,
    ChunkTooLarge,
}

impl Refusal {
    pub(crate) fn status(self) -> StatusCode {
        match self {
            Self::InvalidRequest | Self::LengthMismatch => StatusCode::BAD_REQUEST,
            Self::UnknownRoute | Self::UnknownUpload => StatusCode::NOT_FOUND,
            Self::DifferentComputer | Self::UploadBusy | Self::OffsetMismatch => {
                StatusCode::CONFLICT
            }
            Self::LengthRequired => StatusCode::LENGTH_REQUIRED,
            Self::TooLarge | Self::ChunkTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::RangeNotSatisfiable => StatusCode::RANGE_NOT_SATISFIABLE,
            Self::ChecksumMismatch => StatusCode::UNPROCESSABLE_ENTITY,
            Self::RateLimited => StatusCode::TOO_MANY_REQUESTS,
            Self::ServerError => StatusCode::INTERNAL_SERVER_ERROR,
            Self::DeviceRevoked
            | Self::CodeInvalid
            | Self::CodeExpired
            | Self::CodeLocked
            | Self::CodeUsed
            | Self::NotConfirmed => StatusCode::FORBIDDEN,
        }
    }

    pub(crate) fn detail(self) -> &'static str {
        match self {
            Self::DeviceRevoked => "This phone was removed on the computer.",
            Self::InvalidRequest => "The request is not valid.",
            Self::ServerError => "The computer could not do it.",
            Self::TooLarge => "The request is too large.",
            Self::UnknownRoute => "There is nothing here.",
            Self::CodeInvalid => "The code is not valid.",
            Self::CodeExpired => "The code has expired.",
            Self::CodeLocked => "The code was tried too many times.",
            Self::CodeUsed => "This code was already used.",
            Self::NotConfirmed => "It was not confirmed on the computer.",
            Self::RateLimited => "That was asked too many times. Try again later.",
            Self::LengthRequired => "The request does not say how long it is.",
            Self::DifferentComputer => "That was meant for another computer.",
            Self::RangeNotSatisfiable => "The file has nothing from there on.",
            Self::UnknownUpload => "There is no such upload.",
            Self::UploadBusy => "Another file of this phone is arriving.",
            Self::LengthMismatch => "The file did not have the length that was declared.",
            Self::ChecksumMismatch => "The file did not arrive as it was sent.",
            Self::OffsetMismatch => "The upload goes on from another point.",
            Self::ChunkTooLarge => "The piece is larger than this computer accepts.",
        }
    }
}

impl From<Refusal> for Answer {
    fn from(code: Refusal) -> Self {
        #[derive(Serialize)]
        struct Refused {
            detail: &'static str,
            code: Refusal,
        }
        let detail = code.detail();
        json(code.status(), &Refused { detail, code })
    }
}

pub fn json(status: StatusCode, content: &impl Serialize) -> Answer {
    let Ok(text) = serde_json::to_vec(content) else {
        // Only a map whose keys are not texts, which would be an error of this program.
        return empty(StatusCode::INTERNAL_SERVER_ERROR);
    };
    let mut answer = Response::new(whole(text.into()));
    *answer.status_mut() = status;
    let headers = answer.headers_mut();
    let kind = "application/json; charset=utf-8";
    headers.insert(CONTENT_TYPE, HeaderValue::from_static(kind));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    answer
}

pub fn empty(status: StatusCode) -> Answer {
    let mut answer = Response::new(whole(Bytes::new()));
    *answer.status_mut() = status;
    answer
}

fn whole(content: Bytes) -> Body {
    Full::new(content)
        .map_err(|never| match never {})
        .boxed_unsync()
}

/// A small request in JSON.
pub(crate) async fn read_json<T, B>(body: B) -> Result<T, Refusal>
where
    T: DeserializeOwned,
    B: HttpBody<Data = Bytes, Error: Into<Box<dyn std::error::Error + Send + Sync>>>,
{
    let body = timeout(JSON_TIME, Limited::new(body, JSON_LIMIT).collect())
        .await
        .map_err(|_| Refusal::InvalidRequest)?
        .map_err(|error| {
            if error.is::<LengthLimitError>() {
                Refusal::TooLarge
            } else {
                Refusal::InvalidRequest
            }
        })?;
    // The reason stays here: it could quote what the phone sent.
    serde_json::from_slice(&body.to_bytes()).map_err(|_| Refusal::InvalidRequest)
}
