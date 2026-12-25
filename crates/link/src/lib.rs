//! The link with the phone. `docs/phone-link.md` is its specification.
//!
//! The shell opens the list of phones ([`Devices`]), with it the [`Link`], and with that the
//! [`Supervisor`], which finds the phones, calls them, and says what the window shows. What a phone
//! asks for beyond the session itself goes to the [`Routes`] that the shell chose, which are
//! [`LibraryRoutes`] over the port of the application. [`Supervisor::pair`] pairs another phone.
//!
//! The computer never listens. Whoever brings a stream of bytes in some other way hands it to
//! [`Link::serve`].

mod answer;
mod devices;
mod door;
mod identity;
mod link;
mod networks;
mod pairing;
mod probe;
mod routes;
mod secrets;
mod session;
mod settings;
mod supervisor;
mod table;
mod transport;

pub use answer::{Answer, Body, Refusal, empty, json};
pub use devices::{DeviceId, Devices, DevicesError, Phone, Standing, WallClock};
pub use identity::{Identity, IdentityError, Pin};
pub use link::{Caller, Computer, Link, LinkError, Remote, Routes};
pub use networks::{Approval, NetworkId};
pub use pairing::{Codes, ConfirmError, Pairing, PairingEnd, PairingStep, PairingSteps};
pub use routes::{LibraryRoutes, RoutesError};
pub use secrets::{CryptoFailed, Secret, SecretError, SecretStore, SystemSecrets};
pub use session::{SessionError, Transport};
pub use settings::Switches;
pub use supervisor::{LinkState, NetworkState, PhoneState, Supervisor, UsbState, WifiState};
pub use transport::{Survey, survey};

/// So that the phone of `tests/`, which only knows the crate from outside, serves inside too.
#[cfg(test)]
extern crate self as pt_link;

#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod common;
