//! Over Wi-Fi: a question to everybody on a network of the person, which only their phone
//! understands. `docs/phone-link.md`, 6.1 and 6.3.
//!
//! The phone is the one on Wi-Fi. The computer may be on the same network by cable.

use std::time::Duration;

use super::{Adapter, Asked, Kind, Presence, Reach, Rhythm};
use crate::{networks::Network, session::Transport};

pub(crate) const RHYTHM: Rhythm = Rhythm {
    first: Duration::from_secs(2),
    during: Duration::from_secs(60),
    then: Duration::from_secs(5),
};

/// The network of this adapter, if it can be one where people have their phones.
///
/// What speaks a network protocol of USB itself is most likely a phone that shares its own, and
/// asking the person about it would be asking about the cable in their hand. The few network cards
/// that do the same are used where the system says that the network is private.
pub(crate) fn network(adapter: &Adapter) -> Option<&Network> {
    let network = adapter.network.as_ref()?;
    let is_home = match adapter.kind {
        Kind::Wifi | Kind::Cable | Kind::Usb { is_standard: false } => true,
        Kind::Usb { is_standard: true } => network.is_private,
        Kind::Other => false,
    };
    (is_home && reach(adapter).is_some()).then_some(network)
}

/// Whether the network is approved is for the caller to know.
pub(crate) fn reach(adapter: &Adapter) -> Option<Reach> {
    // A network of two has nobody else to ask, and no address for everybody.
    let is_wide = |prefix: u8| (1..=30).contains(&prefix);
    let place = adapter
        .place
        .filter(|place| adapter.presence == Presence::Up && is_wide(place.address.prefix_len()))?;
    Some(Reach {
        transport: Transport::Wifi,
        adapter: adapter.id.clone(),
        place,
        whom: match adapter.kind {
            Kind::Usb { .. } => Asked::EverybodyElse,
            _ => Asked::Everybody,
        },
    })
}
