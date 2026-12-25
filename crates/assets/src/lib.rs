//! The external tools and the models: what they are, where they are and how to get them.
//!
//! Every download is checked against a hash fixed beforehand and only then takes its final name,
//! so a file that exists is a good one. The later versions of yt-dlp are the exception, and
//! `yt_dlp` says how they are checked. Where the managed directory is, the caller decides.

pub mod catalog;
mod error;
mod fetch;
mod openpgp;
mod store;
#[cfg(test)]
mod test_server;
mod unpack;
mod yt_dlp;

pub use catalog::{Asset, Platform};
pub use error::AssetError;
pub use store::{Store, Tool};
pub use yt_dlp::{Before, TryOut, Update, YtDlpInUse};
