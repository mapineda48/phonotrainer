//! How a phone is reached: the adapters of this computer, and where to ask on each.
//!
//! The computer never listens. It asks with a datagram, and calls whoever answers: over USB the
//! gateway of the network that the phone makes ([`usb`]), over Wi-Fi everybody on the networks of
//! the person ([`lan`]). What both share is here and in [`seeker`]; the real sockets are in
//! [`system`].

pub(crate) mod lan;
#[cfg(target_os = "linux")]
mod linux;
pub(crate) mod seeker;
pub(crate) mod system;
pub(crate) mod usb;
#[cfg(windows)]
mod windows;

use std::{
    fmt,
    future::Future,
    io,
    net::{Ipv4Addr, SocketAddrV4},
    time::Duration,
};

use netdev::ipnet::Ipv4Net;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::{
    networks::{Approval, Network},
    session::Transport,
};

/// What the transports need of the world, for the tests to make another one.
pub(crate) trait Outside: Send + Sync + 'static {
    type Datagrams: Datagrams;
    type Stream: AsyncRead + AsyncWrite + Send + Unpin + 'static;

    /// The adapters there are now. It blocks for a moment.
    fn look(&self) -> io::Result<Vec<Adapter>>;

    /// To ask from an address of this computer, and hear what is answered to it.
    fn open(&self, from: Ipv4Addr) -> impl Future<Output = io::Result<Self::Datagrams>> + Send;

    fn dial(
        &self,
        from: Ipv4Addr,
        to: SocketAddrV4,
    ) -> impl Future<Output = io::Result<Self::Stream>> + Send;
}

pub(crate) trait Datagrams: Send + Sync + 'static {
    fn send(
        &self,
        datagram: &[u8],
        to: SocketAddrV4,
    ) -> impl Future<Output = io::Result<()>> + Send;

    fn receive(
        &self,
        buffer: &mut [u8],
    ) -> impl Future<Output = io::Result<(usize, SocketAddrV4)>> + Send;
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Adapter {
    /// For the system. The same one while it is plugged.
    pub(crate) id: String,
    /// For the person.
    pub(crate) name: String,
    pub(crate) kind: Kind,
    pub(crate) presence: Presence,
    /// Nothing without an address or without a gateway.
    pub(crate) place: Option<Place>,
    /// The computer goes out to the internet through it.
    pub(crate) is_default: bool,
    /// Nothing when the system cannot tell it from another.
    pub(crate) network: Option<Network>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Wifi,
    Cable,
    /// A network over USB, with a cable at the other end or with a phone.
    Usb {
        /// It speaks a protocol for networks that belongs to USB itself. All phones do. Of the
        /// network cards, most have one of their maker's.
        is_standard: bool,
    },
    /// Of a virtual machine, of a VPN, or none of our business.
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Presence {
    Up,
    Down,
    /// The device is plugged and works, and the system has not made its adapter.
    Missing,
}

/// Where the computer is in a network.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct Place {
    /// Its address, and how much of it is the network's.
    pub(crate) address: Ipv4Net,
    pub(crate) gateway: Ipv4Addr,
}

impl fmt::Debug for Place {
    /// No address goes to a log.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Place")
    }
}

/// Somewhere to ask whether a phone is there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Reach {
    pub(crate) transport: Transport,
    pub(crate) adapter: String,
    pub(crate) place: Place,
    whom: Asked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Asked {
    Gateway,
    Everybody,
    /// The gateway may be a phone, and then it is not on a network but at the end of a cable.
    EverybodyElse,
}

impl Reach {
    /// The address of this computer that the phone sees.
    pub(crate) fn from(&self) -> Ipv4Addr {
        self.place.address.addr()
    }

    /// Where the question goes.
    pub(crate) fn to(&self) -> Ipv4Addr {
        match self.whom {
            Asked::Gateway => self.place.gateway,
            Asked::Everybody | Asked::EverybodyElse => self.place.address.broadcast(),
        }
    }

    /// Whether the question went to this address.
    pub(crate) fn asks(&self, address: Ipv4Addr) -> bool {
        let is_gateway = address == self.place.gateway;
        let network = self.place.address;
        let is_there = network.contains(&address)
            && ![network.addr(), network.network(), network.broadcast()].contains(&address);
        match self.whom {
            Asked::Gateway => is_gateway,
            Asked::Everybody => is_there,
            Asked::EverybodyElse => is_there && !is_gateway,
        }
    }

    pub(crate) fn rhythm(&self) -> Rhythm {
        match self.whom {
            Asked::Gateway => usb::RHYTHM,
            Asked::Everybody | Asked::EverybodyElse => lan::RHYTHM,
        }
    }
}

/// How often to ask: more at the beginning, when the person is likely to be waiting.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Rhythm {
    pub(crate) first: Duration,
    /// How long the beginning lasts.
    pub(crate) during: Duration,
    pub(crate) then: Duration,
}

impl Rhythm {
    /// After a question asked this long after the beginning.
    pub(crate) fn pause(self, since: Duration) -> Duration {
        if since < self.during {
            self.first
        } else {
            self.then
        }
    }
}

/// What the link thinks of an adapter, for whoever looks for the reason why a phone is not found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Survey {
    /// What the system calls it. Nothing when it is missing.
    pub name: String,
    /// A phone is plugged, and its adapter does not appear.
    pub is_missing: bool,
    /// The computer goes out to the internet through it.
    pub is_default: bool,
    /// Its gateway is asked whether it is a phone, if USB is on.
    pub over_usb: bool,
    /// Its network is asked for phones, if Wi-Fi is on and the person approves it. Of what they
    /// answered nothing is known here.
    pub over_wifi: Option<Approval>,
}

/// Looks at the adapters of this computer and sends nothing. It blocks for a moment.
pub fn survey() -> io::Result<Vec<Survey>> {
    let adapters = system::System.look()?;
    let survey = adapters.iter().map(|adapter| Survey {
        name: adapter.name.clone(),
        is_missing: usb::is_missing(adapter),
        is_default: adapter.is_default,
        over_usb: usb::reach(adapter).is_some(),
        over_wifi: lan::network(adapter).map(|network| {
            if network.is_private {
                Approval::Approved
            } else {
                Approval::Unanswered
            }
        }),
    });
    Ok(survey.collect())
}
