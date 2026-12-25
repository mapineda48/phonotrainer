//! Finds the phones, calls them, and tells the window how it goes. `docs/phone-link.md`, 3.5, 5.2
//! and 6.1.
//!
//! One task decides everything. Each time something happens it works out again, from nothing, who
//! is missing and where to ask for them ([`Worker::arrange`]): what is no longer needed ends, and
//! what is missing begins. So there is no state to repair after a cable was pulled or the
//! computer slept.
//!
//! The computer never listens. With no phone, or with every switch off, nothing here runs and no
//! socket is open.

mod calls;
mod keys;
mod lookout;
mod state;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod world;

use std::{
    collections::{HashMap, HashSet},
    fmt,
    future::pending,
    io,
    path::Path,
    sync::Arc,
};

use tokio::{
    sync::{mpsc, watch},
    task::{JoinHandle, spawn_blocking},
    time::Instant,
};
use tokio_util::task::AbortOnDropHandle;

use self::{
    calls::{Call, Calls, Host, Outcome},
    keys::Keys,
    lookout::{Lookout, Sight},
};
use crate::{
    devices::{DeviceId, Phone, Standing, WallClock},
    link::Link,
    networks::{Approval, NetworkId},
    pairing::{Codes, Pairing, PairingStep, PairingSteps},
    probe::Key,
    secrets::CryptoFailed,
    session::Transport,
    settings::Settings,
    transport::{
        Adapter, Outside, Presence, Reach, lan,
        seeker::{Found, Quest, Whom, seek},
        system::System,
        usb,
    },
};

pub use state::{LinkState, NetworkState, PhoneState, UsbState, WifiState};

/// The transports of a link, while it exists.
pub struct Supervisor {
    link: Link,
    settings: Arc<Settings>,
    orders: mpsc::UnboundedSender<Order>,
    state: watch::Receiver<LinkState>,
    task: JoinHandle<()>,
}

enum Order {
    Pair(Pairing),
    LookAgain,
}

impl fmt::Debug for Supervisor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Supervisor")
            .field("switches", &self.settings.switches())
            .finish_non_exhaustive()
    }
}

impl Supervisor {
    /// Runs on the Tokio runtime from which it is called. `file` keeps the switches and what the
    /// person said of each network.
    pub fn start(link: &Link, file: &Path) -> Result<Self, CryptoFailed> {
        Self::start_in(link, file, System)
    }

    fn start_in<O: Outside>(link: &Link, file: &Path, outside: O) -> Result<Self, CryptoFailed> {
        let settings = Arc::new(Settings::open(file)?);
        let (orders, given) = mpsc::unbounded_channel();
        let (state, shown) = watch::channel(LinkState::default());
        let (answers, found) = mpsc::unbounded_channel();
        let outside = Arc::new(outside);
        let clock = link.devices().clock();
        let worker = Worker {
            link: link.clone(),
            settings: Arc::clone(&settings),
            lookout: Lookout::new(Arc::clone(&outside), clock.clone()),
            clock,
            outside,
            state,
            since: Instant::now(),
            adapters: None,
            missing: HashMap::new(),
            phones_at: HashSet::new(),
            keys: Keys::default(),
            ceremony: None,
            seekers: HashMap::new(),
            answers,
            calls: Calls::default(),
            told: HashSet::new(),
        };
        Ok(Self {
            link: link.clone(),
            settings,
            orders,
            state: shown,
            task: tokio::spawn(worker.run(given, found)),
        })
    }

    /// What there is now, and every change.
    pub fn state(&self) -> watch::Receiver<LinkState> {
        self.state.clone()
    }

    /// Turning one off ends its sessions. Like [`Supervisor::answer`] it waits for the disk, and
    /// takes effect even if that fails: then the next start will not know.
    pub fn switch(&self, transport: Transport, on: bool) -> io::Result<()> {
        self.settings.switch(transport, on)
    }

    /// What the person says of a network of [`LinkState::networks`]. They can change their mind.
    pub fn answer(&self, network: &NetworkId, approved: bool) -> io::Result<()> {
        self.settings.answer(network, approved)
    }

    /// Draws a code, and looks for the phone that reads it over USB and on the networks of the
    /// person, whatever the switches say. The transport over which it is paired is turned on.
    pub fn pair(&self) -> Result<(Codes, Pairing), CryptoFailed> {
        let (codes, pairing) = self.link.pair()?;
        let _ = self.orders.send(Order::Pair(pairing.clone()));
        Ok((codes, pairing))
    }

    /// The person came back to the window: whoever is missing is looked for more often for a
    /// while.
    pub fn look_again(&self) {
        let _ = self.orders.send(Order::LookAgain);
    }

    /// Hangs up and closes everything. Dropping it does the same without waiting.
    pub async fn stop(self) {
        let Self { orders, task, .. } = self;
        drop(orders);
        let _ = task.await;
    }
}

struct Worker<O> {
    link: Link,
    settings: Arc<Settings>,
    clock: WallClock,
    outside: Arc<O>,
    state: watch::Sender<LinkState>,
    /// The last time that something changed.
    since: Instant,
    lookout: Lookout<O>,
    /// Nothing until the system says.
    adapters: Option<Vec<Adapter>>,
    /// The phones whose adapter does not appear, and since when.
    missing: HashMap<String, Instant>,
    /// The USB adapters where a phone of ours answered.
    phones_at: HashSet<String>,
    keys: Keys,
    ceremony: Option<Ceremony>,
    seekers: HashMap<Reach, Seeker>,
    answers: mpsc::UnboundedSender<Found>,
    calls: Calls,
    /// The removed phones that have heard so. They are not called again until the next start.
    told: HashSet<DeviceId>,
}

/// A code that waits for its phone.
struct Ceremony {
    pairing: Pairing,
    steps: PairingSteps,
}

struct Seeker {
    quest: watch::Sender<Quest>,
    task: AbortOnDropHandle<()>,
}

impl<O: Outside> Worker<O> {
    async fn run(
        mut self,
        mut orders: mpsc::UnboundedReceiver<Order>,
        mut found: mpsc::UnboundedReceiver<Found>,
    ) {
        let mut phones = self.link.devices().changes();
        let mut sessions = self.link.changes();
        let mut settings = self.settings.changes();
        loop {
            let is_working = self.arrange();
            tokio::select! {
                order = orders.recv() => match order {
                    Some(Order::Pair(pairing)) => {
                        let steps = pairing.steps();
                        self.ceremony = Some(Ceremony { pairing, steps });
                        self.stir();
                    }
                    Some(Order::LookAgain) => self.stir(),
                    None => break,
                },
                Ok(()) = settings.changed() => self.stir(),
                Ok(()) = phones.changed() => {}
                Ok(()) = sessions.changed() => self.calls.update(&self.link),
                () = self.keys.next() => {}
                sight = self.lookout.next(self.since), if is_working => self.see(sight),
                Some(found) = found.recv() => self.call(found),
                (call, outcome) = self.calls.next() => self.hung_up(&call, outcome),
                step = next_step(&mut self.ceremony) => self.follow(step),
            }
        }
        for (_, seeker) in self.seekers.drain() {
            seeker.task.abort();
            let _ = seeker.task.await;
        }
        self.calls.hang_up().await;
        self.state.send_replace(LinkState::default());
    }

    /// Something changed, so whoever is missing may be about to appear.
    fn stir(&mut self) {
        self.since = Instant::now();
        self.calls.forgive();
    }

    /// Makes what runs be what is needed. Whether anything is.
    fn arrange(&mut self) -> bool {
        let is_working = self.is_working();
        if !is_working {
            self.adapters = None;
            self.lookout.rest();
        }
        self.calls.retain(|call| self.may_stay(call));

        let mut wanted = HashMap::new();
        for transport in [Transport::Usb, Transport::Wifi] {
            let whom = self.whom(transport);
            if !whom.is_empty() {
                let reaches = self.reaches(transport).into_iter();
                wanted.extend(reaches.map(|reach| (reach, whom.clone())));
            }
        }
        self.seekers.retain(|reach, _| wanted.contains_key(reach));
        for (reach, whom) in wanted {
            let since = self.since;
            let quest = Quest { since, whom };
            match self.seekers.get(&reach) {
                Some(seeker) => seeker.follow(quest),
                None => {
                    let seeker = self.seeker(reach.clone(), quest);
                    self.seekers.insert(reach, seeker);
                }
            }
        }

        let state = self.describe();
        self.state.send_if_modified(|shown| {
            let is_new = *shown != state;
            *shown = state;
            is_new
        });
        is_working
    }

    fn is_working(&self) -> bool {
        let switches = self.settings.switches();
        let is_on = [Transport::Usb, Transport::Wifi]
            .iter()
            .any(|transport| switches.is_on(*transport));
        self.ceremony.is_some() || (is_on && !self.phones().is_empty())
    }

    /// Those to call.
    fn phones(&self) -> Vec<(Phone, Standing)> {
        let mut phones = self.link.devices().expected();
        phones.retain(|(phone, standing)| {
            *standing == Standing::Paired || !self.told.contains(&phone.device_id)
        });
        phones
    }

    /// While a phone is being paired both are, because there is nothing to turn on yet.
    fn is_on(&self, transport: Transport) -> bool {
        self.ceremony.is_some() || self.settings.switches().is_on(transport)
    }

    /// Where it may be asked now.
    fn reaches(&self, transport: Transport) -> Vec<Reach> {
        let adapters = self.adapters.iter().flatten();
        let is_approved = |adapter: &&Adapter| {
            lan::network(adapter).is_some_and(|network| {
                let (_, approval) = self.settings.place(network);
                approval == Approval::Approved
            })
        };
        match transport {
            Transport::Usb => adapters.filter_map(usb::reach).collect(),
            Transport::Wifi => adapters
                .filter(is_approved)
                .filter_map(lan::reach)
                .collect(),
            Transport::Remote => Vec::new(),
        }
    }

    /// Who is missing, and the key that each one understands.
    fn whom(&mut self, transport: Transport) -> Vec<(Whom, Key)> {
        let mut missing = Vec::new();
        if self.settings.switches().is_on(transport) {
            for (phone, _) in self.phones() {
                let key = self.keys.get(self.link.devices(), &phone);
                let whom = Whom::Phone(phone.device_id);
                if let Some(key) = key
                    && self.is_missing(&whom, transport)
                {
                    missing.push((whom, key));
                }
            }
        }
        // It has none once a phone has shown that it knows the code.
        let code = self.ceremony.as_ref();
        if let Some(key) = code.and_then(|ceremony| ceremony.pairing.probe_key())
            && self.is_missing(&Whom::Newcomer, transport)
        {
            missing.push((Whom::Newcomer, key));
        }
        missing
    }

    fn is_missing(&self, whom: &Whom, transport: Transport) -> bool {
        match whom {
            Whom::Phone(id) => {
                self.link.wants(id, transport) && !self.calls.may_connect(whom, transport)
            }
            Whom::Newcomer => !self.calls.is_pairing_better(transport),
        }
    }

    /// Not when its switch is off, its network is no longer approved, or its adapter is gone.
    /// Whoever is being paired hears the end of it before the switch is on.
    fn may_stay(&self, call: &Call) -> bool {
        let transport = call.reach.transport;
        if call.whom != Whom::Newcomer && !self.settings.switches().is_on(transport) {
            return false;
        }
        let Some(adapters) = &self.adapters else {
            return true;
        };
        let is_same = |adapter: &&Adapter| {
            let address = adapter.place.map(|place| place.address);
            adapter.id == call.reach.adapter
                && adapter.presence == Presence::Up
                && address == Some(call.reach.place.address)
        };
        adapters.iter().find(is_same).is_some_and(|adapter| {
            // When the system does not know for a moment which network it is, it is still the same.
            let is_approved = adapter.network.as_ref().is_none_or(|network| {
                let (_, approval) = self.settings.place(network);
                approval == Approval::Approved
            });
            transport != Transport::Wifi || is_approved
        })
    }

    fn seeker(&self, reach: Reach, quest: Quest) -> Seeker {
        let (quest, given) = watch::channel(quest);
        let (outside, clock) = (Arc::clone(&self.outside), self.clock.clone());
        let task = tokio::spawn(seek(outside, clock, reach, given, self.answers.clone()));
        Seeker {
            quest,
            task: AbortOnDropHandle::new(task),
        }
    }

    fn see(&mut self, sight: Sight) {
        let Some(adapters) = sight.adapters else {
            return;
        };
        if sight.was_asleep || self.adapters.as_ref() != Some(&adapters) {
            self.stir();
        }
        let now = Instant::now();
        let missing = adapters.iter().filter(|adapter| usb::is_missing(adapter));
        self.missing = missing
            .map(|adapter| {
                let since = self.missing.get(&adapter.id).copied().unwrap_or(now);
                (adapter.id.clone(), since)
            })
            .collect();
        self.phones_at.retain(|phone| {
            let is_there = |adapter: &Adapter| adapter.id == *phone && adapter.place.is_some();
            adapters.iter().any(is_there)
        });
        self.adapters = Some(adapters);
    }

    /// Who answered may be the second to do so, or may have stopped mattering meanwhile.
    fn call(&mut self, found: Found) {
        if found.reach.transport == Transport::Usb {
            self.phones_at.insert(found.reach.adapter.clone());
        }
        if !self.seekers.contains_key(&found.reach)
            || !self.is_missing(&found.whom, found.reach.transport)
        {
            return;
        }
        let host = match &found.whom {
            Whom::Phone(id) => match self.link.devices().standing(id) {
                Some(standing) => Host::Session(self.link.clone(), standing),
                None => return,
            },
            Whom::Newcomer => match &self.ceremony {
                Some(ceremony) => Host::Pairing(ceremony.pairing.clone()),
                None => return,
            },
        };
        self.calls.call(&self.outside, found, host);
    }

    fn hung_up(&mut self, call: &Call, outcome: Outcome) {
        if outcome != Outcome::Session {
            return;
        }
        if let Whom::Phone(id) = &call.whom {
            if call.standing == Standing::Removed {
                self.told.insert(id.clone());
            }
            if !call.is_brief() {
                self.stir();
            }
        }
    }

    fn follow(&mut self, step: Option<PairingStep>) {
        match step {
            Some(PairingStep::Waiting | PairingStep::Asking { .. }) => {}
            Some(PairingStep::Paired(phone)) => {
                let ceremony = self.ceremony.take();
                let transport = ceremony.and_then(|it| it.pairing.transport(&phone.pin));
                // It may be one that was removed before.
                self.told.remove(&phone.device_id);
                if let Some(transport) = transport {
                    self.turn_on(transport);
                }
                self.stir();
            }
            Some(PairingStep::Over(_)) | None => self.ceremony = None,
        }
    }

    fn turn_on(&self, transport: Transport) {
        if self.settings.switches().is_on(transport) {
            return;
        }
        let settings = Arc::clone(&self.settings);
        spawn_blocking(move || {
            if let Err(error) = settings.switch(transport, true) {
                tracing::warn!(%error, ?transport, "a switch could not be written");
            }
        });
    }

    fn describe(&self) -> LinkState {
        let phones = self.phones();
        let paired = phones.iter();
        let paired = paired.filter(|(_, standing)| *standing == Standing::Paired);
        let phones: Vec<PhoneState> = paired
            .map(|(phone, _)| PhoneState {
                device_id: phone.device_id.clone(),
                name: phone.name.clone(),
                transport: self.link.transport(&phone.device_id),
                needs_pairing: self.keys.is_lost(phone),
            })
            .collect();
        LinkState {
            switches: self.settings.switches(),
            usb: self.usb(&phones),
            wifi: self.wifi(&phones),
            internet_through_phone: self
                .adapters
                .iter()
                .flatten()
                .any(|adapter| adapter.is_default && self.phones_at.contains(&adapter.id)),
            networks: self.networks(),
            phones,
        }
    }

    fn usb(&self, phones: &[PhoneState]) -> UsbState {
        let is_stuck = |since: &Instant| since.elapsed() >= usb::SETTLES;
        if !self.is_on(Transport::Usb) {
            UsbState::Off
        } else if is_connected(phones, Transport::Usb) {
            UsbState::Connected
        } else if !self.is_working() {
            UsbState::Idle
        } else if self.missing.values().any(is_stuck) {
            UsbState::TurnOffAndOn
        } else if self.adapters.is_none() || !self.reaches(Transport::Usb).is_empty() {
            UsbState::Looking
        } else {
            UsbState::Unplugged
        }
    }

    fn wifi(&self, phones: &[PhoneState]) -> WifiState {
        let is_wanted = |phone: &PhoneState| self.link.wants(&phone.device_id, Transport::Wifi);
        if !self.is_on(Transport::Wifi) {
            WifiState::Off
        } else if is_connected(phones, Transport::Wifi) {
            WifiState::Connected
        } else if self.ceremony.is_none() && !phones.iter().any(is_wanted) {
            WifiState::Idle
        } else if self.adapters.is_none() || !self.reaches(Transport::Wifi).is_empty() {
            WifiState::Looking
        } else if self.networks().is_empty() {
            WifiState::NoNetwork
        } else {
            WifiState::NotApproved
        }
    }

    /// The computer can be on one of them twice, by cable and by Wi-Fi.
    fn networks(&self) -> Vec<NetworkState> {
        let mut networks: Vec<NetworkState> = Vec::new();
        if !self.is_on(Transport::Wifi) {
            return networks;
        }
        for network in self.adapters.iter().flatten().filter_map(lan::network) {
            let (id, approval) = self.settings.place(network);
            if networks.iter().all(|known| known.id != id) {
                networks.push(NetworkState {
                    id,
                    name: network.name.clone(),
                    approval,
                });
            }
        }
        networks
    }
}

impl Seeker {
    /// Without waking it up for nothing.
    fn follow(&self, next: Quest) {
        self.quest.send_if_modified(|quest| {
            let is_same = |((a, key_a), (b, key_b)): (&(Whom, Key), &(Whom, Key))| {
                a == b && key_a.expose() == key_b.expose()
            };
            let is_new = quest.since != next.since
                || quest.whom.len() != next.whom.len()
                || !quest.whom.iter().zip(&next.whom).all(is_same);
            *quest = next;
            is_new
        });
    }
}

fn is_connected(phones: &[PhoneState], transport: Transport) -> bool {
    let mut phones = phones.iter();
    phones.any(|phone| phone.transport == Some(transport))
}

async fn next_step(ceremony: &mut Option<Ceremony>) -> Option<PairingStep> {
    match ceremony {
        Some(ceremony) => ceremony.steps.next().await,
        None => pending().await,
    }
}
