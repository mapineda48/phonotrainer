use std::{
    net::Ipv4Addr,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime},
};

use hyper::StatusCode;
use tokio::time::{sleep, timeout};

use super::{
    world::{AT_HOME, Manners, World, cable, home, tethered, tethering},
    *,
};
use crate::{
    common::{Desk, MINUTE, ceremony::Code, phone::Key as PhoneKey},
    pairing::PairingEnd,
    secrets::{Secret, SecretStore as _},
    settings::Switches,
    transport::{Kind, Survey},
};

const SECOND: Duration = Duration::from_secs(1);

/// A computer, its phones, and what is around them.
struct Scene {
    desk: Desk,
    world: World,
    folder: tempfile::TempDir,
    supervisor: Option<Supervisor>,
}

impl Scene {
    /// With phones that were paired a while ago.
    fn new(phones: &[&PhoneKey]) -> Self {
        let desk = Desk::with(phones);
        let world = World::default();
        for (number, key) in phones.iter().enumerate() {
            let discovery = [u8::try_from(number).unwrap() + 1; 32];
            let name = format!("discovery-key dev_{number}");
            let secret = Secret::new(discovery.to_vec());
            desk.secrets.write(&name, &secret).unwrap();
            assert_eq!(world.add(key, discovery), number);
        }
        Self {
            desk,
            world,
            folder: tempfile::tempdir().unwrap(),
            supervisor: None,
        }
    }

    fn start(mut self, on: &[Transport]) -> Self {
        let file = self.folder.path().join("transports.json");
        let supervisor = Supervisor::start_in(&self.desk.link, &file, self.world.clone()).unwrap();
        for transport in on {
            supervisor.switch(*transport, true).unwrap();
        }
        self.supervisor = Some(supervisor);
        self
    }

    fn supervisor(&self) -> &Supervisor {
        self.supervisor.as_ref().unwrap()
    }

    fn state(&self) -> LinkState {
        self.supervisor().state().borrow().clone()
    }

    /// Over what each phone is connected.
    fn transports(&self) -> Vec<Option<Transport>> {
        let phones = self.state().phones;
        phones.iter().map(|phone| phone.transport).collect()
    }

    async fn until(&self, what: impl Fn(&LinkState) -> bool) -> LinkState {
        let mut state = self.supervisor().state();
        let found = timeout(5 * MINUTE, state.wait_for(|state| what(state))).await;
        match found {
            Ok(state) => state.unwrap().clone(),
            Err(_) => panic!("it stayed in {:?}", self.state()),
        }
    }

    async fn until_connected(&self, transport: Transport) {
        self.until(|state| {
            let phone = state.phones.first();
            phone.is_some_and(|phone| phone.transport == Some(transport))
        })
        .await;
    }

    /// When each question was asked, in seconds since the first.
    fn questions(&self) -> Vec<u64> {
        let asked = self.world.asked();
        let first = asked
            .first()
            .map_or_else(Instant::now, |question| question.at);
        let times = asked.iter().map(|question| question.at - first);
        times.map(|time| time.as_secs()).collect()
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_open_without_a_phone_or_with_everything_off() {
    let key = PhoneKey::new();
    let phone = |scene: Scene| {
        scene.world.plug(tethering(0));
        scene.world.plug(home(true));
        scene
    };
    // Every switch on, and nobody to look for.
    let nobody = phone(Scene::new(&[])).start(&[Transport::Usb, Transport::Wifi]);
    // Somebody to look for, and every switch off. The third does nothing yet.
    let off = phone(Scene::new(&[&key])).start(&[Transport::Remote]);
    sleep(5 * MINUTE).await;
    for scene in [&nobody, &off] {
        assert_eq!(scene.world.looks(), 0);
        assert_eq!(scene.world.sockets(), 0);
        assert!(scene.world.asked().is_empty());
    }
    assert_eq!(nobody.state().usb, UsbState::Idle);
    assert_eq!(nobody.state().wifi, WifiState::Idle);
    assert_eq!(off.state().usb, UsbState::Off);
    assert_eq!(off.state().wifi, WifiState::Off);
    assert!(off.state().networks.is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_phone_that_is_plugged_is_connected_and_then_nobody_asks() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]).start(&[Transport::Usb]);
    scene.until(|state| state.usb == UsbState::Unplugged).await;
    sleep(10 * MINUTE).await;
    assert_eq!(scene.world.sockets(), 0);

    scene.world.put(0, "usb0", tethered(0));
    let mut adapter = tethering(0);
    adapter.is_default = true;
    scene.world.plug(adapter);
    let plugged = Instant::now();
    scene.until_connected(Transport::Usb).await;
    assert!(plugged.elapsed() <= 6 * SECOND);
    let state = scene.state();
    assert_eq!(state.usb, UsbState::Connected);
    assert!(state.internet_through_phone);
    assert_eq!(state.phones[0].name, "Phone 0");

    sleep(SECOND).await;
    assert_eq!(scene.world.greetings(0), [StatusCode::OK]);
    let asked = scene.world.asked();
    assert!(asked.iter().all(|it| *it.to.ip() == tethered(0)));
    sleep(10 * MINUTE).await;
    assert_eq!(scene.world.asked().len(), asked.len());
    assert_eq!(scene.world.sockets(), 0);
    assert_eq!(scene.world.calls().len(), 1);

    scene.world.unplug("usb0");
    let state = scene.until(|state| state.usb != UsbState::Connected).await;
    assert_eq!(state.usb, UsbState::Unplugged);
    assert!(!state.internet_through_phone);
}

#[tokio::test(start_paused = true)]
async fn a_network_card_is_asked_ever_less_and_nothing_else_happens() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    let mut card = tethering(0);
    card.is_default = true;
    scene.world.plug(card);
    let scene = scene.start(&[Transport::Usb]);
    sleep(MINUTE).await;
    let mut expected: Vec<u64> = (0..=30).collect();
    expected.extend([35, 40, 45, 50, 55]);
    assert_eq!(scene.questions(), expected);
    assert_eq!(scene.state().usb, UsbState::Looking);
    // Nobody has said that it is a phone.
    assert!(!scene.state().internet_through_phone);
    assert!(scene.world.calls().is_empty());

    // The person comes back to the window.
    let before = scene.world.asked().len();
    scene.supervisor().look_again();
    sleep(10 * SECOND).await;
    assert!(scene.world.asked().len() >= before + 10);
}

#[tokio::test(start_paused = true)]
async fn a_phone_whose_adapter_does_not_appear_has_to_be_turned_off_and_on() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.put(0, "usb0", tethered(0));
    let stuck = Adapter {
        presence: Presence::Missing,
        place: None,
        network: None,
        ..tethering(0)
    };
    // A network card of its maker without its adapter is not our business.
    scene.world.plug(Adapter {
        id: "card".into(),
        kind: Kind::Usb { is_standard: false },
        ..stuck.clone()
    });
    scene.world.plug(stuck);
    let scene = scene.start(&[Transport::Usb]);
    sleep(9 * SECOND).await;
    // It may only be late.
    assert_eq!(scene.state().usb, UsbState::Unplugged);
    sleep(4 * SECOND).await;
    assert_eq!(scene.state().usb, UsbState::TurnOffAndOn);

    scene.world.unplug("usb0");
    scene.until(|state| state.usb == UsbState::Unplugged).await;
    scene.world.plug(tethering(0));
    scene.until_connected(Transport::Usb).await;
}

#[tokio::test(start_paused = true)]
async fn each_of_two_phones_is_found_at_the_end_of_its_cable() {
    let (one, two) = (PhoneKey::new(), PhoneKey::new());
    let scene = Scene::new(&[&one, &two]);
    scene.world.put(0, "usb0", tethered(0));
    scene.world.put(1, "usb1", tethered(1));
    scene.world.plug(tethering(0));
    let scene = scene.start(&[Transport::Usb]);
    scene.until_connected(Transport::Usb).await;
    sleep(MINUTE).await;
    assert_eq!(scene.transports(), [Some(Transport::Usb), None]);

    scene.world.plug(tethering(1));
    sleep(10 * SECOND).await;
    assert_eq!(scene.transports(), [Some(Transport::Usb); 2]);
    assert_eq!(scene.world.calls().len(), 2);
    assert_eq!(scene.world.greetings(1), [StatusCode::OK]);
    assert_eq!(scene.world.sockets(), 0);

    scene.world.unplug("usb0");
    sleep(10 * SECOND).await;
    assert_eq!(scene.transports(), [None, Some(Transport::Usb)]);
}

#[tokio::test(start_paused = true)]
async fn an_answer_that_was_not_asked_for_is_nothing() {
    for manners in [Manners::FromElsewhere, Manners::Forged, Manners::Silent] {
        for transport in [Transport::Usb, Transport::Wifi] {
            let key = PhoneKey::new();
            let scene = Scene::new(&[&key]);
            scene.world.put(0, "usb0", tethered(0));
            scene.world.put(0, "wlan", AT_HOME);
            scene.world.plug(tethering(0));
            scene.world.plug(home(true));
            scene.world.behave(0, manners);
            let scene = scene.start(&[transport]);
            sleep(2 * MINUTE).await;
            assert!(scene.world.asked().len() > 30);
            assert!(scene.world.calls().is_empty(), "{manners:?} {transport:?}");
        }
    }
}

/// While pairing it would cost one of the five starts of the code.
#[tokio::test(start_paused = true)]
async fn a_copy_of_an_answer_does_not_make_the_computer_call() {
    let thief = Ipv4Addr::new(198, 51, 100, 66);
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    // Somebody is there and would take the call.
    let stranger = scene.world.add(&PhoneKey::new(), [66; 32]);
    scene.world.put(stranger, "wlan", thief);
    scene.world.put(0, "wlan", AT_HOME);
    scene.world.plug(home(true));
    scene.world.behave(0, Manners::Copied(thief));
    let scene = scene.start(&[Transport::Wifi]);
    scene.until_connected(Transport::Wifi).await;
    sleep(MINUTE).await;
    assert_eq!(scene.world.calls().len(), 1);

    let scene = Scene::new(&[]);
    scene.world.plug(home(true));
    let scene = scene.start(&[]);
    let (codes, pairing) = scene.supervisor().pair().unwrap();
    let newcomer = PhoneKey::new();
    let code = Code::scan(codes.qr.expose());
    let phone = scene.world.add_newcomer(&newcomer, code);
    let stranger = scene.world.add(&PhoneKey::new(), [66; 32]);
    scene.world.put(stranger, "wlan", thief);
    scene.world.put(phone, "wlan", AT_HOME);
    scene.world.behave(phone, Manners::Copied(thief));
    let mut steps = pairing.steps();
    while !matches!(steps.next().await, Some(PairingStep::Asking { .. })) {}
    sleep(30 * SECOND).await;
    assert_eq!(scene.world.calls().len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_phone_that_refuses_or_leaves_is_called_ever_less() {
    for manners in [Manners::Refuses, Manners::HangsUp] {
        let key = PhoneKey::new();
        let scene = Scene::new(&[&key]);
        scene.world.put(0, "usb0", tethered(0));
        scene.world.plug(tethering(0));
        scene.world.behave(0, manners);
        let scene = scene.start(&[Transport::Usb]);
        sleep(5 * MINUTE).await;
        let calls = scene.world.calls();
        let pauses: Vec<u64> = calls
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).as_secs())
            .collect();
        assert!((7..=12).contains(&calls.len()), "{manners:?} {pauses:?}");
        assert!(pauses[0] >= 2 && pauses.is_sorted(), "{pauses:?}");
        assert_eq!(scene.state().usb, UsbState::Looking);

        // It is forgiven when something changes.
        scene.world.behave(0, Manners::Answers);
        scene.supervisor().look_again();
        let asked = Instant::now();
        scene.until_connected(Transport::Usb).await;
        assert!(asked.elapsed() <= 2 * SECOND);
    }
}

#[tokio::test(start_paused = true)]
async fn when_the_cable_is_pulled_wifi_is_the_next_step_and_back() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.put(0, "usb0", tethered(0));
    scene.world.put(0, "wlan", AT_HOME);
    scene.world.plug(home(true));
    let scene = scene.start(&[Transport::Usb, Transport::Wifi]);
    scene.until_connected(Transport::Wifi).await;
    let state = scene.state();
    assert_eq!(
        (state.usb, state.wifi),
        (UsbState::Unplugged, WifiState::Connected)
    );

    for _ in 0..3 {
        scene.world.plug(tethering(0));
        scene.until_connected(Transport::Usb).await;
        // The other session ends, and nobody looks for the phone over Wi-Fi.
        sleep(11 * SECOND).await;
        let before = scene.world.asked().len();
        assert_eq!(scene.state().wifi, WifiState::Idle);
        sleep(MINUTE).await;
        assert_eq!(scene.world.asked().len(), before);

        scene.world.unplug("usb0");
        let pulled = Instant::now();
        scene.until_connected(Transport::Wifi).await;
        assert!(pulled.elapsed() <= 10 * SECOND, "{:?}", pulled.elapsed());
    }
    assert_eq!(scene.world.calls().len(), 7);
}

#[tokio::test(start_paused = true)]
async fn nothing_is_sent_on_a_network_that_nobody_approved() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.put(0, "wlan", AT_HOME);
    let scene = scene.start(&[Transport::Wifi]);
    scene
        .until(|state| state.wifi == WifiState::NoNetwork)
        .await;

    scene.world.plug(home(false));
    let state = scene
        .until(|state| state.wifi == WifiState::NotApproved)
        .await;
    let [network] = &state.networks[..] else {
        panic!("{:?}", state.networks);
    };
    assert_eq!(network.approval, Approval::Unanswered);
    assert_eq!(network.name.as_deref(), Some("Network of wlan"));
    sleep(5 * MINUTE).await;
    scene.supervisor().look_again();
    sleep(MINUTE).await;
    assert!(scene.world.asked().is_empty());
    assert_eq!(scene.world.sockets(), 0);

    scene.supervisor().answer(&network.id, false).unwrap();
    sleep(5 * MINUTE).await;
    assert_eq!(scene.state().networks[0].approval, Approval::Refused);
    assert_eq!(scene.state().wifi, WifiState::NotApproved);
    assert!(scene.world.asked().is_empty());

    scene.supervisor().answer(&network.id, true).unwrap();
    scene.until_connected(Transport::Wifi).await;
    assert_eq!(scene.world.asked()[0].from, Ipv4Addr::new(198, 51, 100, 7));
    let everybody = Ipv4Addr::new(198, 51, 100, 255);
    assert_eq!(*scene.world.asked()[0].to.ip(), everybody);

    // Changing their mind ends the session.
    scene.supervisor().answer(&network.id, false).unwrap();
    scene
        .until(|state| state.wifi == WifiState::NotApproved)
        .await;
    assert_eq!(scene.transports(), [None]);
}

#[tokio::test(start_paused = true)]
async fn over_wifi_it_asks_often_for_a_minute() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.plug(home(true));
    let scene = scene.start(&[Transport::Wifi]);
    sleep(90 * SECOND).await;
    let mut expected: Vec<u64> = (0..=60).step_by(2).collect();
    expected.extend([65, 70, 75, 80, 85]);
    assert_eq!(scene.questions(), expected);
}

#[tokio::test(start_paused = true)]
async fn only_a_network_of_people_is_asked_over_wifi() {
    let key = PhoneKey::new();
    let private = |kind| {
        let mut adapter = cable("other", kind, "198.51.100.7/24", [198, 51, 100, 1]);
        adapter.network.as_mut().unwrap().is_private = true;
        adapter
    };
    let without_gateway = Adapter {
        place: None,
        ..private(Kind::Cable)
    };
    let down = Adapter {
        presence: Presence::Down,
        ..private(Kind::Cable)
    };
    let mut of_two = private(Kind::Cable);
    of_two.place.as_mut().unwrap().address = "198.51.100.0/31".parse().unwrap();
    let unknown = Adapter {
        network: None,
        ..private(Kind::Cable)
    };
    // A phone's own network is no place to ask about: it is a cable.
    let shared = tethering(0);
    for adapter in [
        private(Kind::Other),
        without_gateway,
        down,
        of_two,
        unknown,
        shared,
    ] {
        let scene = Scene::new(&[&key]);
        scene.world.plug(adapter.clone());
        let scene = scene.start(&[Transport::Wifi]);
        sleep(MINUTE).await;
        assert_eq!(scene.state().wifi, WifiState::NoNetwork, "{adapter:?}");
        assert!(scene.world.asked().is_empty(), "{adapter:?}");
    }
    for kind in [
        Kind::Wifi,
        Kind::Cable,
        Kind::Usb { is_standard: false },
        Kind::Usb { is_standard: true },
    ] {
        let scene = Scene::new(&[&key]);
        scene.world.put(0, "other", AT_HOME);
        scene.world.plug(private(kind));
        let scene = scene.start(&[Transport::Wifi]);
        scene.until_connected(Transport::Wifi).await;
    }
}

/// With USB off, a phone at the end of a cable is not found "over Wi-Fi".
#[tokio::test(start_paused = true)]
async fn the_gateway_of_a_usb_network_is_not_on_a_wifi_network() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    let mut adapter = tethering(0);
    adapter.network.as_mut().unwrap().is_private = true;
    scene.world.plug(adapter);
    scene.world.put(0, "usb0", tethered(0));
    let scene = scene.start(&[Transport::Wifi]);
    sleep(MINUTE).await;
    assert!(!scene.world.asked().is_empty());
    assert!(scene.world.calls().is_empty());
}

#[tokio::test(start_paused = true)]
async fn pairing_looks_everywhere_and_turns_on_what_it_used() {
    for (transport, adapter, address) in [
        (Transport::Usb, tethering(0), tethered(0)),
        (Transport::Wifi, home(true), AT_HOME),
    ] {
        let scene = Scene::new(&[]);
        scene.world.plug(adapter.clone());
        let scene = scene.start(&[]);
        sleep(MINUTE).await;
        assert_eq!(scene.world.looks(), 0);

        let (codes, pairing) = scene.supervisor().pair().unwrap();
        let key = PhoneKey::new();
        let code = Code::typed(codes.typed.expose());
        let phone = scene.world.add_newcomer(&key, code);
        scene.world.put(phone, &adapter.id, address);
        let mut steps = pairing.steps();
        let digits = loop {
            if let Some(PairingStep::Asking { digits, .. }) = steps.next().await {
                break digits;
            }
        };
        assert_eq!(scene.world.digits(phone).as_ref(), Some(digits.expose()));
        assert_eq!(scene.state().switches, Switches::default());
        pairing.confirm().unwrap();
        scene.until_connected(transport).await;
        sleep(SECOND).await;
        let switches = scene.state().switches;
        assert!(switches.is_on(transport));
        assert_eq!(
            [switches.usb, switches.wifi]
                .iter()
                .filter(|on| **on)
                .count(),
            1
        );
        assert_eq!(scene.world.greetings(phone), [StatusCode::OK]);
    }
}

#[tokio::test(start_paused = true)]
async fn when_a_code_is_over_nobody_looks_for_its_phone() {
    let scene = Scene::new(&[]);
    scene.world.plug(tethering(0));
    scene.world.plug(home(false));
    let scene = scene.start(&[]);
    let (_, pairing) = scene.supervisor().pair().unwrap();
    // The window asks about the network at this moment.
    let state = scene.until(|state| !state.networks.is_empty()).await;
    assert_eq!(state.wifi, WifiState::NotApproved);
    assert_eq!(state.usb, UsbState::Looking);
    scene
        .supervisor()
        .answer(&state.networks[0].id, true)
        .unwrap();
    scene.until(|state| state.wifi == WifiState::Looking).await;
    sleep(3 * MINUTE).await;
    let mut steps = pairing.steps();
    let step = steps.next().await;
    assert!(matches!(step, Some(PairingStep::Over(PairingEnd::Expired))));
    let asked = scene.world.asked().len();
    assert!(asked > 60);
    sleep(5 * MINUTE).await;
    assert_eq!(scene.world.asked().len(), asked);
    assert_eq!(scene.world.sockets(), 0);
    assert_eq!(scene.state(), LinkState::default());
}

#[tokio::test(start_paused = true)]
async fn turning_a_switch_off_ends_its_sessions() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.put(0, "usb0", tethered(0));
    scene.world.put(0, "wlan", AT_HOME);
    scene.world.plug(tethering(0));
    scene.world.plug(home(true));
    let scene = scene.start(&[Transport::Usb, Transport::Wifi]);
    scene.until_connected(Transport::Usb).await;
    scene.supervisor().switch(Transport::Usb, false).unwrap();
    scene.until_connected(Transport::Wifi).await;
    scene.supervisor().switch(Transport::Wifi, false).unwrap();
    scene.until(|state| state.wifi == WifiState::Off).await;
    sleep(SECOND).await;
    assert_eq!(scene.transports(), [None]);
    let looks = scene.world.looks();
    sleep(5 * MINUTE).await;
    assert_eq!((scene.world.looks(), scene.world.sockets()), (looks, 0));
}

#[tokio::test(start_paused = true)]
async fn a_removed_phone_is_called_once_to_be_told() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.put(0, "usb0", tethered(0));
    scene.world.plug(tethering(0));
    let scene = scene.start(&[Transport::Usb]);
    scene.until_connected(Transport::Usb).await;
    sleep(SECOND).await;
    let id = scene.state().phones[0].device_id.clone();
    scene.desk.link.remove(&id).unwrap();
    sleep(MINUTE).await;
    let greetings = scene.world.greetings(0);
    assert_eq!(greetings, [StatusCode::OK, StatusCode::FORBIDDEN]);
    assert!(scene.state().phones.is_empty());
    assert_eq!(scene.state().usb, UsbState::Idle);
    let asked = scene.world.asked().len();
    sleep(10 * MINUTE).await;
    assert_eq!(scene.world.asked().len(), asked);
    assert_eq!(scene.world.sockets(), 0);
}

#[tokio::test(start_paused = true)]
async fn it_can_be_stopped_at_any_moment() {
    let key = PhoneKey::new();
    for seconds in [0, 1, 30] {
        for is_dropped in [false, true] {
            let mut scene = Scene::new(&[&key]);
            scene.world.put(0, "usb0", tethered(0));
            scene.world.plug(tethering(0));
            // One that is being looked for goes on while the other is connected.
            scene.world.plug(tethering(1));
            scene = scene.start(&[Transport::Usb, Transport::Wifi]);
            sleep(seconds * SECOND).await;
            let supervisor = scene.supervisor.take().unwrap();
            let state = supervisor.state();
            if is_dropped {
                drop(supervisor);
                sleep(SECOND / 10).await;
            } else {
                supervisor.stop().await;
            }
            assert_eq!(*state.borrow(), LinkState::default());
            assert_eq!(scene.world.sockets(), 0);
            let id = scene.desk.devices.paired()[0].device_id.clone();
            assert_eq!(scene.desk.link.transport(&id), None);
            let (looks, asked) = (scene.world.looks(), scene.world.asked().len());
            sleep(MINUTE).await;
            // The system may still have been answering.
            assert!(scene.world.looks() <= looks + 1);
            assert_eq!(scene.world.asked().len(), asked);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn a_socket_that_breaks_is_opened_again() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.put(0, "wlan", AT_HOME);
    scene.world.behave(0, Manners::Silent);
    scene.world.plug(home(true));
    let scene = scene.start(&[Transport::Wifi]);
    sleep(5 * MINUTE).await;
    scene.world.break_sockets();
    scene.world.behave(0, Manners::Answers);
    scene.until_connected(Transport::Wifi).await;
}

#[tokio::test(start_paused = true)]
async fn a_system_that_does_not_answer_for_a_moment_ends_nothing() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.put(0, "usb0", tethered(0));
    scene.world.plug(tethering(0));
    let scene = scene.start(&[Transport::Usb]);
    scene.until_connected(Transport::Usb).await;
    scene.world.mute(true);
    sleep(MINUTE).await;
    assert_eq!(scene.transports(), [Some(Transport::Usb)]);
    scene.world.mute(false);
    scene.world.unplug("usb0");
    scene.until(|state| state.usb == UsbState::Unplugged).await;
}

/// The clocks that measure pauses may stop while the computer sleeps. The time of day does not.
#[tokio::test(start_paused = true)]
async fn after_a_sleep_it_looks_more_often_again() {
    let seconds = Arc::new(AtomicU64::new(1_798_200_000));
    let clock = {
        let seconds = Arc::clone(&seconds);
        WallClock::new(move || {
            SystemTime::UNIX_EPOCH + Duration::from_secs(seconds.load(Ordering::Relaxed))
        })
    };
    let world = World::default();
    world.plug(tethering(0));
    let mut lookout = Lookout::new(Arc::new(world), clock);
    let awake = Instant::now();
    for _ in 0..3 {
        let sight = lookout.next(awake).await;
        assert!(!sight.was_asleep);
        assert_eq!(sight.adapters.unwrap().len(), 1);
        seconds.fetch_add(2, Ordering::Relaxed);
    }
    seconds.fetch_add(3600, Ordering::Relaxed);
    assert!(lookout.next(awake).await.was_asleep);
    assert!(!lookout.next(awake).await.was_asleep);
    // Time without a reason to look is not a sleep.
    lookout.rest();
    seconds.fetch_add(3600, Ordering::Relaxed);
    assert!(!lookout.next(awake).await.was_asleep);
}

#[tokio::test(start_paused = true)]
async fn a_phone_whose_secret_was_lost_has_to_be_paired_again() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.desk.secrets.delete("discovery-key dev_0").unwrap();
    scene.world.plug(tethering(0));
    let scene = scene.start(&[Transport::Usb]);
    let state = scene
        .until(|state| {
            state
                .phones
                .first()
                .is_some_and(|phone| phone.needs_pairing)
        })
        .await;
    assert_eq!(state.phones[0].transport, None);
    sleep(MINUTE).await;
    assert_eq!(scene.world.sockets(), 0);
}

/// Windows can be locked, or the person can be away, when the application starts.
#[tokio::test(start_paused = true)]
async fn a_store_that_refuses_is_asked_again() {
    let key = PhoneKey::new();
    let scene = Scene::new(&[&key]);
    scene.world.put(0, "usb0", tethered(0));
    scene.world.plug(tethering(0));
    scene.desk.secrets.refuse(true);
    let scene = scene.start(&[Transport::Usb]);
    sleep(MINUTE / 2).await;
    assert!(scene.world.asked().is_empty());
    assert!(!scene.state().phones[0].needs_pairing);
    scene.desk.secrets.refuse(false);
    scene.until_connected(Transport::Usb).await;
}

/// Whatever this computer has, the real thing can be asked.
#[test]
fn this_computer_can_be_surveyed() {
    let survey = crate::survey().unwrap();
    assert!(survey.iter().any(|adapter: &Survey| !adapter.over_usb));
}
