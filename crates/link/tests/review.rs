//! What the security review of the link added. The tests that are ignored fail, each because of the
//! defect that its reason names; the others close holes of the tests of the crate.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{
    fs,
    pin::Pin,
    sync::{Arc, Barrier, Mutex, mpsc},
    thread,
    time::Duration,
};

use common::{
    Desk, MINUTE, MemorySecrets, Served,
    ceremony::{Code, Started, encode, random, refusal, seal, transcript},
    clock, middle,
    phone::{Dial, Key, Session},
};
use http_body_util::{BodyExt as _, Full};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
};
use pt_link::{
    Answer, Caller, Codes, Computer, ConfirmError, Devices, Link, Pairing, PairingStep,
    PairingSteps, Routes, Secret, SecretError, SecretStore, Transport,
};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt as _, AsyncWriteExt as _, DuplexStream, copy, duplex, split},
    time::{sleep, timeout},
};

const SECOND: Duration = Duration::from_secs(1);

/// A code on the screen, and what the window follows.
struct Screen {
    codes: Codes,
    pairing: Pairing,
    steps: PairingSteps,
}

impl Screen {
    fn new(link: &Link) -> Self {
        let (codes, pairing) = link.pair().unwrap();
        let steps = pairing.steps();
        Self {
            codes,
            pairing,
            steps,
        }
    }

    fn typed(&self) -> Code {
        Code::typed(self.codes.typed.expose())
    }

    async fn dial(&self, key: &Key) -> Session {
        let (phone, computer) = duplex(64 * 1024);
        let pairing = self.pairing.clone();
        tokio::spawn(async move { pairing.serve(computer, Transport::Wifi).await });
        Session::open(phone, &Dial::with(key)).await.unwrap()
    }

    async fn start(&self, key: &Key) -> Started {
        let session = self.dial(key).await;
        Started::new(session, key, &self.typed()).await.unwrap()
    }

    /// The name and the digits that the person is asked about.
    async fn asking(&mut self) -> (String, String) {
        loop {
            match self.steps.next().await {
                Some(PairingStep::Waiting) => {}
                Some(PairingStep::Asking { name, digits }) => {
                    return (name, digits.expose().clone());
                }
                other => panic!("{other:?}"),
            }
        }
    }

    /// Up to the question. What the phone gets comes later.
    async fn ask(
        &mut self,
        key: &Key,
    ) -> tokio::task::JoinHandle<Result<serde_json::Value, String>> {
        let mut started = self.start(key).await;
        let finish = started.finish("Pixel 9");
        let asked = tokio::spawn(async move { started.send(&finish).await.unwrap() });
        self.asking().await;
        asked
    }
}

/// Somebody photographed the code, and answers the phone before the computer does. The phone cannot
/// tell: the proof is right, and with the typed code no key is expected. So it gets a computer that
/// is not the one on the desk, and nobody was asked anything. The digits do not help: only the
/// computer asks about them.
#[tokio::test(start_paused = true)]
#[ignore = "defect of the document, 4.2: with the typed code nobody confirms the computer to the phone"]
async fn who_photographed_the_code_cannot_pose_as_the_computer() {
    let desk = Desk::new();
    let screen = Screen::new(&desk.link);
    let (key, code) = (Key::new(), screen.typed());
    let (phone, thief) = duplex(64 * 1024);
    middle::pose(thief, key.pin, code.clone());

    let session = Session::open(phone, &Dial::with(&key)).await.unwrap();
    let mut started = Started::new(session, &key, &code).await.unwrap();
    assert!(started.is_genuine);
    let finish = started.finish("Pixel 9");
    let granted = started.send(&finish).await.unwrap();
    // The computer still shows its code, and has not seen any phone.
    assert!(screen.pairing.probe_key().is_some());
    assert!(granted.is_err(), "the phone is paired with the thief");
}

/// "5 chances in a million" counts the starts with the computer, but they can wait, all five, while
/// the phone is made to try again: each time it opens its seal is five chances more.
#[tokio::test(start_paused = true)]
#[ignore = "defect of the document, 4.2: nothing limits how many times the phone opens its seal"]
async fn the_starts_are_all_the_chances_there_are() {
    let desk = Desk::new();
    let mut screen = Screen::new(&desk.link);
    let code = screen.typed();
    let thief = Key::new();
    let mut waiting = Vec::new();
    for _ in 0..5 {
        waiting.push(screen.start(&thief).await);
    }

    let owner = Key::new();
    let match_after = (1..10_000_000).find_map(|times| {
        let nonce: [u8; 16] = random();
        // What the phone shows when the thief, who cannot choose, answers with any nonce.
        let connection = transcript(&thief.pin, &owner.pin, &seal(&nonce), &random::<16>());
        let digits = code.digits(&connection, &nonce);
        let place = waiting.iter().position(|start| start.digits == digits)?;
        Some((times, digits, waiting.swap_remove(place)))
    });
    let (times, on_the_phone, mut start) = match_after.unwrap();
    let finish = start.finish("Pixel 9");
    let _asked = tokio::spawn(async move { start.send(&finish).await });
    let (_, on_the_computer) = screen.asking().await;
    assert_ne!(
        on_the_computer, on_the_phone,
        "the same digits, the {times}th time that the phone tried"
    );
}

/// The name is chosen by who is at the other end, after it knows what the phone of the owner
/// shows. It is on the screen next to the digits, where a person looks for them.
#[tokio::test(start_paused = true)]
#[ignore = "defect: the name of a phone can carry the digits that the person looks for"]
async fn a_name_does_not_carry_six_digits() {
    let desk = Desk::new();
    let names = [
        "482 913",
        "Does your phone show 482 913?",
        "\u{ff14}\u{ff18}\u{ff12} \u{ff19}\u{ff11}\u{ff13}",
    ];
    for name in names {
        let mut screen = Screen::new(&desk.link);
        let mut started = screen.start(&Key::new()).await;
        let finish = started.finish(name);
        let asked = tokio::spawn(async move { started.send(&finish).await });
        let shown = tokio::select! {
            (shown, _) = screen.asking() => shown,
            _ = asked => continue,
        };
        let digits = shown.chars().filter(|c| c.is_numeric()).count();
        assert!(digits < 6, "{shown:?}");
    }
}

/// Whoever is on the way lets the handshake through and nothing after it, once. The computer only
/// sends its PINGs when HTTP/2 has begun, so it never notices.
#[tokio::test(start_paused = true)]
#[ignore = "defect: no limit covers the time between the handshake and the first request"]
async fn a_session_that_never_begins_does_not_keep_the_phone_out() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let id = desk.devices.paired()[0].device_id.clone();
    let (stream, _served) = desk.offer(Transport::Usb);
    let _silent = Dial::with(&key).tls(stream).await.unwrap();

    sleep(60 * MINUTE).await;
    let is_wanted = desk.link.wants(&id, Transport::Usb);
    let comes_back = timeout(MINUTE, desk.connect(&key, Transport::Remote)).await;
    assert_eq!((is_wanted, comes_back.is_ok()), (true, true));
}

/// Answers everything with more than fits in the way.
struct Large;

impl Routes for Large {
    fn answer(
        &self,
        _: Caller,
        _: Request<Incoming>,
    ) -> Pin<Box<dyn Future<Output = Answer> + Send + '_>> {
        let content = Full::new(Bytes::from(vec![7; 4 << 20]));
        let answer = Response::new(content.map_err(|never| match never {}).boxed_unsync());
        Box::pin(async { answer })
    }
}

/// A cable that is pulled when it has carried so much to the phone.
fn cable_pulled_after(limit: u64) -> (DuplexStream, DuplexStream) {
    let (phone, near) = duplex(64 * 1024);
    let (computer, far) = duplex(64 * 1024);
    let (mut from_phone, mut to_phone) = split(near);
    let (from_computer, mut to_computer) = split(far);
    tokio::spawn(async move {
        let mut from_computer = from_computer.take(limit);
        tokio::select! {
            _ = copy(&mut from_phone, &mut to_computer) => {}
            _ = copy(&mut from_computer, &mut to_phone) => {}
        }
        let _ = to_phone.flush().await;
        // Neither end hears that the other is gone.
        std::future::pending::<()>().await;
        drop((from_phone, to_phone, from_computer, to_computer));
    });
    (phone, computer)
}

/// `docs/phone-link.md`, 3.3: a pulled cable is noticed in ten seconds. Not while something large is
/// on its way: the goodbye of HTTP/2 waits behind it, and the connection waits for the goodbye.
#[tokio::test(start_paused = true)]
#[ignore = "defect: a session whose way is full does not end when its PING fails"]
async fn a_cable_pulled_in_the_middle_of_a_download_is_noticed() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let id = desk.devices.paired()[0].device_id.clone();
    let (devices, routes) = (Arc::clone(&desk.devices), Arc::new(Large));
    let link = Link::open(&*desk.secrets, devices, Computer::default(), routes).unwrap();
    let (phone, computer) = cable_pulled_after(1 << 20);
    let _served: Served = tokio::spawn({
        let link = link.clone();
        async move { link.serve(computer, Transport::Usb).await }
    });
    let mut phone = Session::open(phone, &Dial::with(&key)).await.unwrap();
    let _download = tokio::spawn(async move { phone.get("/api/phone/large").await.is_ok() });

    sleep(SECOND).await;
    assert_eq!(link.transport(&id), Some(Transport::Usb));
    sleep(60 * MINUTE).await;
    assert_eq!(link.transport(&id), None);
}

/// Pairing again fails, and with it goes what was there before.
#[tokio::test(start_paused = true)]
#[ignore = "defect: undoing a pairing deletes the discovery key that the phone had"]
async fn a_phone_that_cannot_be_paired_again_stays_as_it_was() {
    let desk = Desk::new();
    let key = Key::new();
    let mut screen = Screen::new(&desk.link);
    let asked = screen.ask(&key).await;
    let phone = screen.pairing.confirm().unwrap();
    asked.await.unwrap().unwrap();
    let before = desk.devices.discovery_key(&phone.device_id).unwrap();

    let mut screen = Screen::new(&desk.link);
    let _asked = screen.ask(&key).await;
    // No file can take the place of a folder.
    fs::remove_file(desk.file()).unwrap();
    fs::create_dir_all(desk.file().join("in the way")).unwrap();
    let confirmed = screen.pairing.confirm();
    assert!(matches!(confirmed, Err(ConfirmError::NotStored(_))));
    assert_eq!(desk.devices.paired(), std::slice::from_ref(&phone));
    let after = desk.devices.discovery_key(&phone.device_id).unwrap();
    assert!(after.map(|key| *key.expose()) == before.map(|key| *key.expose()));
}

/// The list goes back to what it was before the pairing, and forgets what happened in between. It
/// takes luck, so it is tried many times.
#[tokio::test(start_paused = true)]
#[ignore = "defect: undoing a pairing undoes a removal made at the same time"]
async fn a_removed_phone_does_not_come_back_when_a_pairing_fails() {
    let phones: Vec<Key> = (0..12).map(|_| Key::new()).collect();
    let phones: Vec<&Key> = phones.iter().collect();
    for round in 0..1500 {
        let desk = Desk::with(&phones);
        let paired = desk.devices.paired();
        let mut screen = Screen::new(&desk.link);
        let _asked = screen.ask(&Key::new()).await;
        // Nothing can be written from now on, and that is known at once.
        fs::remove_dir_all(desk.file().parent().unwrap()).unwrap();
        let ready = Arc::new(Barrier::new(4));
        // About what the first half of undoing takes: it is between the two that it goes wrong.
        let pause = Duration::from_micros(240 + round % 12 * 5);
        let removing: Vec<_> = paired
            .chunks(4)
            .map(|some| {
                let (link, some, ready) = (desk.link.clone(), some.to_vec(), Arc::clone(&ready));
                thread::spawn(move || {
                    ready.wait();
                    for phone in some {
                        let since = std::time::Instant::now();
                        while since.elapsed() < pause {
                            std::hint::spin_loop();
                        }
                        link.remove(&phone.device_id).unwrap_err();
                    }
                })
            })
            .collect();
        ready.wait();
        screen.pairing.confirm().unwrap_err();
        for thread in removing {
            thread.join().unwrap();
        }
        let back = desk.devices.paired().len();
        assert_eq!(back, 0, "removed phones are paired again, in round {round}");
    }
}

/// The same phone, the same code and the same computer: only the connection is another.
#[tokio::test(start_paused = true)]
async fn a_proof_is_worth_nothing_on_another_connection() {
    let desk = Desk::new();
    let screen = Screen::new(&desk.link);
    let key = Key::new();
    let first = screen.start(&key).await;
    let mut second = screen.start(&key).await;
    let answer = second.send(&first.finish("Pixel 9")).await.unwrap();
    assert_eq!(answer.unwrap_err(), "403 code_invalid");
    // Nor does the proof of the computer serve as that of the phone.
    let mut third = screen.start(&key).await;
    let mut finish = third.finish("Pixel 9");
    let reflected = third.code.computer_proof(&third.transcript);
    finish["proof"] = encode(&reflected).into();
    let answer = third.send(&finish).await.unwrap();
    assert_eq!(answer.unwrap_err(), "403 code_invalid");
}

#[tokio::test(start_paused = true)]
async fn two_starts_at_once_on_a_connection_are_one() {
    let desk = Desk::new();
    let mut screen = Screen::new(&desk.link);
    let key = Key::new();
    let mut session = screen.dial(&key).await;
    let mut same = session.another();
    let start = json!({"protocol": 2, "seal": encode(&[0; 32])});
    let (one, other) = tokio::join!(
        session.post("/api/phone/pair/start", &start),
        same.post("/api/phone/pair/start", &start),
    );
    let answers = [one, other].map(|answer| refusal(answer.unwrap()));
    assert_eq!(answers.iter().filter(|answer| answer.is_ok()).count(), 1);
    // And it counted as one: four more are left.
    for _ in 0..3 {
        screen.start(&key).await;
    }
    screen.ask(&key).await;
}

/// A credential store that waits for the person.
struct Locked {
    secrets: MemorySecrets,
    asked: mpsc::Sender<()>,
    unlocked: Mutex<mpsc::Receiver<()>>,
}

impl SecretStore for Locked {
    fn read(&self, name: &str) -> Result<Option<Secret<Vec<u8>>>, SecretError> {
        self.secrets.read(name)
    }

    fn write(&self, name: &str, secret: &Secret<Vec<u8>>) -> Result<(), SecretError> {
        self.asked.send(()).unwrap();
        self.unlocked.lock().unwrap().recv().unwrap();
        self.secrets.write(name, secret)
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        self.secrets.delete(name)
    }
}

/// After the yes, neither the button, nor another code, nor the minute that ends changes what
/// happens: the phone and the window hear the same.
#[tokio::test(start_paused = true)]
async fn a_yes_that_is_being_written_stands() {
    let desk = Desk::new();
    let (asked_to_unlock, asks) = mpsc::channel();
    let (unlock, unlocked) = mpsc::channel();
    let locked = Arc::new(Locked {
        secrets: MemorySecrets::default(),
        asked: asked_to_unlock,
        unlocked: Mutex::new(unlocked),
    });
    let list = desk.file().with_file_name("others.json");
    let devices = Arc::new(Devices::open(&list, locked, clock()).unwrap());
    let routes = desk.routes.clone();
    let computer = Computer::default();
    let link = Link::open(&*desk.secrets, Arc::clone(&devices), computer, routes).unwrap();

    let mut screen = Screen::new(&link);
    let granted = screen.ask(&Key::new()).await;
    let confirming = thread::spawn({
        let pairing = screen.pairing.clone();
        move || pairing.confirm()
    });
    asks.recv().unwrap();
    screen.pairing.cancel();
    let next = Screen::new(&link);
    assert!(matches!(
        screen.pairing.confirm(),
        Err(ConfirmError::NobodyAsks)
    ));
    // The code that was drawn meanwhile has a life of its own.
    assert!(next.pairing.probe_key().is_some());
    sleep(2 * MINUTE).await;
    assert!(!granted.is_finished());
    assert!(devices.paired().is_empty());

    unlock.send(()).unwrap();
    let phone = confirming.join().unwrap().unwrap();
    let granted = granted.await.unwrap().unwrap();
    assert_eq!(granted["device_id"], phone.device_id.as_str());
    assert!(matches!(
        screen.steps.next().await,
        Some(PairingStep::Paired(paired)) if paired == phone
    ));
}

/// It is recognized, and then waits to know whether its better session answers.
#[tokio::test(start_paused = true)]
async fn a_phone_that_is_removed_while_it_waits_gets_nothing() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let id = desk.devices.paired()[0].device_id.clone();
    let (_usb, _served, cable) = desk.connect_by_cable(&key, Transport::Usb).await;
    cable.pull();
    let (stream, _served) = desk.offer(Transport::Wifi);
    let mut wifi = Session::open(stream, &Dial::with(&key)).await.unwrap();
    let mut early = wifi.another();
    let jobs = tokio::spawn(async move { early.get("/api/phone/jobs").await.unwrap() });
    sleep(SECOND).await;
    assert!(!jobs.is_finished());
    desk.link.remove(&id).unwrap();
    let (status, answer) = jobs.await.unwrap();
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(answer["code"], "device_revoked");
    let answer = wifi.get("/api/phone/hello").await.unwrap();
    assert_eq!(refusal(answer).unwrap_err(), "403 device_revoked");
}
