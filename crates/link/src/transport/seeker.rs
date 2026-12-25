//! Asks in one place for the phones that are missing, and says who answered.

use std::{
    future::pending,
    io,
    net::{Ipv4Addr, SocketAddrV4},
    sync::Arc,
    time::Duration,
};

use tokio::{
    sync::{mpsc, watch},
    time::{Instant, sleep_until},
};

use super::{Datagrams, Outside, Reach};
use crate::{
    devices::{DeviceId, WallClock},
    probe::{self, Here, Key, Nonce},
    secrets::random,
};

/// A question older than this has no answer. A phone that wakes up answers old ones too, and it
/// waits for a call only for a while after each.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Whom {
    Phone(DeviceId),
    /// The one that has read the code.
    Newcomer,
}

#[derive(Clone)]
pub(crate) struct Quest {
    /// The last time that something changed.
    pub(crate) since: Instant,
    pub(crate) whom: Vec<(Whom, Key)>,
}

/// Somebody who has the key said where to call.
#[derive(Debug)]
pub(crate) struct Found {
    pub(crate) reach: Reach,
    pub(crate) whom: Whom,
    pub(crate) at: SocketAddrV4,
}

struct Question {
    nonce: Nonce,
    whom: Whom,
    key: Key,
    asked_at: Instant,
}

/// Until nobody wants to know. The socket is opened with the first question, and again when it
/// breaks, which it does when the adapter goes away or the computer sleeps.
pub(crate) async fn seek<O: Outside>(
    outside: Arc<O>,
    clock: WallClock,
    reach: Reach,
    mut quest: watch::Receiver<Quest>,
    found: mpsc::UnboundedSender<Found>,
) {
    let mut socket = None;
    let mut questions: Vec<Question> = Vec::new();
    let mut last: Option<Instant> = None;
    let mut buffer = [0; probe::LONGEST];
    loop {
        let since = quest.borrow_and_update().since;
        let next = last.map_or_else(Instant::now, |last| {
            last + reach.rhythm().pause(last.saturating_duration_since(since))
        });
        tokio::select! {
            changed = quest.changed() => {
                if changed.is_err() {
                    return;
                }
            }
            () = sleep_until(next) => {
                // Not `next`: after a sleep of the computer, one question is enough.
                last = Some(Instant::now());
                questions.retain(Question::is_recent);
                let whom = quest.borrow().whom.clone();
                match ask(&*outside, &clock, &reach, socket.take(), whom, &mut questions).await {
                    Ok(open) => socket = Some(open),
                    Err(error) => {
                        tracing::debug!(kind = ?error.kind(), transport = ?reach.transport, "could not ask");
                    }
                }
            }
            heard = hear(socket.as_ref(), &mut buffer) => match heard {
                Ok((length, from)) => {
                    let answer = buffer.get(..length).unwrap_or_default();
                    if let Some((whom, at)) = check(answer, from, &reach, &mut questions) {
                        let reach = reach.clone();
                        let _ = found.send(Found { reach, whom, at });
                    }
                }
                Err(error) if is_silence(&error) => {}
                Err(_) => socket = None,
            },
        }
    }
}

impl Question {
    fn is_recent(&self) -> bool {
        self.asked_at.elapsed() < ANSWER_WITHIN
    }
}

async fn ask<O: Outside>(
    outside: &O,
    clock: &WallClock,
    reach: &Reach,
    socket: Option<O::Datagrams>,
    whom: Vec<(Whom, Key)>,
    questions: &mut Vec<Question>,
) -> io::Result<O::Datagrams> {
    let socket = match socket {
        Some(socket) => socket,
        None => outside.open(reach.from()).await?,
    };
    for (whom, key) in whom {
        let nonce = random().map_err(io::Error::other)?;
        let datagram = probe::probe(&key, &nonce, clock.now());
        let to = SocketAddrV4::new(reach.to(), probe::PORT);
        socket.send(&datagram, to).await?;
        questions.push(Question {
            nonce,
            whom,
            key,
            asked_at: Instant::now(),
        });
    }
    Ok(socket)
}

async fn hear<D: Datagrams>(
    socket: Option<&D>,
    buffer: &mut [u8],
) -> io::Result<(usize, SocketAddrV4)> {
    match socket {
        Some(socket) => socket.receive(buffer).await,
        None => pending().await,
    }
}

/// Nobody listens there: Windows says so on the socket that asked.
fn is_silence(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::ConnectionReset | io::ErrorKind::ConnectionRefused
    )
}

/// Each question admits one answer, so that a repeated one is nothing.
fn check(
    answer: &[u8],
    from: SocketAddrV4,
    reach: &Reach,
    questions: &mut Vec<Question>,
) -> Option<(Whom, SocketAddrV4)> {
    let address: Ipv4Addr = *from.ip();
    if !reach.asks(address) {
        return None;
    }
    let here = Here::read(answer)?;
    let place = questions
        .iter()
        .position(|question| question.nonce == *here.nonce && question.is_recent())?;
    let port = here.port(&questions.get(place)?.key)?;
    let question = questions.swap_remove(place);
    Some((question.whom, SocketAddrV4::new(address, port.get())))
}
