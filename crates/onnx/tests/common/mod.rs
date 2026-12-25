//! Models, audio and recorded results that are not in the repository. They live in the `.local`
//! folder of this checkout, or of the one that holds this worktree.
#![allow(dead_code, clippy::unwrap_used, clippy::print_stderr)]

use std::path::{Path, PathBuf};

use pt_domain::{
    Audio,
    ports::{MediaDecoder, Monitor, PortError},
};

/// `.local/<name>`, or `None` with a message on the terminal.
pub(crate) fn local(name: &str) -> Option<PathBuf> {
    let found = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .map(|folder| folder.join(".local").join(name))
        .find(|path| path.exists());
    if found.is_none() {
        eprintln!("skipped: there is no .local/{name} here");
    }
    found
}

/// The folders inside `folder`, in order.
pub(crate) fn folders(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut folders: Vec<PathBuf> = entries
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    folders
}

/// A `.npy` file of single precision, whatever its shape.
pub(crate) fn npy(path: &Path) -> Vec<f32> {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(&bytes[..8], b"\x93NUMPY\x01\x00", "{path:?}");
    let data = 10 + usize::from(u16::from_le_bytes([bytes[8], bytes[9]]));
    let header = String::from_utf8_lossy(&bytes[10..data]).into_owned();
    assert!(
        header.contains("'<f4'") && header.contains("'fortran_order': False"),
        "{path:?}: {header}"
    );
    let (values, _) = bytes[data..].as_chunks::<4>();
    values.iter().map(|v| f32::from_le_bytes(*v)).collect()
}

/// Decibels of `expected` over what `ours` differs from it.
pub(crate) fn signal_to_noise(ours: &[f32], expected: &[f32]) -> f64 {
    assert_eq!(ours.len(), expected.len());
    let energy = |values: &mut dyn Iterator<Item = f64>| values.map(|v| v * v).sum::<f64>();
    let signal = energy(&mut expected.iter().map(|&e| f64::from(e)));
    let noise = energy(
        &mut ours
            .iter()
            .zip(expected)
            .map(|(&o, &e)| f64::from(o) - f64::from(e)),
    );
    10.0 * (signal / noise).log10()
}

pub(crate) fn worst(ours: &[f32], expected: &[f32]) -> f32 {
    assert_eq!(ours.len(), expected.len());
    ours.iter()
        .zip(expected)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, f32::max)
}

/// The likeliest label of a frame.
pub(crate) fn best(row: &[f32]) -> usize {
    (0..row.len())
        .max_by(|&a, &b| row[a].total_cmp(&row[b]))
        .unwrap()
}

/// "Decodes" the stereo it was given, whatever the file.
pub(crate) struct Decoded {
    interleaved: Vec<f32>,
}

impl Decoded {
    /// `channels` holds the left channel and then the right one.
    pub(crate) fn new(channels: &[f32]) -> Self {
        let (left, right) = channels.split_at(channels.len() / 2);
        Self {
            interleaved: left.iter().zip(right).flat_map(|(&l, &r)| [l, r]).collect(),
        }
    }
}

impl MediaDecoder for Decoded {
    fn decode_mono(&self, _: &Path, _: u32, _: &dyn Monitor) -> Result<Audio, PortError> {
        Err(PortError::BadInput("only stereo".to_owned()))
    }

    fn decode_stereo(
        &self,
        _: &Path,
        sample_rate: u32,
        monitor: &dyn Monitor,
        on_block: &mut dyn FnMut(&[f32]) -> Result<(), PortError>,
    ) -> Result<(), PortError> {
        assert_eq!(sample_rate, 44_100);
        for block in self.interleaved.chunks(16_384) {
            monitor.checkpoint()?;
            on_block(block)?;
        }
        Ok(())
    }
}
