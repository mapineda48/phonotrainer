//! Parity data exported from the previous application. It lives outside the repository, in the
//! `.local` folder of this checkout or of the one that holds this worktree.
#![allow(dead_code, clippy::unwrap_used, clippy::panic, clippy::print_stderr)]

use std::path::{Path, PathBuf};

use pt_domain::Audio;
use serde::de::DeserializeOwned;
use serde_json::{Map, Value};

/// The folder `.local/<name>`, or `None` with a message on the terminal.
pub(crate) fn local(name: &str) -> Option<PathBuf> {
    let found = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|folder| folder.join(".local").join(name))
        .find(|folder| folder.is_dir());
    if found.is_none() {
        eprintln!("skipped: there is no .local/{name} here (parity data is not committed)");
    }
    found
}

pub(crate) fn read<T: DeserializeOwned>(path: &Path) -> T {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

pub(crate) fn wav(path: &Path) -> Audio {
    let mut reader = hound::WavReader::open(path).unwrap();
    let spec = reader.spec();
    assert_eq!(spec.channels, 1);
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => reader.samples::<f32>().map(Result::unwrap).collect(),
        hound::SampleFormat::Int => reader
            .samples::<i16>()
            .map(|v| f32::from(v.unwrap()) / 32768.0)
            .collect(),
    };
    Audio {
        samples,
        sample_rate: spec.sample_rate,
    }
}

/// Every difference between two documents. Numbers compare by value (1 is 1.0) and a missing
/// field is a null one.
pub(crate) fn differences(ours: &Value, theirs: &Value, at: &str, found: &mut Vec<String>) {
    match (ours, theirs) {
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                differences(a, b, &format!("{at}[{i}]"), found);
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            let missing = b.keys().filter(|key| !a.contains_key(*key));
            for key in a.keys().chain(missing) {
                let field = |object: &Map<String, Value>| object.get(key).cloned();
                differences(
                    &field(a).unwrap_or_default(),
                    &field(b).unwrap_or_default(),
                    &format!("{at}.{key}"),
                    found,
                );
            }
        }
        (Value::Number(a), Value::Number(b)) if a.as_f64() == b.as_f64() => {}
        _ if ours == theirs => {}
        _ => found.push(format!("{at}: {ours} against {theirs}")),
    }
}

/// A one-dimensional `.npy` file of doubles.
pub(crate) fn npy(path: &Path) -> Vec<f64> {
    let bytes = npy_data(path, "'<f8'");
    let (values, _) = bytes.as_chunks::<8>();
    values.iter().map(|v| f64::from_le_bytes(*v)).collect()
}

/// A one-dimensional `.npy` file of single precision.
pub(crate) fn npy_f32(path: &Path) -> Vec<f32> {
    let bytes = npy_data(path, "'<f4'");
    let (values, _) = bytes.as_chunks::<4>();
    values.iter().map(|v| f32::from_le_bytes(*v)).collect()
}

fn npy_data(path: &Path, kind: &str) -> Vec<u8> {
    let mut bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..8], b"\x93NUMPY\x01\x00", "{path:?}");
    let data = 10 + usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    let header = String::from_utf8_lossy(&bytes[10..data]).into_owned();
    assert!(header.contains(kind), "{path:?}: {header}");
    bytes.split_off(data)
}
