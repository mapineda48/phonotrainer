//! What is left of a request once it is answered.
//!
//! In HTTP/2 a computer that answers before it has read a request to its end has to say that it
//! wants no more of it, by resetting the stream. For OkHttp any reset means that the connection is
//! no longer good: what runs on it goes on, but the phone needs another session for the next
//! request (`docs/phone-link.md`, 3.4). So what is left is read and thrown away, unless it is so
//! much that another session costs less. The answer arrives either way: it goes before the reset,
//! which only happens when it has gone out whole.

use std::time::Duration;

use http_body_util::BodyExt as _;
use hyper::body::{Body as _, Incoming};
use tokio::time::timeout;

use super::MAX_CHUNK;

/// A piece of an upload whole, which is what a phone that keeps to the limits may be sending.
const WORTH_READING: u64 = MAX_CHUNK;
const PATIENCE: Duration = Duration::from_secs(120);

/// Reads what is left, away from the answer, or gives it up.
pub(crate) fn leave(mut body: Incoming) {
    if body.is_end_stream() {
        return;
    }
    // What a phone that does not say how much it sends has left is known when it has sent it.
    if body.size_hint().upper().unwrap_or(0) > WORTH_READING {
        return;
    }
    tokio::spawn(timeout(PATIENCE, async move {
        let mut read = 0;
        while let Some(Ok(frame)) = body.frame().await
            && read <= WORTH_READING
        {
            read += frame.data_ref().map_or(0, |bytes| bytes.len() as u64);
        }
    }));
}
