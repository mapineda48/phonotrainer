//! The vocabulary every other crate shares.
//!
//! This crate does no I/O and knows no model, file format library or user interface. Crates that
//! do real work implement the traits in [`ports`]; the application depends on those traits only.

pub mod analysis;
pub mod audio;
pub mod emissions;
pub mod job;
pub mod num;
pub mod phenomenon;
pub mod phone;
pub mod ports;
pub mod transcript;
pub mod web;

pub use analysis::Analysis;
pub use audio::Audio;
pub use emissions::Emissions;
pub use phenomenon::{Family, LinkType, Phenomenon};
pub use phone::{Phone, TimedPhone};
pub use transcript::Transcript;
