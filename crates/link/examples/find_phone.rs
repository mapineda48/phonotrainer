//! Tries by hand how the computer finds a phone, and prints the state of the link as it changes.
//!
//! ```text
//! cargo run -p pt-link --example find_phone -- --list         looks at the adapters, sends nothing
//! cargo run -p pt-link --example find_phone -- --pair         pairs a phone, and stays with it
//! cargo run -p pt-link --example find_phone -- --usb --wifi   looks for the phones it has paired
//! cargo run -p pt-link --example find_phone -- --forget       leaves nothing behind
//! ```
//!
//! It is another computer for the phone, apart from the application: its list is in the temporary
//! folder of the system, and its keys are in the credential store under a name of their own. The
//! library is not behind it, so the phone gets no further than being connected. `RUST_LOG=pt_link=debug`
//! says more.
#![allow(clippy::print_stdout, reason = "the terminal is its interface")]

use std::{env, error::Error, fs, future::pending, path::Path, pin::Pin, sync::Arc};

use hyper::{Request, body::Incoming};
use pt_link::{
    Answer, Approval, Caller, Computer, Devices, Link, LinkState, NetworkId, Pairing, PairingStep,
    PairingSteps, Refusal, Routes, SecretStore, Supervisor, SystemSecrets, Transport, WallClock,
    survey,
};
use tokio::io::{AsyncBufReadExt as _, BufReader, stdin};
use tracing_subscriber::EnvFilter;

const FLAGS: [&str; 5] = ["--list", "--pair", "--usb", "--wifi", "--forget"];

#[tokio::main]
async fn main() -> Result<(), Box<dyn Error>> {
    let flags: Vec<String> = env::args().skip(1).collect();
    let has = |name: &str| flags.iter().any(|flag| flag == name);
    if flags.is_empty() || flags.iter().any(|flag| !FLAGS.contains(&flag.as_str())) {
        return Err(format!("say one or more of {}", FLAGS.join(" ")).into());
    }
    if has("--list") {
        return list();
    }
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .init();
    let folder = env::temp_dir().join("phonotrainer-find-phone");
    let secrets = Arc::new(SystemSecrets::open("PhonoTrainer find_phone")?);
    let file = folder.join("devices.json");
    let devices = Arc::new(Devices::open(&file, secrets.clone(), WallClock::default())?);
    if has("--forget") {
        return forget(&folder, &*secrets, &devices);
    }
    let computer = Computer {
        name: "find_phone".into(),
        library_id: "lib_none".into(),
        ..Computer::default()
    };
    let link = Link::open(&*secrets, devices, computer, Arc::new(NoLibrary))?;
    let supervisor = Supervisor::start(&link, &folder.join("transports.json"))?;
    for (flag, transport) in [("--usb", Transport::Usb), ("--wifi", Transport::Wifi)] {
        if has(flag) {
            supervisor.switch(transport, true)?;
        }
    }
    follow(supervisor, has("--pair")).await
}

fn list() -> Result<(), Box<dyn Error>> {
    for adapter in survey()? {
        let mut said = Vec::new();
        if adapter.is_missing {
            said.push("a phone whose adapter does not appear: turn USB tethering off and on");
        }
        if adapter.over_usb {
            said.push("USB: its gateway would be asked whether it is a phone");
        }
        match adapter.over_wifi {
            Some(Approval::Approved) => said.push("Wi-Fi: private, so phones are looked for there"),
            Some(_) => said.push("Wi-Fi: only if the person approves this network"),
            None => {}
        }
        if said.is_empty() {
            said.push("no phone can be there");
        }
        if adapter.is_default {
            said.push("the internet goes through it");
        }
        println!("{:<30} {}", adapter.name, said.join("; "));
    }
    Ok(())
}

fn forget(
    folder: &Path,
    secrets: &dyn SecretStore,
    devices: &Devices,
) -> Result<(), Box<dyn Error>> {
    for phone in devices.paired() {
        secrets.delete(&format!("discovery-key {}", phone.device_id.as_str()))?;
    }
    secrets.delete("computer-key")?;
    fs::remove_dir_all(folder)?;
    println!("Forgotten. Forget this computer on the phone too.");
    Ok(())
}

/// What the person has to answer.
enum Question {
    Digits(Pairing),
    Network(NetworkId),
}

async fn follow(supervisor: Supervisor, pairs: bool) -> Result<(), Box<dyn Error>> {
    let mut state = supervisor.state();
    let mut lines = BufReader::new(stdin()).lines();
    let mut can_ask = true;
    let mut question = None;
    let mut asked = Vec::new();
    let mut ceremony: Option<(Pairing, PairingSteps)> = None;
    println!("q and Enter: end. Only Enter: look again, as when the window comes forward.");
    if pairs {
        let (codes, pairing) = supervisor.pair()?;
        println!("Type this on the phone: {}", codes.typed.expose());
        let steps = pairing.steps();
        ceremony = Some((pairing, steps));
    }
    state.mark_changed();
    loop {
        tokio::select! {
            changed = state.changed() => {
                changed?;
                let state = state.borrow_and_update().clone();
                show(&state);
                let unanswered = state.networks.into_iter().find(|network| {
                    network.approval == Approval::Unanswered && !asked.contains(&network.id)
                });
                if let Some(network) = unanswered {
                    let name = network.name.as_deref().unwrap_or("this network");
                    println!("Look for your phone on {name:?}? y or n");
                    asked.push(network.id.clone());
                    question = Some(Question::Network(network.id));
                }
            }
            step = next_step(&mut ceremony) => match step {
                Some(PairingStep::Asking { name, digits }) => {
                    println!("Does {name:?} show {}? y or n", digits.expose());
                    question = ceremony.as_ref().map(|(pairing, _)| Question::Digits(pairing.clone()));
                }
                Some(PairingStep::Waiting) => {}
                Some(end) => println!("pairing: {end:?}"),
                None => ceremony = None,
            },
            line = lines.next_line(), if can_ask => match (line?.as_deref(), &question) {
                (None, _) => can_ask = false,
                (Some("q"), _) => break,
                (Some(answer @ ("y" | "n")), Some(Question::Network(network))) => {
                    supervisor.answer(network, answer == "y")?;
                    question = None;
                }
                (Some("y"), Some(Question::Digits(pairing))) => {
                    pairing.confirm()?;
                    question = None;
                }
                (Some("n"), Some(Question::Digits(pairing))) => {
                    pairing.cancel();
                    question = None;
                }
                _ => supervisor.look_again(),
            },
        }
    }
    supervisor.stop().await;
    Ok(())
}

async fn next_step(ceremony: &mut Option<(Pairing, PairingSteps)>) -> Option<PairingStep> {
    match ceremony {
        Some((_, steps)) => steps.next().await,
        None => pending().await,
    }
}

fn show(state: &LinkState) {
    println!("USB {:?}, Wi-Fi {:?}", state.usb, state.wifi);
    if state.internet_through_phone {
        println!("  this computer goes out to the internet through the phone");
    }
    for phone in &state.phones {
        let connected = match (phone.transport, phone.needs_pairing) {
            (Some(transport), _) => format!("connected over {transport:?}"),
            (None, true) => "has to be paired again".into(),
            (None, false) => "not connected".into(),
        };
        println!("  {}: {connected}", phone.name);
    }
}

struct NoLibrary;

impl Routes for NoLibrary {
    fn answer(
        &self,
        _: Caller,
        _: Request<Incoming>,
    ) -> Pin<Box<dyn Future<Output = Answer> + Send + '_>> {
        Box::pin(async { Refusal::UnknownRoute.into() })
    }
}
