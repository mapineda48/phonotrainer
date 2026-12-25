//! The calls to phones that answered, from the first byte to the end of the session.

use std::{
    collections::HashMap,
    future::pending,
    net::{Ipv4Addr, SocketAddrV4},
    sync::Arc,
    time::Duration,
};

use tokio::{
    task::{self, AbortHandle, JoinSet},
    time::{Instant, timeout},
};

use crate::{
    devices::Standing,
    link::Link,
    pairing::Pairing,
    session::{SessionError, Transport},
    transport::{
        Outside, Reach,
        seeker::{Found, Whom},
    },
};

const DIAL_LIMIT: Duration = Duration::from_secs(5);
/// A phone that leaves sooner than this is as one that could not be called. Without a pause it
/// would be found and called again at once, and again, as fast as the network allows.
const BRIEF: Duration = Duration::from_secs(10);
/// After a first failure. It doubles with each one.
const PAUSE: Duration = Duration::from_secs(2);
const LONGEST_PAUSE: Duration = Duration::from_secs(60);

/// Who serves the stream.
pub(super) enum Host {
    Session(Link, Standing),
    Pairing(Pairing),
}

#[derive(Default)]
pub(super) struct Calls {
    tasks: JoinSet<Outcome>,
    open: HashMap<task::Id, Call>,
    failures: HashMap<(Whom, Ipv4Addr), Failure>,
}

pub(super) struct Call {
    pub(super) whom: Whom,
    pub(super) reach: Reach,
    address: Ipv4Addr,
    /// Whether it was a removed phone, called only to be told so.
    pub(super) standing: Standing,
    /// From then on, the list of sessions says whether it is worth anything.
    has_session: bool,
    began: Instant,
    task: AbortHandle,
}

impl Call {
    pub(super) fn is_brief(&self) -> bool {
        self.began.elapsed() < BRIEF
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Outcome {
    /// There was a session, however it ended.
    Session,
    /// The phone has a better one.
    Worse,
    /// This computer wanted its end.
    HungUp,
    Failed,
}

struct Failure {
    times: u32,
    until: Instant,
}

impl Calls {
    /// Calls who answered, unless it is being called there or it failed a moment ago.
    pub(super) fn call<O: Outside>(&mut self, outside: &Arc<O>, found: Found, host: Host) {
        let Found { reach, whom, at } = found;
        let address = *at.ip();
        let is_open = |call: &Call| call.whom == whom && call.address == address;
        let failure = self.failures.get(&(whom.clone(), address));
        if self.open.values().any(is_open)
            || failure.is_some_and(|failure| Instant::now() < failure.until)
        {
            return;
        }
        let standing = match &host {
            Host::Session(_, standing) => *standing,
            Host::Pairing(_) => Standing::Paired,
        };
        let outside = Arc::clone(outside);
        let (from, transport) = (reach.from(), reach.transport);
        let task = self.tasks.spawn(async move {
            let outcome = serve(&*outside, from, at, transport, host).await;
            outcome.unwrap_or(Outcome::Failed)
        });
        let call = Call {
            whom,
            reach,
            address,
            standing,
            has_session: false,
            began: Instant::now(),
            task: task.clone(),
        };
        self.open.insert(task.id(), call);
    }

    /// While a call may still become a session, its phone is not looked for in the same way nor in
    /// a worse one.
    pub(super) fn may_connect(&self, whom: &Whom, transport: Transport) -> bool {
        self.open.values().any(|call| {
            call.whom == *whom && !call.has_session && call.reach.transport >= transport
        })
    }

    /// Of a phone that is being paired, over something better. In the same way another one may be
    /// the right one.
    pub(super) fn is_pairing_better(&self, transport: Transport) -> bool {
        self.open
            .values()
            .any(|call| call.whom == Whom::Newcomer && call.reach.transport > transport)
    }

    pub(super) fn update(&mut self, link: &Link) {
        for call in self.open.values_mut() {
            if let Whom::Phone(id) = &call.whom {
                call.has_session |= link.transport(id) == Some(call.reach.transport);
            }
        }
    }

    /// Hangs up the others.
    pub(super) fn retain(&self, stays: impl Fn(&Call) -> bool) {
        for call in self.open.values().filter(|call| !stays(call)) {
            call.task.abort();
        }
    }

    /// Something changed: whoever failed may do better now.
    pub(super) fn forgive(&mut self) {
        self.failures.clear();
    }

    /// Until one ends. Forever if there is none.
    pub(super) async fn next(&mut self) -> (Call, Outcome) {
        loop {
            let (id, outcome) = match self.tasks.join_next_with_id().await {
                Some(Ok(ended)) => ended,
                Some(Err(error)) if error.is_cancelled() => (error.id(), Outcome::HungUp),
                Some(Err(error)) => (error.id(), Outcome::Failed),
                None => pending().await,
            };
            let Some(call) = self.open.remove(&id) else {
                continue;
            };
            let key = (call.whom.clone(), call.address);
            if outcome == Outcome::Failed || call.is_brief() {
                let times = self.failures.get(&key).map_or(0, |failure| failure.times);
                let pause = PAUSE.saturating_mul(2_u32.saturating_pow(times));
                let failure = Failure {
                    times: times + 1,
                    until: Instant::now() + pause.min(LONGEST_PAUSE),
                };
                self.failures.insert(key, failure);
            } else {
                self.failures.remove(&key);
            }
            return (call, outcome);
        }
    }

    pub(super) async fn hang_up(&mut self) {
        self.tasks.shutdown().await;
        self.open.clear();
    }
}

/// Nothing if the phone could not be reached.
async fn serve<O: Outside>(
    outside: &O,
    from: Ipv4Addr,
    to: SocketAddrV4,
    transport: Transport,
    host: Host,
) -> Option<Outcome> {
    let dialed = timeout(DIAL_LIMIT, outside.dial(from, to)).await;
    let Ok(Ok(stream)) = dialed else {
        tracing::debug!(?transport, "a phone answered and could not be called");
        return None;
    };
    let served = match host {
        Host::Session(link, _) => link.serve(stream, transport).await,
        Host::Pairing(pairing) => pairing.serve(stream, transport).await,
    };
    match served {
        Ok(()) | Err(SessionError::Lost(_)) => Some(Outcome::Session),
        Err(SessionError::Worse) => Some(Outcome::Worse),
        Err(error) => {
            tracing::debug!(?transport, %error, "a phone was called in vain");
            None
        }
    }
}
