//! The files the networks read their weights from.

use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    path::Path,
};

use pt_domain::ports::PortError;
use sha2::{Digest, Sha256};

/// How much of each end of the file is compared.
const END: u64 = 1 << 20;

/// The one file a graph works with. The graph holds offsets into it, so that any other file would
/// be read as noise, and without an error.
#[derive(Debug)]
pub(crate) struct Weights {
    /// Its name inside the graph.
    pub(crate) name: &'static str,
    pub(crate) size: u64,
    /// SHA-256 of its first and last mebibyte: the names and shapes of the tensors, and the values
    /// of some. The whole file was verified when it was downloaded, and doing it again would take
    /// seconds each time a network is loaded.
    pub(crate) ends: &'static str,
}

impl Weights {
    /// `what` names the engine for the user.
    pub(crate) fn check(&self, path: &Path, what: &str) -> Result<(), PortError> {
        let unavailable = |reason: String| PortError::Unavailable {
            what: what.to_owned(),
            reason,
        };
        if path.file_name().is_none_or(|name| name != self.name) {
            let reason = format!("{} is not the file {}", path.display(), self.name);
            return Err(unavailable(reason));
        }
        match self.matches(path) {
            Ok(true) => Ok(()),
            Ok(false) => Err(unavailable(format!(
                "{} is damaged or of another model: download it again",
                path.display()
            ))),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                Err(unavailable(format!("there is no {}", path.display())))
            }
            Err(error) => Err(unavailable(format!(
                "{} cannot be read: {error}",
                path.display()
            ))),
        }
    }

    fn matches(&self, path: &Path) -> io::Result<bool> {
        let mut file = File::open(path)?;
        if file.metadata()?.len() != self.size {
            return Ok(false);
        }
        let mut hash = Sha256::new();
        io::copy(&mut (&mut file).take(END), &mut hash)?;
        file.seek(SeekFrom::Start(self.size.saturating_sub(END)))?;
        io::copy(&mut file, &mut hash)?;
        Ok(format!("{:x}", hash.finalize()) == self.ends)
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    /// Of `abc` read twice: both ends of a file this short are the whole of it.
    const ABC: Weights = Weights {
        name: "abc.safetensors",
        size: 3,
        ends: "bbb59da3af939f7af5f360f2ceb80a496e3bae1cd87dde426db0ae40677e1c2c",
    };

    fn reason(path: &Path) -> String {
        match ABC.check(path, "the engine") {
            Err(PortError::Unavailable { what, reason }) => {
                assert_eq!(what, "the engine");
                reason
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn only_the_published_file_is_accepted() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("abc.safetensors");
        assert!(reason(&path).starts_with("there is no "));
        for (content, right) in [("abc", true), ("abd", false), ("ab", false), ("", false)] {
            fs::write(&path, content).unwrap();
            assert_eq!(ABC.check(&path, "the engine").is_ok(), right, "{content:?}");
        }
        assert!(reason(&path).ends_with("download it again"));
        assert!(reason(&folder.path().join("other.safetensors")).contains("is not the file"));
    }
}
