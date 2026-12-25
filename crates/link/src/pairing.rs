//! Pairing, on the side of the computer. `docs/phone-link.md`, 4.2.
//!
//! ```text
//! Waiting ──> Asking ──> Storing ──> Paired
//!    └───────────┴──────────┴──────> Over
//! ```
//!
//! A phone that shows that it knows the code takes it from `Waiting` to `Asking`, and the person
//! who says yes from there on.
//!
//! The code exists only in `Waiting`: whatever comes after has destroyed it. The two routes and
//! the window only ask; every decision is made in [`Shared::decide`], one at a time.

mod proofs;
mod routes;

use std::{
    collections::HashMap,
    convert::Infallible,
    fmt,
    future::pending,
    mem,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::Duration,
};

use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::{Semaphore, watch},
    time::{Instant, sleep, sleep_until},
};

use self::proofs::{Code, Hash, Nonce, Transcript, seal};
use crate::{
    answer::Refusal,
    devices::{DevicesError, Phone},
    door::Guests,
    identity::Pin,
    link,
    secrets::{CryptoFailed, Secret, random},
    session::{self, GRACE, Order, SessionError, Transport},
};

const CODE_LASTS: Duration = Duration::from_secs(2 * 60);
/// With each start, somebody in the middle who knows the code has one chance in a million of
/// seeing the same digits on both screens.
const STARTS: u32 = 5;
const REQUESTS_AT_ONCE: u32 = 4;
/// At once, for one code. Some may be of strangers: here their keys are accepted too.
const CONNECTIONS: usize = 8;

/// What the window shows for the phone to read. Either one is enough.
#[derive(Clone, Debug)]
pub struct Codes {
    /// The content of the QR code.
    pub qr: Secret<String>,
    /// `ABCD-EFGH-IJKL-MNOP`, for a phone without a working camera.
    pub typed: Secret<String>,
    pub expires_in: Duration,
}

/// What the window shows after the codes.
#[derive(Clone, Debug)]
pub enum PairingStep {
    /// For a phone that reads a code.
    Waiting,
    /// For the person: is this your phone, and does it show these six digits? The name is what
    /// the phone says, so it must not be taken for the digits.
    Asking {
        name: String,
        digits: Secret<String>,
    },
    Paired(Phone),
    Over(PairingEnd),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingEnd {
    /// No phone came in time.
    Expired,
    TooManyStarts,
    Cancelled,
    /// The person said nothing in time.
    NotConfirmed,
    /// Before the person said anything.
    PhoneLeft,
    /// The person said yes, and the phone could not be stored.
    NotStored,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfirmError {
    /// It ended a moment ago.
    #[error("no phone is waiting to be confirmed")]
    NobodyAsks,
    #[error(transparent)]
    NotStored(#[from] DevicesError),
}

enum Stage {
    Waiting {
        code: Code,
        starts: u32,
    },
    Asking {
        phone: Pin,
        name: String,
        digits: String,
    },
    Storing,
    Paired {
        phone: Phone,
        discovery_key: Secret<[u8; 32]>,
    },
    Over(PairingEnd),
}

impl Stage {
    fn is_final(&self) -> bool {
        matches!(self, Self::Paired { .. } | Self::Over(_))
    }

    /// For a phone that comes when no code is waiting.
    fn refusal(&self) -> Refusal {
        match self {
            Self::Over(PairingEnd::Expired) => Refusal::CodeExpired,
            Self::Over(PairingEnd::TooManyStarts) => Refusal::CodeLocked,
            Self::Over(PairingEnd::Cancelled) => Refusal::CodeInvalid,
            _ => Refusal::CodeUsed,
        }
    }
}

/// One code, and what comes of it. Copies are the same pairing.
#[derive(Clone)]
pub struct Pairing {
    shared: Arc<Shared>,
}

pub(crate) struct Shared {
    link: Arc<link::Shared>,
    stage: watch::Sender<Stage>,
    /// Over what each phone came, by its key.
    came: Mutex<HashMap<Pin, Transport>>,
    /// While the code waits.
    until: Instant,
    /// For connections.
    places: Semaphore,
}

/// The start of a connection, which can have only one.
struct Started {
    phone: Pin,
    seal: Hash,
    transcript: Transcript,
}

enum Turn {
    Fresh,
    Started(Started),
    Done,
}

fn lock(turn: &Mutex<Turn>) -> MutexGuard<'_, Turn> {
    turn.lock().unwrap_or_else(PoisonError::into_inner)
}

impl fmt::Debug for Pairing {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Pairing")
    }
}

impl Pairing {
    pub(crate) fn new(link: Arc<link::Shared>) -> Result<(Codes, Self), CryptoFailed> {
        let code = Code::random()?;
        let codes = Codes {
            qr: Secret::new(code.qr(&link.identity.pin())),
            typed: Secret::new(code.typed()),
            expires_in: CODE_LASTS,
        };
        let shared = Shared {
            link,
            stage: watch::Sender::new(Stage::Waiting { code, starts: 0 }),
            came: Mutex::default(),
            until: Instant::now() + CODE_LASTS,
            places: Semaphore::new(CONNECTIONS),
        };
        let shared = Arc::new(shared);
        Ok((codes, Self { shared }))
    }

    pub(crate) fn shared(&self) -> &Arc<Shared> {
        &self.shared
    }

    /// `Kprobe`, to look for the phone that read the code. Nothing once the code is over.
    pub fn probe_key(&self) -> Option<Secret<[u8; 32]>> {
        let key = self.shared.decide(|stage| match stage {
            Stage::Waiting { code, .. } => Ok(code.probe_key.clone()),
            other => Err(other.refusal()),
        });
        key.ok()
    }

    /// Over what the phone with this key came to be paired.
    pub(crate) fn transport(&self, phone: &Pin) -> Option<Transport> {
        let came = &self.shared.came;
        let came = came.lock().unwrap_or_else(PoisonError::into_inner);
        came.get(phone).copied()
    }

    /// What happens, for the window to follow it. The first is what there is now.
    pub fn steps(&self) -> PairingSteps {
        let mut stages = self.shared.stage.subscribe();
        stages.mark_changed();
        PairingSteps {
            shared: Arc::clone(&self.shared),
            stages,
            is_over: false,
        }
    }

    /// The person says that the digits are the same. It waits for the credential store and for
    /// the disk.
    pub fn confirm(&self) -> Result<Phone, ConfirmError> {
        let asking = self
            .shared
            .decide(|stage| match mem::replace(stage, Stage::Storing) {
                Stage::Asking { phone, name, .. } => Ok((phone, name)),
                other => {
                    let refusal = other.refusal();
                    *stage = other;
                    Err(refusal)
                }
            });
        let (phone, name) = asking.map_err(|_| ConfirmError::NobodyAsks)?;
        let stored = self.shared.link.devices.add(name, phone);
        let (next, result) = match stored {
            Ok((phone, discovery_key)) => {
                let next = Stage::Paired {
                    phone: phone.clone(),
                    discovery_key,
                };
                (next, Ok(phone))
            }
            Err(error) => (Stage::Over(PairingEnd::NotStored), Err(error.into())),
        };
        self.shared.set(next);
        result
    }

    /// The person closes the window, or the digits are not the same. Too late once it was
    /// confirmed: then the phone has to be removed.
    pub fn cancel(&self) {
        self.shared.cancel();
    }

    /// The connection of a phone that answered a probe signed with `probe_key`, until it ends. It
    /// does not have to be the right phone.
    pub async fn serve<S>(&self, stream: S, transport: Transport) -> Result<(), SessionError>
    where
        S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        // Whoever pairs has to be here.
        if transport == Transport::Remote {
            return Err(SessionError::Away);
        }
        let shared = &self.shared;
        let _place = shared
            .places
            .try_acquire()
            .map_err(|_| SessionError::Busy)?;
        let (stream, phone) = shared.link.door.open(stream, Guests::Anyone).await?;
        shared
            .came
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(phone, transport);
        let turn = Arc::new(Mutex::new(Turn::Fresh));
        let (order, orders) = watch::channel(Order::GoOn);
        let serving = session::serve(
            stream,
            REQUESTS_AT_ONCE,
            Arc::default(),
            orders,
            |request| Arc::clone(shared).answer(phone, Arc::clone(&turn), request),
        );
        let hang_up = async {
            shared.over().await;
            // Who has not asked yet should hear why it cannot.
            if matches!(*lock(&turn), Turn::Fresh) {
                sleep(GRACE).await;
            }
            order.send_replace(Order::Finish);
            pending::<Infallible>().await
        };
        tokio::select! {
            ended = serving => ended,
            never = hang_up => match never {},
        }
    }
}

/// See [`Pairing::steps`].
pub struct PairingSteps {
    shared: Arc<Shared>,
    stages: watch::Receiver<Stage>,
    is_over: bool,
}

impl fmt::Debug for PairingSteps {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PairingSteps")
    }
}

impl PairingSteps {
    /// Nothing after `Paired` or `Over`.
    pub async fn next(&mut self) -> Option<PairingStep> {
        while !self.is_over {
            self.shared.changed(&mut self.stages).await;
            let stage = self.stages.borrow_and_update();
            self.is_over = stage.is_final();
            return Some(match &*stage {
                Stage::Waiting { .. } => PairingStep::Waiting,
                Stage::Asking { name, digits, .. } => PairingStep::Asking {
                    name: name.clone(),
                    digits: Secret::new(digits.clone()),
                },
                // The window already knows: it was the one that said yes.
                Stage::Storing => continue,
                Stage::Paired { phone, .. } => PairingStep::Paired(phone.clone()),
                Stage::Over(end) => PairingStep::Over(*end),
            });
        }
        None
    }
}

impl Shared {
    /// The only place where the stage changes. A code whose time is over is over before anybody
    /// can use it.
    fn decide<T>(
        &self,
        decision: impl FnOnce(&mut Stage) -> Result<T, Refusal>,
    ) -> Result<T, Refusal> {
        let mut result = Err(Refusal::ServerError);
        self.stage.send_if_modified(|stage| {
            let before = mem::discriminant(stage);
            if matches!(stage, Stage::Waiting { .. }) && Instant::now() >= self.until {
                *stage = Stage::Over(PairingEnd::Expired);
            }
            result = decision(stage);
            mem::discriminant(stage) != before
        });
        result
    }

    /// `/pair/start`: the computer shows first that it knows the code.
    fn start(&self, phone: Pin, seal: Hash) -> Result<(Started, Nonce, Hash), Refusal> {
        let nonce: Nonce = random().map_err(|_| Refusal::ServerError)?;
        let transcript = Transcript::new(&self.link.identity.pin(), &phone, &seal, &nonce);
        let proof = self.decide(|stage| match stage {
            Stage::Waiting { starts, .. } if *starts == STARTS => {
                *stage = Stage::Over(PairingEnd::TooManyStarts);
                Err(stage.refusal())
            }
            Stage::Waiting { code, starts } => {
                *starts += 1;
                Ok(code.proof_key.computer_proof(&transcript))
            }
            other => Err(other.refusal()),
        })?;
        let started = Started {
            phone,
            seal,
            transcript,
        };
        Ok((started, nonce, proof))
    }

    /// `/pair/finish`: the phone opens its seal and shows that it knows the code, which ends here.
    fn finish(
        &self,
        started: Started,
        nonce: Nonce,
        proof: Hash,
        name: String,
    ) -> Result<(), Refusal> {
        self.decide(|stage| {
            let Stage::Waiting { code, .. } = stage else {
                return Err(stage.refusal());
            };
            let (key, transcript) = (&code.proof_key, &started.transcript);
            if seal(&nonce) != started.seal || !key.is_phone_proof(&proof, transcript, &nonce) {
                return Err(Refusal::CodeInvalid);
            }
            *stage = Stage::Asking {
                phone: started.phone,
                name,
                digits: key.digits(transcript, &nonce),
            };
            Ok(())
        })
    }

    fn set(&self, next: Stage) {
        let _ = self.decide(|stage| {
            *stage = next;
            Ok(())
        });
    }

    /// While nobody has said yes.
    fn end(&self, why: PairingEnd) {
        let _ = self.decide(|stage| {
            if matches!(stage, Stage::Waiting { .. } | Stage::Asking { .. }) {
                *stage = Stage::Over(why);
            }
            Ok(())
        });
    }

    pub(crate) fn cancel(&self) {
        self.end(PairingEnd::Cancelled);
    }

    /// Until the stage changes, which it also does when the time of the code ends.
    async fn changed(&self, stages: &mut watch::Receiver<Stage>) {
        let is_waiting = matches!(*stages.borrow(), Stage::Waiting { .. });
        tokio::select! {
            _ = stages.changed() => {}
            () = sleep_until(self.until), if is_waiting => {
                let _ = self.decide(|_| Ok(()));
            }
        }
    }

    async fn over(&self) {
        let mut stages = self.stage.subscribe();
        while !stages.borrow_and_update().is_final() {
            self.changed(&mut stages).await;
        }
    }
}
