//! A world for the tests: adapters that come and go, and phones at the end of them. The phones
//! speak the real protocol, over pipes in memory.

use std::{
    collections::HashMap,
    io,
    net::{Ipv4Addr, SocketAddrV4},
    sync::{Arc, Mutex, MutexGuard},
};

use hyper::StatusCode;
use netdev::ipnet::Ipv4Net;
use tokio::{
    io::DuplexStream,
    sync::{Mutex as AsyncMutex, mpsc},
    time::Instant,
};

use crate::{
    common::{
        Cable,
        ceremony::{Code, Started},
        phone::{Dial, Key, Session},
    },
    networks::Network,
    probe::{self, here},
    secrets::Secret,
    transport::{Adapter, Datagrams, Kind, Outside, Place, Presence},
};

/// Where the phones of the tests listen to calls.
const PORT: u16 = 45318;

#[derive(Clone, Default)]
pub(super) struct World(Arc<Mutex<Things>>);

#[derive(Default)]
struct Things {
    adapters: Vec<Adapter>,
    /// The system does not list its adapters.
    is_mute: bool,
    looks: usize,
    phones: Vec<Handset>,
    /// Which phone has this address behind this adapter.
    places: Vec<(String, Ipv4Addr, usize)>,
    asked: Vec<Question>,
    calls: Vec<Instant>,
    /// Those of the calls that go on, by adapter.
    cables: Vec<(String, Cable)>,
    sockets: usize,
    /// Every socket that is open breaks at its next use.
    is_broken: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Question {
    pub(super) at: Instant,
    pub(super) from: Ipv4Addr,
    pub(super) to: SocketAddrV4,
}

/// What a phone does when it understands a question.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Manners {
    #[default]
    Answers,
    /// The application is closed.
    Silent,
    /// It answers, and nobody takes the call.
    Refuses,
    /// It takes the call, says hello and leaves.
    HangsUp,
    /// Its answer comes from an address that was not asked.
    FromElsewhere,
    /// Somebody else answers without the key.
    Forged,
    /// Somebody else sends the same answer again, at once.
    Copied(Ipv4Addr),
}

struct Handset {
    key: Key,
    discovery: [u8; 32],
    manners: Manners,
    /// The one that it has read, if it is being paired.
    code: Option<Code>,
    /// What each `hello` answered.
    greetings: Vec<StatusCode>,
    sessions: Arc<AsyncMutex<Vec<Session>>>,
    /// The six digits that it shows.
    digits: Option<String>,
}

pub(super) fn cable(name: &str, kind: Kind, address: &str, gateway: [u8; 4]) -> Adapter {
    let address: Ipv4Net = address.parse().unwrap();
    Adapter {
        id: name.into(),
        name: name.into(),
        kind,
        presence: Presence::Up,
        place: Some(Place {
            address,
            gateway: gateway.into(),
        }),
        is_default: false,
        network: Some(Network {
            mark: name.into(),
            is_private: false,
            name: Some(format!("Network of {name}")),
        }),
    }
}

/// What appears when a phone turns on "USB tethering".
pub(super) fn tethering(number: u8) -> Adapter {
    cable(
        &format!("usb{number}"),
        Kind::Usb { is_standard: true },
        &format!("192.0.2.{}/28", number * 16 + 2),
        [192, 0, 2, number * 16 + 1],
    )
}

/// The gateway of [`tethering`], which is the phone.
pub(super) fn tethered(number: u8) -> Ipv4Addr {
    [192, 0, 2, number * 16 + 1].into()
}

pub(super) fn home(is_private: bool) -> Adapter {
    let mut adapter = cable("wlan", Kind::Wifi, "198.51.100.7/24", [198, 51, 100, 1]);
    if let Some(network) = &mut adapter.network {
        network.is_private = is_private;
    }
    adapter
}

/// Of a phone at [`home`].
pub(super) const AT_HOME: Ipv4Addr = Ipv4Addr::new(198, 51, 100, 40);

impl World {
    fn things(&self) -> MutexGuard<'_, Things> {
        self.0.lock().unwrap()
    }

    pub(super) fn plug(&self, adapter: Adapter) {
        let mut things = self.things();
        things.adapters.retain(|other| other.id != adapter.id);
        things.adapters.push(adapter);
    }

    /// Nobody says goodbye: what is on its way is lost.
    pub(super) fn unplug(&self, id: &str) {
        let mut things = self.things();
        things.adapters.retain(|adapter| adapter.id != id);
        for (adapter, cable) in std::mem::take(&mut things.cables) {
            if adapter == id {
                cable.pull();
            } else {
                things.cables.push((adapter, cable));
            }
        }
    }

    pub(super) fn mute(&self, is_mute: bool) {
        self.things().is_mute = is_mute;
    }

    pub(super) fn break_sockets(&self) {
        self.things().is_broken = true;
    }

    pub(super) fn add(&self, key: &Key, discovery: [u8; 32]) -> usize {
        let mut things = self.things();
        things.phones.push(Handset {
            key: key.clone(),
            discovery,
            manners: Manners::default(),
            code: None,
            greetings: Vec::new(),
            sessions: Arc::default(),
            digits: None,
        });
        things.phones.len() - 1
    }

    /// The phone reads a code.
    pub(super) fn add_newcomer(&self, key: &Key, code: Code) -> usize {
        let phone = self.add(key, code.probe_key().try_into().unwrap());
        self.things().phones[phone].code = Some(code);
        phone
    }

    /// It has been paired.
    pub(super) fn learn(&self, phone: usize, discovery: [u8; 32]) {
        let phone = &mut self.things().phones[phone];
        phone.discovery = discovery;
        phone.code = None;
    }

    pub(super) fn put(&self, phone: usize, adapter: &str, address: Ipv4Addr) {
        let place = (adapter.to_owned(), address, phone);
        self.things().places.push(place);
    }

    pub(super) fn behave(&self, phone: usize, manners: Manners) {
        self.things().phones[phone].manners = manners;
    }

    pub(super) fn greetings(&self, phone: usize) -> Vec<StatusCode> {
        self.things().phones[phone].greetings.clone()
    }

    pub(super) fn digits(&self, phone: usize) -> Option<String> {
        self.things().phones[phone].digits.clone()
    }

    pub(super) fn looks(&self) -> usize {
        self.things().looks
    }

    pub(super) fn sockets(&self) -> usize {
        self.things().sockets
    }

    pub(super) fn asked(&self) -> Vec<Question> {
        self.things().asked.clone()
    }

    pub(super) fn calls(&self) -> Vec<Instant> {
        self.things().calls.clone()
    }
}

impl Outside for World {
    type Datagrams = Line;
    type Stream = DuplexStream;

    fn look(&self) -> io::Result<Vec<Adapter>> {
        let mut things = self.things();
        things.looks += 1;
        if things.is_mute {
            return Err(io::ErrorKind::Other.into());
        }
        Ok(things.adapters.clone())
    }

    async fn open(&self, from: Ipv4Addr) -> io::Result<Line> {
        let adapter = self.adapter(from)?;
        let mut things = self.things();
        things.sockets += 1;
        things.is_broken = false;
        let (answers, inbox) = mpsc::unbounded_channel();
        Ok(Line {
            world: self.clone(),
            adapter,
            from,
            answers,
            inbox: AsyncMutex::new(inbox),
        })
    }

    async fn dial(&self, from: Ipv4Addr, to: SocketAddrV4) -> io::Result<DuplexStream> {
        let adapter = self.adapter(from)?;
        let mut things = self.things();
        things.calls.push(Instant::now());
        let place = things.places.iter().find(|(place, address, phone)| {
            let is_open = things.phones[*phone].manners != Manners::Refuses;
            *place == adapter && address == to.ip() && to.port() == PORT && is_open
        });
        let Some(&(_, _, number)) = place else {
            return Err(io::ErrorKind::ConnectionRefused.into());
        };
        let (phone, computer, cable) = Cable::new();
        things.cables.push((adapter, cable));
        tokio::spawn(self.clone().take(number, phone));
        Ok(computer)
    }
}

impl World {
    fn adapter(&self, address: Ipv4Addr) -> io::Result<String> {
        let things = self.things();
        let mut adapters = things.adapters.iter();
        let is_there = |adapter: &&Adapter| {
            let place = adapter.place.map(|place| place.address.addr());
            place == Some(address)
        };
        let adapter = adapters.find(is_there).map(|adapter| adapter.id.clone());
        adapter.ok_or_else(|| io::ErrorKind::AddrNotAvailable.into())
    }

    /// The phone takes a call.
    async fn take(self, number: usize, stream: DuplexStream) {
        let (key, code, sessions, manners) = {
            let phone = &self.things().phones[number];
            (
                phone.key.clone(),
                phone.code.clone(),
                phone.sessions.clone(),
                phone.manners,
            )
        };
        let Ok(mut session) = Session::open(stream, &Dial::with(&key)).await else {
            return;
        };
        let Some(code) = code else {
            if let Ok((status, _)) = session.get("/api/phone/hello").await {
                self.things().phones[number].greetings.push(status);
                // A phone that was removed has nothing else to do there.
                if status == StatusCode::OK && manners != Manners::HangsUp {
                    sessions.lock().await.push(session);
                }
            }
            return;
        };
        let Ok(mut started) = Started::new(session, &key, &code).await else {
            return;
        };
        self.things().phones[number].digits = Some(started.digits.clone());
        let finish = started.finish("Pixel 9");
        if let Ok(Ok(granted)) = started.send(&finish).await {
            let discovery = crate::common::ceremony::decode(&granted["discovery_key"]);
            self.learn(number, discovery.try_into().unwrap());
        }
    }
}

/// A socket.
pub(super) struct Line {
    world: World,
    adapter: String,
    from: Ipv4Addr,
    answers: mpsc::UnboundedSender<(Vec<u8>, SocketAddrV4)>,
    inbox: AsyncMutex<mpsc::UnboundedReceiver<(Vec<u8>, SocketAddrV4)>>,
}

impl Drop for Line {
    fn drop(&mut self) {
        self.world.things().sockets -= 1;
    }
}

impl Datagrams for Line {
    async fn send(&self, datagram: &[u8], to: SocketAddrV4) -> io::Result<()> {
        let mut things = self.world.things();
        if things.is_broken || !things.adapters.iter().any(|it| it.id == self.adapter) {
            return Err(io::ErrorKind::NetworkUnreachable.into());
        }
        things.asked.push(Question {
            at: Instant::now(),
            from: self.from,
            to,
        });
        let networks: HashMap<&str, Ipv4Addr> = things
            .adapters
            .iter()
            .filter_map(|it| Some((it.id.as_str(), it.place?.address.broadcast())))
            .collect();
        let is_everybody = networks.get(self.adapter.as_str()) == Some(to.ip());
        for (adapter, address, phone) in &things.places {
            let phone = &things.phones[*phone];
            let is_asked = *adapter == self.adapter && (is_everybody || address == to.ip());
            if is_asked && to.port() == probe::PORT {
                for (answer, from) in phone.answer(datagram, *address) {
                    let _ = self.answers.send((answer, SocketAddrV4::new(from, 50000)));
                }
            }
        }
        Ok(())
    }

    async fn receive(&self, buffer: &mut [u8]) -> io::Result<(usize, SocketAddrV4)> {
        let received = self.inbox.lock().await.recv().await;
        let (answer, from) = received.ok_or(io::ErrorKind::BrokenPipe)?;
        buffer[..answer.len()].copy_from_slice(&answer);
        Ok((answer.len(), from))
    }
}

impl Handset {
    fn answer(&self, datagram: &[u8], address: Ipv4Addr) -> Vec<(Vec<u8>, Ipv4Addr)> {
        let key = Secret::new(self.discovery);
        let nonce = datagram[5..21].try_into().unwrap();
        let seconds = u64::from_be_bytes(datagram[21..29].try_into().unwrap());
        // It understands only what was meant for it.
        if probe::probe(&key, &nonce, seconds) != datagram {
            return Vec::new();
        }
        let answer = here(&key, &nonce, PORT);
        match self.manners {
            Manners::Answers | Manners::Refuses | Manners::HangsUp => vec![(answer, address)],
            Manners::Silent => Vec::new(),
            Manners::FromElsewhere => vec![(answer, Ipv4Addr::new(203, 0, 113, 9))],
            Manners::Forged => vec![(here(&Secret::new([9; 32]), &nonce, PORT), address)],
            Manners::Copied(thief) => vec![(answer.clone(), address), (answer, thief)],
        }
    }
}
