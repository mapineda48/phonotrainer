//! Who is connected, and how: one current session per phone. `docs/phone-link.md`, 3.5.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tokio::sync::{Notify, watch};

use crate::{
    devices::DeviceId,
    session::{Order, SessionError, Transport},
};

#[derive(Default)]
pub(crate) struct Table {
    sessions: Mutex<Vec<Session>>,
    changes: watch::Sender<()>,
}

struct Session {
    device_id: DeviceId,
    transport: Transport,
    /// The others are ending.
    is_current: bool,
    orders: watch::Sender<Order>,
    /// Whenever something arrives from the phone.
    heard: Arc<Notify>,
}

/// The place of a session in the table, until it is dropped.
pub(crate) struct Seat {
    table: Arc<Table>,
    pub(crate) orders: watch::Receiver<Order>,
    pub(crate) heard: Arc<Notify>,
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut sessions = self.table.sessions();
        sessions.retain(|session| !Arc::ptr_eq(&session.heard, &self.heard));
        self.table.changes.send_replace(());
    }
}

impl Table {
    /// Told whenever a session begins or ends.
    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    /// Whether it makes sense to look for a phone over this transport.
    pub(crate) fn wants(&self, id: &DeviceId, transport: Transport) -> bool {
        self.transport(id).is_none_or(|current| transport > current)
    }

    pub(crate) fn transport(&self, id: &DeviceId) -> Option<Transport> {
        let sessions = self.sessions();
        let current = sessions.iter().find(|session| session.is_current_of(id))?;
        Some(current.transport)
    }

    /// Makes a new session the current one, unless the phone has a better one that is alive. To
    /// know it can take what a PING takes, twice: until it is sent and until it is given up.
    pub(crate) async fn enter(
        self: &Arc<Self>,
        id: &DeviceId,
        transport: Transport,
    ) -> Result<Seat, SessionError> {
        loop {
            let (heard, better) = {
                let mut sessions = self.sessions();
                let current = sessions
                    .iter_mut()
                    .find(|session| session.is_current_of(id));
                match current {
                    Some(better) if better.transport > transport => {
                        // From this moment on: what arrived before proves nothing.
                        let heard = Arc::clone(&better.heard).notified_owned();
                        (heard, better.orders.clone())
                    }
                    current => {
                        if let Some(old) = current {
                            old.is_current = false;
                            old.orders.send_replace(if old.transport == transport {
                                // Almost certainly dead already.
                                Order::Close
                            } else {
                                Order::Finish
                            });
                        }
                        return Ok(self.sit(&mut sessions, id, transport));
                    }
                }
            };
            tokio::select! {
                biased;
                () = better.closed() => {}
                () = heard => return Err(SessionError::Worse),
            }
        }
    }

    /// To every session of the phone, also those that are ending.
    pub(crate) fn order(&self, id: &DeviceId, order: Order) {
        for session in self
            .sessions()
            .iter()
            .filter(|session| session.device_id == *id)
        {
            session.orders.send_replace(order);
        }
    }

    fn sit(
        self: &Arc<Self>,
        sessions: &mut Vec<Session>,
        id: &DeviceId,
        transport: Transport,
    ) -> Seat {
        let (sender, orders) = watch::channel(Order::GoOn);
        let heard = Arc::new(Notify::new());
        sessions.push(Session {
            device_id: id.clone(),
            transport,
            is_current: true,
            orders: sender,
            heard: Arc::clone(&heard),
        });
        self.changes.send_replace(());
        Seat {
            table: Arc::clone(self),
            orders,
            heard,
        }
    }

    fn sessions(&self) -> MutexGuard<'_, Vec<Session>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Session {
    fn is_current_of(&self, id: &DeviceId) -> bool {
        self.is_current && self.device_id == *id
    }
}
