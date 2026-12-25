//! The adapters and the sockets of this computer.

use std::{
    collections::HashSet,
    io,
    net::{Ipv4Addr, SocketAddr, SocketAddrV4},
};

use netdev::{
    Interface,
    interface::{state::OperState, types::InterfaceType},
};
use tokio::net::{TcpSocket, TcpStream, UdpSocket};

#[cfg(target_os = "linux")]
use super::linux as details;
#[cfg(windows)]
use super::windows as details;
use super::{Adapter, Datagrams, Kind, Outside, Place, Presence};

/// A device plugged into a USB port that is a network for the system.
pub(super) struct UsbDevice {
    /// The adapter that it has, or that it should have.
    pub(super) adapter: String,
    /// See [`Kind::Usb`].
    pub(super) is_standard: bool,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct System;

impl Outside for System {
    type Datagrams = UdpSocket;
    type Stream = TcpStream;

    fn look(&self) -> io::Result<Vec<Adapter>> {
        let interfaces = netdev::get_interfaces();
        // Every system has at least its loopback.
        if interfaces.is_empty() {
            return Err(io::Error::other("the system does not list its adapters"));
        }
        let usb = details::usb_devices(&interfaces)?;
        let mut networks = details::networks(&interfaces);
        let mut adapters: Vec<Adapter> = interfaces
            .iter()
            .map(|interface| Adapter {
                id: interface.name.clone(),
                name: name(interface),
                kind: kind(interface, &usb),
                presence: presence(interface.oper_state),
                place: place(interface),
                is_default: interface.default,
                network: networks.remove(&interface.name),
            })
            .collect();
        let listed: HashSet<&str> = interfaces.iter().map(|it| it.name.as_str()).collect();
        let missing = usb
            .iter()
            .filter(|it| !listed.contains(it.adapter.as_str()));
        adapters.extend(missing.map(|device| Adapter {
            id: device.adapter.clone(),
            name: String::new(),
            kind: Kind::Usb {
                is_standard: device.is_standard,
            },
            presence: Presence::Missing,
            place: None,
            is_default: false,
            network: None,
        }));
        Ok(adapters)
    }

    async fn open(&self, from: Ipv4Addr) -> io::Result<UdpSocket> {
        let socket = UdpSocket::bind((from, 0)).await?;
        socket.set_broadcast(true)?;
        Ok(socket)
    }

    async fn dial(&self, from: Ipv4Addr, to: SocketAddrV4) -> io::Result<TcpStream> {
        let socket = TcpSocket::new_v4()?;
        // Two networks can use the same addresses: the call goes out where the answer came in.
        socket.bind((from, 0).into())?;
        let stream = socket.connect(to.into()).await?;
        stream.set_nodelay(true)?;
        Ok(stream)
    }
}

impl Datagrams for UdpSocket {
    async fn send(&self, datagram: &[u8], to: SocketAddrV4) -> io::Result<()> {
        self.send_to(datagram, to).await.map(drop)
    }

    async fn receive(&self, buffer: &mut [u8]) -> io::Result<(usize, SocketAddrV4)> {
        match self.recv_from(buffer).await? {
            (length, SocketAddr::V4(from)) => Ok((length, from)),
            (_, SocketAddr::V6(_)) => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}

fn name(interface: &Interface) -> String {
    let name = interface.friendly_name.as_ref();
    name.unwrap_or(&interface.name).clone()
}

fn kind(interface: &Interface, usb: &[UsbDevice]) -> Kind {
    let device = usb.iter().find(|device| device.adapter == interface.name);
    match (interface.if_type, device) {
        (InterfaceType::Wireless80211, _) if details::is_hardware(interface) => Kind::Wifi,
        (InterfaceType::Ethernet, Some(device)) => Kind::Usb {
            is_standard: device.is_standard,
        },
        (InterfaceType::Ethernet, None) if details::is_hardware(interface) => Kind::Cable,
        _ => Kind::Other,
    }
}

fn presence(state: OperState) -> Presence {
    match state {
        // Some drivers of Linux do not say more.
        OperState::Up | OperState::Unknown => Presence::Up,
        OperState::NotPresent => Presence::Missing,
        _ => Presence::Down,
    }
}

/// An adapter can have several addresses: the one of the network where its gateway is.
fn place(interface: &Interface) -> Option<Place> {
    let gateways = &interface.gateway.as_ref()?.ipv4;
    gateways.iter().find_map(|gateway| {
        let address = interface.ipv4.iter().find(|net| net.contains(gateway))?;
        Some(Place {
            address: *address,
            gateway: *gateway,
        })
    })
}

/// Any other system can only be built: nothing is found there.
#[cfg(not(any(windows, target_os = "linux")))]
mod details {
    use std::collections::HashMap;

    use super::{Interface, UsbDevice, io};
    use crate::networks::Network;

    pub(super) fn usb_devices(_: &[Interface]) -> io::Result<Vec<UsbDevice>> {
        Ok(Vec::new())
    }

    pub(super) fn is_hardware(_: &Interface) -> bool {
        false
    }

    pub(super) fn networks(_: &[Interface]) -> HashMap<String, Network> {
        HashMap::new()
    }
}

/// Over the loopback of this computer: nothing leaves it.
#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::{
        io::{AsyncReadExt as _, AsyncWriteExt as _},
        sync::{mpsc, watch},
        time::{Instant, timeout},
    };

    use super::*;
    use crate::{
        devices::WallClock,
        networks::Network,
        probe::{PORT, here},
        secrets::Secret,
        transport::{
            seeker::{Quest, Whom, seek},
            usb,
        },
    };

    /// Not one that another program would choose: every phone listens on the same port.
    const PHONE: Ipv4Addr = Ipv4Addr::new(127, 83, 201, 14);

    #[tokio::test]
    #[expect(clippy::disallowed_types, reason = "it is the phone that listens")]
    async fn a_phone_that_begins_to_listen_is_found_and_called() {
        let adapter = Adapter {
            id: "usb0".into(),
            name: "usb0".into(),
            kind: Kind::Usb { is_standard: true },
            presence: Presence::Up,
            place: Some(Place {
                address: "127.0.0.1/8".parse().unwrap(),
                gateway: PHONE,
            }),
            is_default: false,
            network: None::<Network>,
        };
        let key = Secret::new([5; 32]);
        let quest = Quest {
            since: Instant::now(),
            whom: vec![(Whom::Newcomer, key.clone())],
        };
        let (_quest, given) = watch::channel(quest);
        let (answers, mut found) = mpsc::unbounded_channel();
        let reach = usb::reach(&adapter).unwrap();
        let clock = WallClock::default();
        let seeking = tokio::spawn(seek(System.into(), clock, reach, given, answers));
        // Meanwhile nobody listens, and Windows says so on the socket that asks.
        let too_early = timeout(Duration::from_millis(1500), found.recv()).await;
        assert!(too_early.is_err());

        let calls = tokio::net::TcpListener::bind((PHONE, 0)).await.unwrap();
        let port = calls.local_addr().unwrap().port();
        let phone = UdpSocket::bind((PHONE, PORT)).await.unwrap();
        let mut question = [0; 64];
        let (length, from) = phone.recv_from(&mut question).await.unwrap();
        assert_eq!(length, 45);
        let nonce = question[5..21].try_into().unwrap();
        phone
            .send_to(&here(&key, &nonce, port), from)
            .await
            .unwrap();
        let found = timeout(Duration::from_secs(5), found.recv()).await;
        let found = found.unwrap().unwrap();
        assert_eq!(found.at, SocketAddrV4::new(PHONE, port));
        seeking.abort();

        let mut call = System.dial(found.reach.from(), found.at).await.unwrap();
        let (mut taken, caller) = calls.accept().await.unwrap();
        // The phone takes calls only from the address that asked.
        assert_eq!(caller.ip(), from.ip());
        call.write_all(b"here").await.unwrap();
        let mut heard = [0; 4];
        taken.read_exact(&mut heard).await.unwrap();
        assert_eq!(&heard, b"here");
    }
}
