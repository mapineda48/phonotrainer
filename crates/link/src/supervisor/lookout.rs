//! Watches the adapters, by asking for them again and again while there is a reason to.
//!
//! Every system can tell when they change, each in its own way and with its own surprises after a
//! sleep. Asking takes some 25 ms of Windows and cannot get stuck in the past.

use std::{io, sync::Arc, time::Duration};

use tokio::{
    task::{JoinHandle, spawn_blocking},
    time::{Instant, sleep_until},
};

use crate::{
    devices::WallClock,
    transport::{Adapter, Outside, Rhythm},
};

const RHYTHM: Rhythm = Rhythm {
    first: Duration::from_secs(2),
    during: Duration::from_secs(60),
    then: Duration::from_secs(5),
};
/// More time than this between two looks, and the computer was asleep.
const ASLEEP: u64 = 15;

pub(super) struct Lookout<O> {
    outside: Arc<O>,
    clock: WallClock,
    next: Instant,
    asking: Option<JoinHandle<io::Result<Vec<Adapter>>>>,
    /// By the time of day: other clocks may stop while the computer sleeps.
    last: Option<u64>,
}

pub(super) struct Sight {
    /// Nothing if the system did not say. What was known is still the best there is.
    pub(super) adapters: Option<Vec<Adapter>>,
    pub(super) was_asleep: bool,
}

impl<O: Outside> Lookout<O> {
    pub(super) fn new(outside: Arc<O>, clock: WallClock) -> Self {
        Self {
            outside,
            clock,
            next: Instant::now(),
            asking: None,
            last: None,
        }
    }

    /// There is no reason to look until [`Lookout::next`] is called again. Then, at once.
    pub(super) fn rest(&mut self) {
        self.next = Instant::now();
        self.asking = None;
        self.last = None;
    }

    /// `since` is when something changed. Nothing is lost if the future is dropped.
    pub(super) async fn next(&mut self, since: Instant) -> Sight {
        if self.asking.is_none() {
            sleep_until(self.next).await;
        }
        let asking = self.asking.get_or_insert_with(|| {
            let outside = Arc::clone(&self.outside);
            spawn_blocking(move || outside.look())
        });
        let adapters = asking.await;
        self.asking = None;
        self.next = Instant::now() + RHYTHM.pause(since.elapsed());
        let now = self.clock.now();
        let last = self.last.replace(now);
        let adapters = adapters.map_err(io::Error::other).flatten();
        if let Err(error) = &adapters {
            tracing::debug!(%error, "the adapters could not be read");
        }
        Sight {
            adapters: adapters.ok(),
            was_asleep: last.is_some_and(|last| now.saturating_sub(last) > ASLEEP),
        }
    }
}
