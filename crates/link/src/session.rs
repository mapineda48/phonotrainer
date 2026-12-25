//! One connection: HTTP/2 inside TLS, from its first request to its end.
//! `docs/phone-link.md`, 3.3.

use std::{convert::Infallible, future::Future, io, pin::pin, sync::Arc, time::Duration};

use hyper::{Request, body::Incoming, server::conn::http2, service::service_fn};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use serde::Serialize;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Notify, watch},
    time::{Instant, sleep_until, timeout},
};
use tokio_util::io::InspectReader;

use crate::answer::Answer;

/// Of silence, before asking whether the phone is there, and then for its answer.
const PING: Duration = Duration::from_secs(5);
/// Without a byte from the phone. The PINGs notice most losses, but they begin with HTTP/2 and not
/// with TLS, and when one fails the goodbye waits behind whatever is being written.
const SILENCE: Duration = PING.saturating_mul(2);
/// For short requests to end, once the phone knows that there will be no more.
pub(crate) const GRACE: Duration = Duration::from_secs(10);

/// How the bytes arrive. From the worst to the best.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Transport {
    Remote,
    Wifi,
    Usb,
}

/// Why there was no session, or why it ended before its time.
#[derive(Debug, thiserror::Error)]
pub enum SessionError {
    #[error("too many handshakes are unfinished")]
    Busy,
    #[error("the handshake took too long")]
    Slow,
    /// Among the reasons, that the phone is not one of ours.
    #[error("the handshake failed")]
    Handshake(#[source] io::Error),
    #[error("the phone does not speak HTTP/2")]
    NotHttp2,
    #[error("the phone is not paired")]
    Stranger,
    #[error("the phone has a session over a better transport")]
    Worse,
    #[error("pairing needs the phone to be here")]
    Away,
    /// Also when the phone stopped answering, or left without saying goodbye.
    #[error("the session was lost")]
    Lost(#[source] Option<hyper::Error>),
}

/// What the computer decides about a connection that is open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Order {
    GoOn,
    /// Tell the phone that there will be no more, and let it end what it started.
    Finish,
    Close,
}

/// Until the phone leaves, an order ends it, or it is lost. Whatever a handler was doing for the
/// connection ends with it. `heard` is told whenever something arrives.
pub(crate) async fn serve<S, A, F>(
    stream: S,
    requests_at_once: u32,
    heard: Arc<Notify>,
    mut orders: watch::Receiver<Order>,
    answer: A,
) -> Result<(), SessionError>
where
    S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    A: Fn(Request<Incoming>) -> F,
    F: Future<Output = Answer> + Send + 'static,
{
    let hears = Arc::clone(&heard);
    let stream = InspectReader::new(stream, move |bytes: &[u8]| {
        if !bytes.is_empty() {
            hears.notify_waiters();
        }
    });
    let silence = async { while timeout(SILENCE, heard.notified()).await.is_ok() {} };
    let mut silence = pin!(silence);
    let service = service_fn(|request| {
        let answer = answer(request);
        async { Ok::<_, Infallible>(answer.await) }
    });
    let connection = http2::Builder::new(TokioExecutor::new())
        .timer(TokioTimer::new())
        .keep_alive_interval(PING)
        .keep_alive_timeout(PING)
        .max_concurrent_streams(requests_at_once)
        .serve_connection(TokioIo::new(stream), service);
    let mut connection = pin!(connection);
    let mut limit = None;
    loop {
        // An order given before this began counts too.
        match *orders.borrow_and_update() {
            Order::GoOn => {}
            Order::Finish if limit.is_some() => {}
            Order::Finish => {
                connection.as_mut().graceful_shutdown();
                limit = Some(Instant::now() + GRACE);
            }
            Order::Close => return Ok(()),
        }
        tokio::select! {
            ended = connection.as_mut() => return match ended {
                // The computer wanted its end: how the phone hung up does not matter.
                Err(_) if limit.is_some() => Ok(()),
                ended => ended.map_err(|error| SessionError::Lost(Some(error))),
            },
            Ok(()) = orders.changed() => {}
            () = silence.as_mut() => return Err(SessionError::Lost(None)),
            () = sleep_until(limit.unwrap_or_else(Instant::now)), if limit.is_some() => {
                return Ok(());
            }
        }
    }
}
