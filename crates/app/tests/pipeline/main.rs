//! Whole analyses with fake engines, through the public interface.

// Clippy only takes the functions marked #[test] for tests, not the helpers around them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "a test crate, which says how much it compared and what it skipped"
)]

mod document;
mod edges;
mod fakes;
mod old_documents;
mod recorded;
mod stops;
