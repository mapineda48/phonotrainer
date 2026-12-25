//! Nothing secret is logged nor shown. Alone in its file, because the log is of the whole process.

#![allow(clippy::unwrap_used, clippy::panic)]

mod common;

use std::{
    io::{self, Write},
    sync::{Arc, Mutex},
};

use common::{
    Desk,
    ceremony::{Code, Started, decode, encode},
    phone::{Dial, Key, Session},
};
use data_encoding::{BASE32_NOPAD, BASE64, HEXLOWER, HEXUPPER};
use pt_link::{PairingStep, Transport};
use tokio::io::duplex;

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl Write for Log {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// With everything turned on, also what the libraries say.
#[tokio::test(start_paused = true)]
async fn no_secret_is_logged_nor_shown() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).unwrap();

    let desk = Desk::new();
    let key = Key::new();
    let (codes, pairing) = desk.link.pair().unwrap();
    let mut steps = pairing.steps();
    let probe_key = pairing.probe_key().unwrap();
    let mut shown = format!(
        "{codes:?} {pairing:?} {probe_key:?} {:?}",
        steps.next().await
    );

    let (phone, computer) = duplex(64 * 1024);
    let served = tokio::spawn({
        let pairing = pairing.clone();
        async move { pairing.serve(computer, Transport::Wifi).await }
    });
    let code = Code::scan(codes.qr.expose());
    let session = Session::open(phone, &Dial::with(&key)).await.unwrap();
    let mut started = Started::new(session, &key, &code).await.unwrap();
    let digits = started.digits.clone();
    let finish = started.finish("Pixel 9");
    let asked = tokio::spawn(async move { started.send(&finish).await.unwrap() });
    let step = steps.next().await.unwrap();
    assert!(matches!(step, PairingStep::Asking { .. }));
    shown += &format!("{step:?}");
    let paired = pairing.confirm().unwrap();
    let granted = asked.await.unwrap().unwrap();
    served.await.unwrap().unwrap();
    let (_session, _served) = desk.connect(&key, Transport::Usb).await;
    shown += &format!(
        "{:?} {:?} {:?} {:?}",
        desk.devices.discovery_key(&paired.device_id),
        desk.link,
        desk.devices,
        steps.next().await,
    );

    let logged = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    for said in ["a phone is connected", "h2::"] {
        assert!(logged.contains(said), "{said}");
    }
    shown += &logged;
    let mut secrets = desk.secrets.all();
    assert_eq!(secrets.len(), 2);
    assert!(secrets.contains(&decode(&granted["discovery_key"])));
    secrets.extend([code.secret.clone(), code.probe_key()]);
    for secret in &secrets {
        for form in [
            HEXLOWER.encode(secret),
            HEXUPPER.encode(secret),
            BASE64.encode(secret),
            encode(secret),
            BASE32_NOPAD.encode(secret),
            format!("{secret:?}"),
        ] {
            assert!(!shown.contains(&form));
        }
    }
    for text in [&digits, codes.typed.expose(), codes.qr.expose()] {
        assert!(!shown.contains(text.as_str()));
    }
}
