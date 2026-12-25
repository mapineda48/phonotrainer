//! The link with the phone. `docs/phone-link.md` is its specification.
//!
//! The shell opens the list of phones ([`Devices`]) and, with it, the [`Link`]. A transport brings
//! streams of bytes and hands each one to [`Link::serve`]; what the phone asks for beyond the
//! session itself goes to the [`Routes`] that the shell chose, which are [`LibraryRoutes`] over
//! the port of the application. [`Link::pair`] pairs another phone.
//! No socket is opened here.

mod answer;
mod devices;
mod door;
mod identity;
mod link;
mod pairing;
mod routes;
mod secrets;
mod session;
mod table;

pub use answer::{Answer, Body, Refusal, empty, json};
pub use devices::{DeviceId, Devices, DevicesError, Phone, Standing, WallClock};
pub use identity::{Identity, IdentityError, Pin};
pub use link::{Caller, Computer, Link, LinkError, Remote, Routes};
pub use pairing::{Codes, ConfirmError, Pairing, PairingEnd, PairingStep, PairingSteps};
pub use routes::{LibraryRoutes, RoutesError};
pub use secrets::{CryptoFailed, Secret, SecretError, SecretStore, SystemSecrets};
pub use session::{SessionError, Transport};

/// The same fake that `tests/` uses.
#[cfg(test)]
#[allow(unreachable_pub)]
#[path = "../tests/common/memory_secrets.rs"]
mod memory_secrets;
