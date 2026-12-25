//! Over USB: with "USB tethering" on, the phone is the gateway of a network of its own.
//! `docs/phone-link.md`, 5.2.
//!
//! Neither the name of the adapter nor its maker says that it is a phone. A network card asked
//! by mistake does not answer.

use std::time::Duration;

use super::{Adapter, Asked, Kind, Presence, Reach, Rhythm};
use crate::session::Transport;

pub(crate) const RHYTHM: Rhythm = Rhythm {
    first: Duration::from_secs(1),
    during: Duration::from_secs(30),
    then: Duration::from_secs(5),
};

/// How long the system may take to make the adapter of a phone. When all goes well it is a second,
/// or some more the first time, while it installs its driver.
pub(crate) const SETTLES: Duration = Duration::from_secs(10);

pub(crate) fn reach(adapter: &Adapter) -> Option<Reach> {
    let is_usb = matches!(adapter.kind, Kind::Usb { .. });
    let place = adapter.place.filter(|_| is_usb && is_up(adapter))?;
    Some(Reach {
        transport: Transport::Usb,
        adapter: adapter.id.clone(),
        place,
        whom: Asked::Gateway,
    })
}

/// A phone, by what it speaks, whose adapter does not appear. Seen on Windows 11 the first time
/// that a phone was connected: the device worked, the phone said that it was sharing its network,
/// and the adapter stayed "Not Present" until tethering was turned off and on.
pub(crate) fn is_missing(adapter: &Adapter) -> bool {
    adapter.kind == Kind::Usb { is_standard: true } && adapter.presence == Presence::Missing
}

fn is_up(adapter: &Adapter) -> bool {
    adapter.presence == Presence::Up
}
