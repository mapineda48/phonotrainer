//! The rules and the metrics against what the previous application made of the same input.
//!
//! The data lives in `/.local`, outside git. Without it these tests pass and say that they were
//! skipped.

// Clippy only takes the functions marked #[test] for tests, not the helpers around them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::print_stdout,
    reason = "a test crate, which says how much it compared and what it skipped"
)]

mod random;
mod recorded;

use std::{
    fs,
    path::{Path, PathBuf},
};

use pt_phonetics::diff::Op;
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Something in `.local`, looked up from this crate outwards: a git worktree shares the folder of
/// the checkout it lives in.
fn local(name: &str) -> Option<PathBuf> {
    let found = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|dir| dir.join(".local").join(name))
        .find(|path| path.exists());
    if found.is_none() {
        println!("skipped: there is no .local/{name}");
    }
    found
}

fn read_path<T: DeserializeOwned>(path: &Path) -> T {
    let text = fs::read_to_string(path).unwrap();
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn read<T: DeserializeOwned>(name: &str) -> Option<T> {
    local(name).map(|path| read_path(&path))
}

fn op_name(op: Op) -> &'static str {
    match op {
        Op::Match { .. } => "match",
        Op::Substitute { .. } => "sub",
        Op::Insert { .. } => "ins",
        Op::Delete { .. } => "del",
    }
}

/// As text, so that the order of the labels counts.
fn assert_same_json(found: &impl serde::Serialize, expected: &Value, context: &str) {
    let found = serde_json::to_value(found).unwrap();
    for (key, value) in expected.as_object().unwrap() {
        assert_eq!(
            found[key].to_string(),
            value.to_string(),
            "{context}: {key}"
        );
    }
    assert_eq!(
        found.as_object().unwrap().len(),
        expected.as_object().unwrap().len(),
        "{context}"
    );
}
