//! The link with the phone. `docs/phone-link.md` is its specification.
//!
//! The shell opens the list of phones ([`Devices`]) and, with it, the [`Link`]. A transport brings
//! streams of bytes and hands each one to [`Link::serve`]; what the phone asks for beyond the
//! session itself goes to the [`Routes`] that the shell chose. No socket is opened here.

// Pairing, which uses the rest, comes next.
#![expect(dead_code)]

mod answer;
mod devices;
mod door;
mod identity;
mod link;
mod secrets;
mod session;
mod table;

pub use answer::{Answer, Body, Refusal, empty, json};
pub use devices::{DeviceId, Devices, DevicesError, Phone, Standing, WallClock};
pub use identity::{Identity, IdentityError, Pin};
pub use link::{Caller, Computer, Link, LinkError, Routes};
pub use secrets::{NoRandomness, Secret, SecretError, SecretStore, SystemSecrets};
pub use session::{SessionError, Transport};

/// The same fake that `tests/` uses.
#[cfg(test)]
#[allow(unreachable_pub)]
#[path = "../tests/common/memory_secrets.rs"]
mod memory_secrets;
