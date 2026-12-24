//! The corpus, the reviews and the practice next to the previous application: what it answered is
//! exported by `tools/parity-corpus` and compared field by field.
//!
//! `fixtures/` holds the answers over a few made-up documents. Those over recorded clips are in
//! `/.local/parity-corpus`, outside git: without them their tests pass and say that they were
//! skipped.

// Clippy only takes the functions marked #[test] for tests, not the helpers around them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "a test crate, which says how much it compared and what it skipped"
)]

mod answers;
mod corpus;
mod practice;
mod review;

use std::{
    fs,
    path::{Path, PathBuf},
};

use serde::de::DeserializeOwned;

/// Where an export is, and what the paths in it start from.
struct Export {
    folder: PathBuf,
    root: PathBuf,
}

impl Export {
    fn synthetic() -> Self {
        let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/library/fixtures");
        Self {
            root: folder.clone(),
            folder,
        }
    }

    /// Looked up from this crate outwards: a git worktree shares the folder of the checkout it
    /// lives in.
    fn recorded() -> Option<Self> {
        let folders = Path::new(env!("CARGO_MANIFEST_DIR")).ancestors();
        let found = folders
            .map(|folder| folder.join(".local"))
            .find(|local| local.join("parity-corpus").exists());
        if found.is_none() {
            println!("skipped: there is no .local/parity-corpus");
        }
        found.map(|root| Self {
            folder: root.join("parity-corpus"),
            root,
        })
    }

    fn read<T: DeserializeOwned>(&self, name: &str) -> T {
        serde_json::from_slice(&fs::read(self.folder.join(name)).unwrap()).unwrap()
    }
}
