//! The discovery keys of the phones, read once from the credential store: it is slow, and it may
//! ask the person to unlock it.

use std::{collections::HashMap, sync::Arc, time::Duration};

use tokio::{task::JoinSet, time::Instant};

use crate::{
    devices::{DeviceId, Devices, Phone},
    probe::Key,
};

/// Before asking again a store that refused.
const PATIENCE: Duration = Duration::from_secs(60);

#[derive(Default)]
pub(super) struct Keys {
    known: HashMap<DeviceId, Known>,
    reading: JoinSet<(DeviceId, State)>,
}

struct Known {
    /// Pairing a phone again gives it another key.
    paired_at: u64,
    state: State,
}

enum State {
    Reading,
    Read(Key),
    Lost,
    Refused { until: Instant },
}

impl Keys {
    /// Nothing while it is not known. Asking is what makes it known.
    pub(super) fn get(&mut self, devices: &Arc<Devices>, phone: &Phone) -> Option<Key> {
        match self.known.get(&phone.device_id) {
            Some(known) if known.paired_at == phone.paired_at => match &known.state {
                State::Read(key) => return Some(key.clone()),
                State::Refused { until } if *until <= Instant::now() => {}
                _ => return None,
            },
            _ => {}
        }
        let known = Known {
            paired_at: phone.paired_at,
            state: State::Reading,
        };
        self.known.insert(phone.device_id.clone(), known);
        let (devices, id) = (Arc::clone(devices), phone.device_id.clone());
        self.reading.spawn_blocking(move || {
            let state = match devices.discovery_key(&id) {
                Ok(Some(key)) => State::Read(key),
                Ok(None) => State::Lost,
                Err(error) => {
                    tracing::warn!(%error, device = id.short(), "a phone cannot be called");
                    State::Refused {
                        until: Instant::now() + PATIENCE,
                    }
                }
            };
            (id, state)
        });
        None
    }

    pub(super) fn is_lost(&self, phone: &Phone) -> bool {
        let known = self.known.get(&phone.device_id);
        known.is_some_and(|known| matches!(known.state, State::Lost))
    }

    /// Until one more is known. Forever if none is being read.
    pub(super) async fn next(&mut self) {
        match self.reading.join_next().await {
            Some(Ok((id, state))) => {
                if let Some(known) = self.known.get_mut(&id) {
                    known.state = state;
                }
            }
            Some(Err(_)) => {}
            None => std::future::pending().await,
        }
    }
}
