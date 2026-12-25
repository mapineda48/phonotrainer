//! The library and its queue, through the public interface, with engines that do what the name of
//! a file says.

// Clippy only takes the functions marked #[test] for tests, not the helpers around them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "a test crate, one of whose tests talks to another process"
)]

mod delete;
mod fakes;
mod import;
mod index;
mod link;
mod old_workspace;
mod phone;
mod processes;
mod queue;
mod requests;
