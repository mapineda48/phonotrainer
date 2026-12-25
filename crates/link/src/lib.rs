//! The link with the phone. `docs/phone-link.md` is its specification.

// The session, which uses the rest, comes next.
#![cfg_attr(not(test), expect(dead_code))]

mod devices;
mod identity;
mod secrets;

pub use devices::{DeviceId, Devices, DevicesError, Phone, Standing, WallClock};
pub use identity::{Identity, IdentityError, Pin};
pub use secrets::{Secret, SecretError, SecretStore, SystemSecrets};

/// The same fake that `tests/` uses.
#[cfg(test)]
#[allow(unreachable_pub)]
#[path = "../tests/common/memory_secrets.rs"]
mod memory_secrets;
