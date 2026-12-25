//! The session over a pipe in memory: who gets in, what the rules of `docs/phone-link.md`, 3, do
//! with several sessions, and how one ends. The clock is Tokio's, paused: nothing here waits.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::time::Duration;

use common::{
    Cable, DAY, Desk, MINUTE, START, Served,
    phone::{Dial, Key, Session},
};
use hyper::{Method, StatusCode};
use pt_link::{Caller, Refusal, SessionError, Transport};
use rustls::{
    AlertDescription, Error as TlsError, HandshakeKind,
    crypto::aws_lc_rs::kx_group::{SECP256R1, SECP384R1, X25519, X25519MLKEM768},
    version::TLS12,
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt as _, duplex},
    time::{Instant, sleep},
};

const REMOVED: &str = "device_revoked";

async fn end(served: Served) -> Result<(), SessionError> {
    served.await.unwrap()
}

/// What a phone gets that dials like this, and why the computer refused.
async fn refused(desk: &Desk, dial: &Dial) -> SessionError {
    refused_over(desk, dial, Transport::Wifi).await
}

async fn refused_over(desk: &Desk, dial: &Dial, transport: Transport) -> SessionError {
    let (stream, served) = desk.offer(transport);
    // With TLS 1.3 the phone ends its handshake before the computer has seen its key.
    if let Ok(mut phone) = Session::open(stream, dial).await {
        phone.get("/api/phone/hello").await.unwrap_err();
    }
    end(served).await.unwrap_err()
}

#[tokio::test(start_paused = true)]
async fn hello_says_who_is_who() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    for (transport, name) in [
        (Transport::Usb, "usb"),
        (Transport::Wifi, "wifi"),
        (Transport::Remote, "remote"),
    ] {
        let (stream, served) = desk.offer(transport);
        let mut phone = Session::open(stream, &Dial::with(&key)).await.unwrap();
        let (status, hello) = phone.get("/api/phone/hello").await.unwrap();
        assert_eq!(status, StatusCode::OK);
        let computer_id = hello["computer_id"].as_str().unwrap();
        assert!(computer_id.starts_with("srv_") && computer_id.len() == 30);
        assert_eq!(
            hello,
            json!({
                "protocol": 2,
                "api_version": 8,
                "computer_id": computer_id,
                "library_id": "lib_example1",
                "device_id": "dev_0",
                "name": "Study desk",
                "transport": name,
                "capabilities": {"link_downloads": true},
            })
        );
        drop(phone);
        let _ = end(served).await;
    }
}

#[tokio::test(start_paused = true)]
async fn only_a_paired_phone_gets_in() {
    let key = Key::new();
    let stranger = Key::new();
    let desk = Desk::with(&[&key]);
    let without_key = Dial {
        key: None,
        ..Dial::with(&key)
    };
    for dial in [
        Dial::with(&stranger),
        without_key,
        // The pin is right, and the signature is not of that key.
        Dial::with(&stranger.posing_as(&key)),
    ] {
        let why = refused(&desk, &dial).await;
        assert!(matches!(why, SessionError::Handshake(_)), "{why:?}");
    }
    assert!(desk.routes.callers.lock().unwrap().is_empty());
}

#[tokio::test(start_paused = true)]
async fn only_keys_of_one_kind_are_taken() {
    for kind in [&rcgen::PKCS_ECDSA_P384_SHA384, &rcgen::PKCS_ED25519] {
        let key = Key::of_kind(kind);
        let desk = Desk::with(&[&key]);
        let why = refused(&desk, &Dial::with(&key)).await;
        assert!(matches!(why, SessionError::Handshake(_)), "{why:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_phone_refuses_a_computer_that_is_not_its_own() {
    let key = Key::new();
    let own = Desk::with(&[&key]);
    let other = Desk::with(&[&key]);
    let (phone, _served) = own.connect(&key, Transport::Wifi).await;
    let dial = Dial {
        computer: Some(phone.computer),
        ..Dial::with(&key)
    };
    let (stream, served) = own.offer(Transport::Wifi);
    Session::open(stream, &dial).await.unwrap();
    drop(served);
    let (stream, served) = other.offer(Transport::Wifi);
    assert!(Session::open(stream, &dial).await.is_err());
    let why = end(served).await.unwrap_err();
    assert!(matches!(why, SessionError::Handshake(_)), "{why:?}");
}

#[tokio::test(start_paused = true)]
async fn the_parameters_of_tls_are_not_negotiable() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let usual = Dial::with(&key);

    // Compiled in for the downloads, and refused here.
    let old = Dial {
        version: &TLS12,
        ..usual.clone()
    };
    let another_name = Dial {
        server_name: "phonotrainer.invalid",
        ..usual.clone()
    };
    let http1 = Dial {
        protocols: &[b"http/1.1"],
        ..usual.clone()
    };
    for dial in [&old, &another_name, &http1] {
        let why = refused(&desk, dial).await;
        assert!(matches!(why, SessionError::Handshake(_)), "{why:?}");
    }
    // Not because of its key, or of anything that came later.
    let (stream, _served) = desk.offer(Transport::Wifi);
    let why = old.tls(stream).await.unwrap_err();
    let why = why.get_ref().unwrap().downcast_ref::<TlsError>();
    let expected = TlsError::AlertReceived(AlertDescription::ProtocolVersion);
    assert_eq!(why, Some(&expected));
    let silent = Dial {
        protocols: &[],
        ..usual.clone()
    };
    let why = refused(&desk, &silent).await;
    assert!(matches!(why, SessionError::NotHttp2), "{why:?}");
    let either = Dial {
        protocols: &[b"http/1.1", b"h2"],
        ..usual
    };
    let (stream, _served) = desk.offer(Transport::Wifi);
    Session::open(stream, &either).await.unwrap();
}

/// Android sends a share for X25519 and lists others. Asking for one of those would cost a round
/// trip in every session.
#[tokio::test(start_paused = true)]
async fn the_share_that_a_phone_sends_is_enough() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let android = Dial::with(&key);
    let later = Dial {
        groups: vec![X25519MLKEM768, X25519, SECP256R1, SECP384R1],
        ..android.clone()
    };
    let another = Dial {
        groups: vec![SECP256R1],
        ..android.clone()
    };
    for (dial, expected) in [
        (android, X25519),
        (later, X25519MLKEM768),
        (another, SECP256R1),
    ] {
        let (stream, _served) = desk.offer(Transport::Wifi);
        let stream = dial.tls(stream).await.unwrap();
        let (_, connection) = stream.get_ref();
        let group = connection.negotiated_key_exchange_group().unwrap();
        assert_eq!(group.name(), expected.name());
        assert_eq!(connection.handshake_kind(), Some(HandshakeKind::Full));
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_left_to_resume_a_session_with() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let (stream, _served) = desk.offer(Transport::Wifi);
    let mut stream = Dial::with(&key).tls(stream).await.unwrap();
    // The computer speaks first in HTTP/2, after what TLS would have sent.
    stream.read_u8().await.unwrap();
    let (_, connection) = stream.get_ref();
    assert_eq!(connection.tls13_tickets_received(), 0);
    assert!(!connection.is_early_data_accepted());
}

#[tokio::test(start_paused = true)]
async fn a_fifth_handshake_waits_for_nobody() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    // They open the connection and say nothing.
    let (silent, unfinished): (Vec<_>, Vec<_>) =
        (0..4).map(|_| desk.offer(Transport::Wifi)).unzip();
    sleep(Duration::from_secs(9)).await;
    let (fifth, served) = desk.offer(Transport::Wifi);
    assert!(Session::open(fifth, &Dial::with(&key)).await.is_err());
    assert!(matches!(end(served).await, Err(SessionError::Busy)));

    // At ten seconds they are given up, and there is place again.
    let since = Instant::now();
    for served in unfinished {
        assert!(matches!(end(served).await, Err(SessionError::Slow)));
    }
    assert_eq!(since.elapsed().as_secs(), 1);
    drop(silent);
    // Sessions do not take the place of handshakes.
    let mut sessions = Vec::new();
    for _ in 0..6 {
        sessions.push(desk.connect(&key, Transport::Wifi).await);
    }
}

#[tokio::test(start_paused = true)]
async fn a_removed_phone_hears_it_on_every_route() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let (phone, served) = desk.connect(&key, Transport::Usb).await;
    let id = desk.devices.paired().remove(0).device_id;

    // What it was doing stops, and the session closes at once.
    let abandoned = desk.routes.abandoned();
    let mut busy = phone.another();
    let slow = tokio::spawn(async move { busy.get("/api/phone/slow").await.is_err() });
    sleep(Duration::from_millis(1)).await;
    let since = Instant::now();
    desk.link.remove(&id).unwrap();
    end(served).await.unwrap();
    assert!(slow.await.unwrap());
    abandoned.await.unwrap_err();
    assert_eq!(since.elapsed(), Duration::ZERO);
    assert!(desk.devices.paired().is_empty());
    let asked = desk.routes.callers.lock().unwrap().len();

    let removed = json!({
        "detail": "This phone was removed on the computer.",
        "code": REMOVED,
    });
    for wait in [Duration::ZERO, 89 * DAY] {
        sleep(wait).await;
        let (stream, _served) = desk.offer(Transport::Wifi);
        let mut phone = Session::open(stream, &Dial::with(&key)).await.unwrap();
        for (method, path) in [
            (Method::GET, "/api/phone/hello"),
            (Method::GET, "/api/phone/jobs"),
            (Method::GET, "/api/phone/events"),
            (Method::POST, "/api/phone/pair/start"),
            (Method::DELETE, "/api/phone/devices/self"),
            (Method::GET, "/anything"),
        ] {
            let answer = phone.send(method, path, String::new()).await.unwrap();
            assert_eq!(answer, (StatusCode::FORBIDDEN, removed.clone()), "{path}");
        }
    }
    assert_eq!(desk.routes.callers.lock().unwrap().len(), asked);
    sleep(DAY).await;
    let why = refused(&desk, &Dial::with(&key)).await;
    assert!(matches!(why, SessionError::Handshake(_)), "{why:?}");
}

#[tokio::test(start_paused = true)]
async fn a_phone_can_forget_the_computer() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let (mut phone, served) = desk.connect(&key, Transport::Usb).await;
    let path = "/api/phone/devices/self";
    let answer = phone.send(Method::DELETE, path, String::new()).await;
    assert_eq!(answer.unwrap(), (StatusCode::NO_CONTENT, Value::Null));
    end(served).await.unwrap();
    assert!(desk.devices.paired().is_empty());
    let why = refused(&desk, &Dial::with(&key)).await;
    assert!(matches!(why, SessionError::Handshake(_)), "{why:?}");
}

#[tokio::test(start_paused = true)]
async fn the_routes_know_who_asks() {
    let keys = [Key::new(), Key::new()];
    let desk = Desk::with(&[&keys[0], &keys[1]]);
    let (mut phone, _served) = desk.connect(&keys[1], Transport::Usb).await;
    let answer = phone.get("/api/phone/jobs").await.unwrap();
    assert_eq!(answer, (StatusCode::OK, json!([])));
    let (status, refusal) = phone.get("/api/phone/nothing").await.unwrap();
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert_eq!(refusal["code"], json!(Refusal::UnknownRoute));
    let caller = Caller {
        device_id: desk.devices.paired()[1].device_id.clone(),
        name: "Phone 1".into(),
        transport: Transport::Usb,
    };
    let callers = desk.routes.callers.lock().unwrap().clone();
    assert_eq!(callers, [caller.clone(), caller]);
}

#[tokio::test(start_paused = true)]
async fn a_quiet_session_lasts_and_a_pulled_cable_is_noticed() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let (mut phone, served, cable) = desk.connect_by_cable(&key, Transport::Usb).await;
    let id = desk.devices.paired()[0].device_id.clone();
    sleep(60 * MINUTE).await;
    phone.get("/api/phone/hello").await.unwrap();
    assert_eq!(desk.link.transport(&id), Some(Transport::Usb));

    let since = Instant::now();
    cable.pull();
    assert!(matches!(end(served).await, Err(SessionError::Lost(_))));
    assert!(
        since.elapsed() <= Duration::from_secs(10),
        "{:?}",
        since.elapsed()
    );
    assert_eq!(desk.link.transport(&id), None);
    let seen = desk.devices.paired()[0].last_seen_at;
    assert_eq!(seen, Some(START + 3600 + since.elapsed().as_secs()));
}

/// Rule 1.
#[tokio::test(start_paused = true)]
async fn a_phone_is_looked_for_only_where_it_would_be_better() {
    use Transport::{Remote, Usb, Wifi};
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let id = desk.devices.paired()[0].device_id.clone();
    let wanted = || [Usb, Wifi, Remote].map(|transport| desk.link.wants(&id, transport));
    assert_eq!(wanted(), [true, true, true]);
    let mut sessions = Vec::new();
    for (transport, expected) in [
        (Remote, [true, true, false]),
        (Wifi, [true, false, false]),
        (Usb, [false, false, false]),
    ] {
        sessions.push(desk.connect(&key, transport).await);
        assert_eq!(wanted(), expected);
    }
    sessions.clear();
    sleep(Duration::from_secs(1)).await;
    assert_eq!(wanted(), [true, true, true]);
}

/// Rule 2.
#[tokio::test(start_paused = true)]
async fn a_better_transport_replaces_a_worse_one() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let id = desk.devices.paired()[0].device_id.clone();
    let (mut wifi, served) = desk.connect(&key, Transport::Wifi).await;
    let mut started = wifi.another();
    let long = tokio::spawn(async move { started.get("/api/phone/long").await.unwrap() });
    let mut stuck = wifi.another();
    let slow = tokio::spawn(async move { stuck.get("/api/phone/slow").await.is_err() });
    sleep(Duration::from_millis(1)).await;

    let since = Instant::now();
    let (mut usb, _served) = desk.connect(&key, Transport::Usb).await;
    assert_eq!(desk.link.transport(&id), Some(Transport::Usb));
    sleep(Duration::from_millis(1)).await;
    assert!(
        !wifi.is_open().await,
        "it was not told that there will be no more"
    );
    // What was short enough ends well, and the rest is cut at ten seconds.
    assert_eq!(long.await.unwrap(), (StatusCode::OK, json!("done")));
    end(served).await.unwrap();
    assert_eq!(since.elapsed().as_secs(), 10);
    assert!(slow.await.unwrap());
    usb.get("/api/phone/hello").await.unwrap();
    assert_eq!(desk.link.transport(&id), Some(Transport::Usb));
}

/// Rule 2, when nothing was going on.
#[tokio::test(start_paused = true)]
async fn a_replaced_session_with_nothing_to_finish_ends_at_once() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let (_wifi, served) = desk.connect(&key, Transport::Wifi).await;
    let since = Instant::now();
    let (_usb, _served) = desk.connect(&key, Transport::Usb).await;
    end(served).await.unwrap();
    assert!(since.elapsed() < Duration::from_secs(1));
}

/// Rule 3.
#[tokio::test(start_paused = true)]
async fn a_session_over_the_same_transport_closes_the_old_one() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let (_dead, served, cable) = desk.connect_by_cable(&key, Transport::Usb).await;
    cable.pull();
    let since = Instant::now();
    let (mut phone, _served) = desk.connect(&key, Transport::Usb).await;
    end(served).await.unwrap();
    assert_eq!(since.elapsed(), Duration::ZERO);
    phone.get("/api/phone/hello").await.unwrap();
}

/// Rule 4, while the better one is alive.
#[tokio::test(start_paused = true)]
async fn a_worse_transport_does_not_replace_a_session_that_answers() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let id = desk.devices.paired()[0].device_id.clone();
    let (mut usb, _served) = desk.connect(&key, Transport::Usb).await;
    sleep(Duration::from_secs(3)).await;
    let since = Instant::now();
    let why = refused_over(&desk, &Dial::with(&key), Transport::Wifi).await;
    assert!(matches!(why, SessionError::Worse), "{why:?}");
    assert!(
        since.elapsed() <= Duration::from_secs(5),
        "{:?}",
        since.elapsed()
    );
    usb.get("/api/phone/hello").await.unwrap();
    assert_eq!(desk.link.transport(&id), Some(Transport::Usb));
}

/// Rule 4, when the better one fails a PING.
#[tokio::test(start_paused = true)]
async fn a_worse_transport_replaces_a_session_that_does_not_answer() {
    let key = Key::new();
    let desk = Desk::with(&[&key]);
    let id = desk.devices.paired()[0].device_id.clone();
    let (_usb, served, cable) = desk.connect_by_cable(&key, Transport::Usb).await;
    sleep(Duration::from_secs(17)).await;
    cable.pull();
    let since = Instant::now();
    let (mut wifi, _wifi_served) = desk.connect(&key, Transport::Wifi).await;
    assert!(
        since.elapsed() <= Duration::from_secs(10),
        "{:?}",
        since.elapsed()
    );
    assert!(matches!(end(served).await, Err(SessionError::Lost(_))));
    assert_eq!(desk.link.transport(&id), Some(Transport::Wifi));
    wifi.get("/api/phone/hello").await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn each_phone_has_its_own_session() {
    let keys = [Key::new(), Key::new()];
    let desk = Desk::with(&[&keys[0], &keys[1]]);
    let (mut first, _first) = desk.connect(&keys[0], Transport::Usb).await;
    let (mut second, _second) = desk.connect(&keys[1], Transport::Usb).await;
    desk.link
        .remove(&desk.devices.paired()[0].device_id)
        .unwrap();
    sleep(Duration::from_millis(1)).await;
    assert!(!first.is_open().await);
    second.get("/api/phone/hello").await.unwrap();
}

/// A phone that is not one, or a network that breaks: the session ends, and nothing else.
#[tokio::test(start_paused = true)]
async fn what_is_not_tls_is_refused() {
    let desk = Desk::new();
    let (mut other, computer) = duplex(1024);
    let served = desk.serve(computer, Transport::Wifi);
    tokio::io::AsyncWriteExt::write_all(&mut other, b"GET / HTTP/1.1\r\n\r\n")
        .await
        .unwrap();
    assert!(matches!(end(served).await, Err(SessionError::Handshake(_))));

    let (phone, computer, _cable) = Cable::new();
    let served = desk.serve(computer, Transport::Wifi);
    drop(phone);
    assert!(matches!(end(served).await, Err(SessionError::Handshake(_))));
}
