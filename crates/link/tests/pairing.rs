//! Pairing over a pipe in memory, with a phone and with somebody in the middle, both written from
//! `docs/phone-link.md`, 4.2. The clock is Tokio's, paused.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::time::Duration;

use common::{
    Cable, Desk, MINUTE, Served,
    ceremony::{Code, Started, decode, encode, random, refusal, seal, transcript},
    middle,
    phone::{Dial, Key, Session},
};
use data_encoding::HEXLOWER;
use hyper::Method;
use pt_link::{
    Codes, ConfirmError, Pairing, PairingEnd, PairingStep, PairingSteps, Pin, SessionError,
    Transport,
};
use serde_json::{Value, json};
use tokio::{
    io::duplex,
    time::{Instant, sleep},
};

const SECOND: Duration = Duration::from_secs(1);

/// A computer that shows its codes.
struct Window {
    desk: Desk,
    pairing: Pairing,
    codes: Codes,
    steps: PairingSteps,
}

impl Window {
    async fn new() -> Self {
        Self::of(Desk::new()).await
    }

    async fn of(desk: Desk) -> Self {
        let (codes, pairing) = desk.link.pair().unwrap();
        let mut steps = pairing.steps();
        assert!(matches!(steps.next().await, Some(PairingStep::Waiting)));
        Self {
            desk,
            pairing,
            codes,
            steps,
        }
    }

    fn scanned(&self) -> Code {
        Code::scan(self.codes.qr.expose())
    }

    fn typed(&self) -> Code {
        Code::typed(self.codes.typed.expose())
    }

    fn serve(&self, stream: tokio::io::DuplexStream) -> Served {
        let pairing = self.pairing.clone();
        tokio::spawn(async move { pairing.serve(stream, Transport::Wifi).await })
    }

    async fn dial(&self, key: &Key, computer: Option<Pin>) -> (Session, Served) {
        let (phone, computer_end) = duplex(64 * 1024);
        let served = self.serve(computer_end);
        let dial = Dial {
            computer,
            ..Dial::with(key)
        };
        (Session::open(phone, &dial).await.unwrap(), served)
    }

    async fn start(&self, key: &Key) -> Result<Started, String> {
        let code = self.scanned();
        let (session, _) = self.dial(key, code.computer).await;
        Started::new(session, key, &code).await
    }

    /// Up to the question to the person. What the phone gets comes later.
    async fn ask(&mut self, key: &Key) -> (Asked, String) {
        let mut started = self.start(key).await.unwrap();
        assert!(started.is_genuine);
        let digits = started.digits.clone();
        let finish = started.finish("Pixel 9");
        let asked = tokio::spawn(async move { started.send(&finish).await.unwrap() });
        let (name, shown) = self.asking().await;
        assert_eq!((name.as_str(), &shown), ("Pixel 9", &digits));
        (asked, digits)
    }

    async fn asking(&mut self) -> (String, String) {
        match self.steps.next().await {
            Some(PairingStep::Asking { name, digits }) => (name, digits.expose().clone()),
            other => panic!("{other:?}"),
        }
    }

    async fn end(&mut self) -> PairingEnd {
        match self.steps.next().await {
            Some(PairingStep::Over(end)) => {
                assert!(self.steps.next().await.is_none());
                assert!(self.pairing.probe_key().is_none());
                end
            }
            other => panic!("{other:?}"),
        }
    }
}

type Asked = tokio::task::JoinHandle<Result<Value, String>>;

#[test]
fn the_phone_of_these_tests_computes_as_the_vectors_say() {
    let vectors: Value = serde_json::from_str(include_str!("vectors.json")).unwrap();
    for pairing in vectors["pairings"].as_array().unwrap() {
        let bytes = |name: &str| {
            let text = pairing[name].as_str().unwrap();
            HEXLOWER.decode(text.as_bytes()).unwrap()
        };
        let pin = |name: &str| -> Pin { serde_json::from_value(pairing[name].clone()).unwrap() };
        let code = Code::scan(pairing["qr"].as_str().unwrap());
        assert_eq!(code.secret, bytes("secret"));
        assert_eq!(code.computer, Some(pin("computer_pin")));
        assert_eq!(
            Code::typed(pairing["typed"].as_str().unwrap()).secret,
            code.secret
        );
        assert_eq!(code.probe_key(), bytes("probe_key"));
        let nonce = bytes("phone_nonce");
        assert_eq!(seal(&nonce), bytes("phone_seal"));
        let transcript = transcript(
            &pin("computer_pin"),
            &pin("phone_pin"),
            &seal(&nonce),
            &bytes("computer_nonce"),
        );
        assert_eq!(transcript, bytes("transcript"));
        assert_eq!(code.computer_proof(&transcript), bytes("computer_proof"));
        assert_eq!(code.phone_proof(&transcript, &nonce), bytes("phone_proof"));
        assert_eq!(code.digits(&transcript, &nonce), pairing["digits"]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_phone_pairs_with_either_code_and_comes_back() {
    for by_hand in [false, true] {
        let mut window = Window::new().await;
        assert_eq!(window.codes.expires_in, 2 * MINUTE);
        let code = if by_hand {
            window.typed()
        } else {
            window.scanned()
        };
        assert_eq!(code.secret, window.typed().secret);
        let probe_key = window.pairing.probe_key().unwrap();
        assert_eq!(probe_key.expose().as_slice(), code.probe_key());

        let key = Key::new();
        let (session, served) = window.dial(&key, code.computer).await;
        let mut started = Started::new(session, &key, &code).await.unwrap();
        assert!(started.is_genuine);
        let finish = started.finish(" Pixel\u{202e} 9\n");
        let digits = started.digits.clone();
        let asked = tokio::spawn(async move { started.send(&finish).await.unwrap() });
        assert_eq!(window.asking().await, ("Pixel 9".into(), digits));
        assert!(
            window.pairing.probe_key().is_none(),
            "the code is destroyed"
        );
        // Nothing is stored before the person says so.
        sleep(59 * SECOND).await;
        assert!(!asked.is_finished());
        assert!(window.desk.devices.paired().is_empty());

        let phone = window.pairing.confirm().unwrap();
        assert!(matches!(
            window.steps.next().await,
            Some(PairingStep::Paired(paired)) if paired == phone
        ));
        assert!(window.steps.next().await.is_none());
        let granted = asked.await.unwrap().unwrap();
        let discovery_key = window.desk.devices.discovery_key(&phone.device_id);
        let discovery_key = discovery_key.unwrap().unwrap();
        // The connection ends, and the next one is an ordinary session.
        served.await.unwrap().unwrap();
        let (mut session, _served) = window.desk.connect(&key, Transport::Usb).await;
        let (_, hello) = session.get("/api/phone/hello").await.unwrap();
        assert_eq!(
            granted,
            json!({
                "device_id": hello["device_id"],
                "computer_id": hello["computer_id"],
                "library_id": "lib_example1",
                "name": "Study desk",
                "discovery_key": encode(discovery_key.expose()),
            })
        );
        assert_eq!(phone.device_id.as_str(), hello["device_id"]);
        assert_eq!(phone.name, "Pixel 9");
        assert_eq!(phone.pin, key.pin);
        sleep(60 * MINUTE).await;
        assert_eq!(window.desk.devices.paired().len(), 1);
    }
}

#[tokio::test(start_paused = true)]
async fn a_phone_that_never_comes_back_is_removed() {
    let mut window = Window::new().await;
    let key = Key::new();
    let (asked, _) = window.ask(&key).await;
    window.pairing.confirm().unwrap();
    asked.await.unwrap().unwrap();
    sleep(10 * MINUTE - SECOND).await;
    assert_eq!(window.desk.devices.paired().len(), 1);
    sleep(SECOND).await;
    assert!(window.desk.devices.paired().is_empty());
    let (stream, _served) = window.desk.offer(Transport::Usb);
    let mut late = Session::open(stream, &Dial::with(&key)).await.unwrap();
    let answer = late.get("/api/phone/hello").await.unwrap();
    assert_eq!(refusal(answer).unwrap_err(), "403 device_revoked");
}

/// With the QR code the phone knows which computer it wants.
#[tokio::test(start_paused = true)]
async fn somebody_in_the_middle_of_the_qr_code_gets_nothing() {
    let window = Window::new().await;
    let key = Key::new();
    for photographed in [None, Some(window.scanned())] {
        let (phone, near) = duplex(64 * 1024);
        let (computer, far) = duplex(64 * 1024);
        let _served = window.serve(computer);
        let sitting = middle::sit(near, far, key.clone(), photographed);
        let dial = Dial {
            computer: window.scanned().computer,
            ..Dial::with(&key)
        };
        assert!(Session::open(phone, &dial).await.is_err());
        // The phone hung up during the handshake: it had said nothing.
        assert!(sitting.await.unwrap().is_err());
    }
}

/// With the typed code the phone trusts nobody until it sees the proof.
#[tokio::test(start_paused = true)]
async fn somebody_in_the_middle_who_does_not_know_the_code_cannot_give_a_proof() {
    let window = Window::new().await;
    let (key, code) = (Key::new(), window.typed());
    let (phone, near) = duplex(64 * 1024);
    let (computer, far) = duplex(64 * 1024);
    let _served = window.serve(computer);
    middle::sit(near, far, key.clone(), None);
    let session = Session::open(phone, &Dial::with(&key)).await.unwrap();
    let mut started = Started::new(session, &key, &code).await.unwrap();
    // What it relays is the proof of the computer, for another connection.
    assert!(!started.is_genuine);

    // A phone stops here. If one went on, the computer would not take its proof either.
    let finish = started.finish("Pixel 9");
    let answer = started.send(&finish).await.unwrap();
    assert_eq!(answer.unwrap_err(), "403 code_invalid");
    assert!(window.pairing.probe_key().is_some());
}

/// The case for which the digits exist: both proofs are right, and only the person can tell. The
/// middle repeats the seal and the nonces of each side to the other, so that nothing differs but
/// the keys. One time in a million the digits are the same and this fails.
#[tokio::test(start_paused = true)]
async fn somebody_in_the_middle_who_photographed_the_code_shows_other_digits() {
    let mut window = Window::new().await;
    let (key, code) = (Key::new(), window.typed());
    let (phone, near) = duplex(64 * 1024);
    let (computer, far) = duplex(64 * 1024);
    let _served = window.serve(computer);
    middle::sit(near, far, key.clone(), Some(code.clone()));
    let session = Session::open(phone, &Dial::with(&key)).await.unwrap();
    let mut started = Started::new(session, &key, &code).await.unwrap();
    assert!(
        started.is_genuine,
        "the proof that the middle makes is right"
    );
    let on_the_phone = started.digits.clone();
    let finish = started.finish("Pixel 9");
    let asked = tokio::spawn(async move { started.send(&finish).await.unwrap() });
    // And so is the one it gives to the computer, or nobody would be asked.
    let (name, on_the_computer) = window.asking().await;
    assert_eq!(name, "Pixel 9");
    assert_ne!(on_the_computer, on_the_phone);

    window.pairing.cancel();
    assert_eq!(window.end().await, PairingEnd::Cancelled);
    assert_eq!(asked.await.unwrap().unwrap_err(), "403 not_confirmed");
    assert!(window.desk.devices.paired().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_code_lasts_two_minutes() {
    let mut window = Window::new().await;
    let keys = [Key::new(), Key::new()];
    sleep(2 * MINUTE - SECOND).await;
    let mut started = window.start(&keys[0]).await.unwrap();
    let (mut late, served) = window.dial(&keys[1], None).await;
    let since = Instant::now();
    // Nobody touches anything, and it ends on time.
    assert_eq!(window.end().await, PairingEnd::Expired);
    assert_eq!(since.elapsed().as_millis().div_ceil(1000), 1);

    let finish = started.finish("Pixel 9");
    // The connections are told to end, and what was already on its way is refused.
    if let Ok(answer) = started.send(&finish).await {
        assert_eq!(answer.unwrap_err(), "403 code_expired");
    }
    // Who had not asked yet, and who comes later, hear why.
    let start = json!({"protocol": 2, "seal": encode(&[0; 32])});
    let answer = late.post("/api/phone/pair/start", &start).await.unwrap();
    assert_eq!(refusal(answer).unwrap_err(), "403 code_expired");
    let refused = window.start(&keys[1]).await.err();
    assert_eq!(refused.unwrap(), "403 code_expired");
    served.await.unwrap().unwrap();
    assert_eq!(since.elapsed().as_secs(), 11);
    assert!(matches!(
        window.pairing.confirm(),
        Err(ConfirmError::NobodyAsks)
    ));
}

#[tokio::test(start_paused = true)]
async fn the_code_works_once() {
    let mut window = Window::new().await;
    let (owner, thief) = (Key::new(), Key::new());
    let mut of_owner = window.start(&owner).await.unwrap();
    // Whoever photographed the code was faster.
    let (_asked, _) = window.ask(&thief).await;
    let finish = of_owner.finish("The phone of the owner");
    let answer = of_owner.send(&finish).await.unwrap();
    assert_eq!(answer.unwrap_err(), "403 code_used");
    let again = window.start(&owner).await.err();
    assert_eq!(again.unwrap(), "403 code_used");
    window.pairing.cancel();
    assert_eq!(window.end().await, PairingEnd::Cancelled);
}

#[tokio::test(start_paused = true)]
async fn the_code_admits_five_starts() {
    let mut window = Window::new().await;
    let key = Key::new();
    // One goes on and fails, the others do not even go on.
    let mut first = window.start(&key).await.unwrap();
    let mut finish = first.finish("Pixel 9");
    finish["proof"] = encode(&[7; 32]).into();
    let answer = first.send(&finish).await.unwrap();
    assert_eq!(answer.unwrap_err(), "403 code_invalid");
    for _ in 1..4 {
        window.start(&key).await.unwrap();
    }
    let mut fifth = window.start(&key).await.unwrap();
    // A second one on the same connection is refused, and does not count.
    let start = json!({"protocol": 2, "seal": encode(&[0; 32])});
    let answer = fifth.session.post("/api/phone/pair/start", &start).await;
    assert_eq!(refusal(answer.unwrap()).unwrap_err(), "400 invalid_request");
    assert!(window.pairing.probe_key().is_some());

    let sixth = window.start(&key).await.err();
    assert_eq!(sixth.unwrap(), "403 code_locked");
    assert_eq!(window.end().await, PairingEnd::TooManyStarts);
}

#[tokio::test(start_paused = true)]
async fn the_fifth_start_still_pairs() {
    let mut window = Window::new().await;
    let key = Key::new();
    for _ in 0..4 {
        window.start(&key).await.unwrap();
    }
    let (asked, _) = window.ask(&key).await;
    window.pairing.confirm().unwrap();
    asked.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn each_start_has_one_chance_to_finish() {
    let mut window = Window::new().await;
    let key = Key::new();
    for wrong in ["nonce", "proof"] {
        let mut started = window.start(&key).await.unwrap();
        let right = started.finish("Pixel 9");
        let mut finish = right.clone();
        if wrong == "nonce" {
            // With a proof that fits it, but it is not the one that was sealed.
            started.nonce = random();
            finish = started.finish("Pixel 9");
        } else {
            let mut proof = decode(&right["proof"]);
            proof[31] ^= 1;
            finish["proof"] = encode(&proof).into();
        }
        let answer = started.send(&finish).await.unwrap();
        assert_eq!(answer.unwrap_err(), "403 code_invalid", "{wrong}");
        let answer = started.send(&right).await.unwrap();
        assert_eq!(answer.unwrap_err(), "400 invalid_request", "{wrong}");
    }
    // The code still works for a phone that does it well.
    window.ask(&key).await;
}

#[tokio::test(start_paused = true)]
async fn the_person_has_a_minute() {
    let mut window = Window::new().await;
    let since = Instant::now();
    let (asked, _) = window.ask(&Key::new()).await;
    assert_eq!(window.end().await, PairingEnd::NotConfirmed);
    assert_eq!(since.elapsed().as_secs(), 60);
    assert_eq!(asked.await.unwrap().unwrap_err(), "403 not_confirmed");
    assert!(matches!(
        window.pairing.confirm(),
        Err(ConfirmError::NobodyAsks)
    ));
    assert!(window.desk.devices.paired().is_empty());
}

#[tokio::test(start_paused = true)]
async fn the_question_can_outlast_the_code() {
    let mut window = Window::new().await;
    sleep(2 * MINUTE - SECOND).await;
    let (asked, _) = window.ask(&Key::new()).await;
    sleep(50 * SECOND).await;
    window.pairing.confirm().unwrap();
    asked.await.unwrap().unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_phone_that_leaves_is_not_asked_about() {
    let mut window = Window::new().await;
    let (asked, _) = window.ask(&Key::new()).await;
    asked.abort();
    assert_eq!(window.end().await, PairingEnd::PhoneLeft);
    assert!(matches!(
        window.pairing.confirm(),
        Err(ConfirmError::NobodyAsks)
    ));
    assert!(window.desk.devices.paired().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_phone_whose_cable_is_pulled_has_left() {
    let mut window = Window::new().await;
    let (key, code) = (Key::new(), window.scanned());
    let (phone, computer, cable) = Cable::new();
    let served = window.serve(computer);
    let session = Session::open(phone, &Dial::with(&key)).await.unwrap();
    let mut started = Started::new(session, &key, &code).await.unwrap();
    let finish = started.finish("Pixel 9");
    let _asked = tokio::spawn(async move { started.send(&finish).await });
    window.asking().await;
    cable.pull();
    let since = Instant::now();
    assert_eq!(window.end().await, PairingEnd::PhoneLeft);
    assert!(since.elapsed() <= 10 * SECOND, "{:?}", since.elapsed());
    assert!(matches!(served.await.unwrap(), Err(SessionError::Lost(_))));
}

#[tokio::test(start_paused = true)]
async fn a_phone_that_cannot_be_stored_is_not_paired() {
    let mut window = Window::new().await;
    let (asked, _) = window.ask(&Key::new()).await;
    window.desk.secrets.refuse(true);
    assert!(matches!(
        window.pairing.confirm(),
        Err(ConfirmError::NotStored(_))
    ));
    assert_eq!(window.end().await, PairingEnd::NotStored);
    assert_eq!(asked.await.unwrap().unwrap_err(), "500 server_error");
    assert!(window.desk.devices.paired().is_empty());
}

#[tokio::test(start_paused = true)]
async fn another_code_ends_the_one_before() {
    let mut first = Window::new().await;
    let mut waiting = first.start(&Key::new()).await.unwrap();
    let (codes, second) = first.desk.link.pair().unwrap();
    assert_eq!(first.end().await, PairingEnd::Cancelled);
    assert_ne!(codes.typed.expose(), first.codes.typed.expose());
    let finish = waiting.finish("Pixel 9");
    if let Ok(answer) = waiting.send(&finish).await {
        assert_eq!(answer.unwrap_err(), "403 code_invalid");
    }
    assert!(second.probe_key().is_some());
}

#[tokio::test(start_paused = true)]
async fn a_key_that_is_not_known_gets_two_routes_and_nothing_else() {
    let paired = Key::new();
    let window = Window::of(Desk::with(&[&paired])).await;
    // Not even for a phone that is paired: that is what its session is for.
    for key in [Key::new(), paired.clone()] {
        let (mut session, _served) = window.dial(&key, None).await;
        for (method, path) in [
            (Method::GET, "/api/phone/hello"),
            (Method::GET, "/api/phone/jobs"),
            (Method::DELETE, "/api/phone/devices/self"),
            (Method::GET, "/api/phone/pair/start"),
            (Method::POST, "/api/phone/pair"),
            (Method::POST, "/api/phone/pair/start/"),
        ] {
            let answer = session.send(method, path, String::new()).await.unwrap();
            assert_eq!(refusal(answer).unwrap_err(), "404 unknown_route", "{path}");
        }
    }
    assert!(window.desk.routes.callers.lock().unwrap().is_empty());
    // Nor does an ordinary session pair.
    let (mut session, _served) = window.desk.connect(&paired, Transport::Usb).await;
    let start = json!({"protocol": 2, "seal": encode(&[0; 32])});
    let answer = session.post("/api/phone/pair/start", &start).await.unwrap();
    assert_eq!(refusal(answer).unwrap_err(), "404 unknown_route");
}

/// Otherwise the pin in the transcript would mean nothing.
#[tokio::test(start_paused = true)]
async fn a_phone_has_to_hold_the_key_that_it_shows() {
    let window = Window::new().await;
    let (phone, computer) = duplex(64 * 1024);
    let served = window.serve(computer);
    let dial = Dial::with(&Key::new().posing_as(&Key::new()));
    if let Ok(mut session) = Session::open(phone, &dial).await {
        let start = json!({"protocol": 2, "seal": encode(&[0; 32])});
        let answer = session.post("/api/phone/pair/start", &start).await;
        assert!(answer.is_err());
    }
    let served = served.await.unwrap();
    assert!(matches!(served, Err(SessionError::Handshake(_))));
}

#[tokio::test(start_paused = true)]
async fn nobody_pairs_from_far_away() {
    let window = Window::new().await;
    let (_phone, computer) = duplex(1024);
    let served = window.pairing.serve(computer, Transport::Remote).await;
    assert!(matches!(served, Err(SessionError::Away)));
}

#[tokio::test(start_paused = true)]
async fn what_makes_no_sense_is_refused_and_does_not_count() {
    let mut window = Window::new().await;
    let key = Key::new();
    let (mut session, _served) = window.dial(&key, None).await;
    let good = encode(&[0; 32]);
    let bodies = [
        json!({"protocol": 1, "seal": good}),
        json!({"protocol": 3, "seal": good}),
        json!({"seal": good}),
        json!({"protocol": 2}),
        json!({"protocol": 2, "seal": encode(&[0; 31])}),
        json!({"protocol": 2, "seal": encode(&[0; 33])}),
        json!({"protocol": 2, "seal": format!("{good}=")}),
        json!({"protocol": 2, "seal": "+".repeat(43)}),
        json!([]),
    ];
    for body in bodies {
        let answer = session.post("/api/phone/pair/start", &body).await.unwrap();
        assert_eq!(
            refusal(answer).unwrap_err(),
            "400 invalid_request",
            "{body}"
        );
    }
    let long = json!({"protocol": 2, "seal": good, "more": "a".repeat(16 * 1024)});
    let answer = session.post("/api/phone/pair/start", &long).await.unwrap();
    assert_eq!(refusal(answer).unwrap_err(), "413 too_large");

    // The same connection can still start.
    let mut started = Started::new(session, &key, &window.typed()).await.unwrap();
    for name in ["", " \u{200b}", &"a".repeat(61)] {
        let answer = started.send(&started.finish(name)).await.unwrap();
        assert_eq!(answer.unwrap_err(), "400 invalid_request", "{name:?}");
    }
    let finish = started.finish("Pixel 9");
    let _asked = tokio::spawn(async move { started.send(&finish).await });
    assert_eq!(window.asking().await.0, "Pixel 9");
}

#[tokio::test(start_paused = true)]
async fn finishing_needs_a_start() {
    let window = Window::new().await;
    let key = Key::new();
    let (mut session, _served) = window.dial(&key, None).await;
    let finish = json!({
        "nonce": encode(&[0; 16]),
        "proof": encode(&[0; 32]),
        "name": "Pixel 9",
    });
    let answer = session.post("/api/phone/pair/finish", &finish).await;
    assert_eq!(refusal(answer.unwrap()).unwrap_err(), "400 invalid_request");
}
