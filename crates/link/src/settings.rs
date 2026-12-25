//! What the person decided about how phones are reached: the switches, and the networks. One small
//! file next to the list of phones.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::{Mutex, PoisonError, RwLock},
};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{
    devices::write,
    networks::{Approval, Network, NetworkId, Networks},
    secrets::CryptoFailed,
    session::Transport,
};

const FORMAT: u32 = 1;

/// Which transports the person has turned on. All are off until a phone is paired.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Switches {
    pub usb: bool,
    pub wifi: bool,
    /// Kept for the day it exists: nothing uses it yet.
    pub remote: bool,
}

impl Switches {
    pub fn is_on(self, transport: Transport) -> bool {
        match transport {
            Transport::Usb => self.usb,
            Transport::Wifi => self.wifi,
            Transport::Remote => self.remote,
        }
    }

    fn set(&mut self, transport: Transport, on: bool) {
        *match transport {
            Transport::Usb => &mut self.usb,
            Transport::Wifi => &mut self.wifi,
            Transport::Remote => &mut self.remote,
        } = on;
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Contents {
    version: u32,
    switches: Switches,
    networks: Networks,
}

#[derive(Debug)]
pub(crate) struct Settings {
    path: PathBuf,
    contents: RwLock<Contents>,
    /// Held while the file is written.
    changing: Mutex<()>,
    changes: watch::Sender<()>,
}

impl Settings {
    /// A file that cannot be read is as none: what is lost is only asked again.
    pub(crate) fn open(path: &Path) -> Result<Self, CryptoFailed> {
        let contents = match read(path) {
            Ok(Some(contents)) => contents,
            nothing => {
                if let Err(error) = nothing {
                    tracing::warn!(%error, "how phones are reached could not be read");
                }
                Contents {
                    version: FORMAT,
                    switches: Switches::default(),
                    networks: Networks::new()?,
                }
            }
        };
        Ok(Self {
            path: path.to_owned(),
            contents: RwLock::new(contents),
            changing: Mutex::new(()),
            changes: watch::Sender::new(()),
        })
    }

    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    pub(crate) fn switches(&self) -> Switches {
        self.read(|contents| contents.switches)
    }

    pub(crate) fn place(&self, network: &Network) -> (NetworkId, Approval) {
        self.read(|contents| {
            let networks = &contents.networks;
            (networks.id(network), networks.approval(network))
        })
    }

    /// Like every change, it takes effect even when it cannot be written, which is an error
    /// because the next start would not know. It waits for the disk.
    pub(crate) fn switch(&self, transport: Transport, on: bool) -> io::Result<()> {
        self.change(|contents| contents.switches.set(transport, on))
    }

    pub(crate) fn answer(&self, network: &NetworkId, approved: bool) -> io::Result<()> {
        self.change(|contents| contents.networks.answer(network, approved))
    }

    fn read<T>(&self, what: impl FnOnce(&Contents) -> T) -> T {
        what(&self.contents.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn change(&self, edit: impl FnOnce(&mut Contents)) -> io::Result<()> {
        let _changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let contents = {
            let mut contents = self
                .contents
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            edit(&mut contents);
            contents.clone()
        };
        self.changes.send_replace(());
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder)?;
        }
        write(&self.path, &serde_json::to_vec_pretty(&contents)?)
    }
}

fn read(path: &Path) -> io::Result<Option<Contents>> {
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let contents: Contents = serde_json::from_slice(&text)?;
    if contents.version != FORMAT {
        return Err(io::Error::other("another version wrote it"));
    }
    Ok(Some(contents))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cafe() -> Network {
        Network {
            mark: b"cafe".to_vec(),
            is_private: false,
            name: None,
        }
    }

    #[test]
    fn what_the_person_decided_is_there_after_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("link").join("transports.json");
        let settings = Settings::open(&path).unwrap();
        assert_eq!(settings.switches(), Switches::default());
        let mut changes = settings.changes();
        settings.switch(Transport::Usb, true).unwrap();
        settings.switch(Transport::Wifi, true).unwrap();
        settings.switch(Transport::Wifi, false).unwrap();
        let (cafe_id, approval) = settings.place(&cafe());
        assert_eq!(approval, Approval::Unanswered);
        settings.answer(&cafe_id, true).unwrap();
        assert!(changes.has_changed().unwrap());
        changes.mark_unchanged();

        let settings = Settings::open(&path).unwrap();
        let expected = Switches {
            usb: true,
            ..Switches::default()
        };
        assert_eq!(settings.switches(), expected);
        assert_eq!(settings.place(&cafe()), (cafe_id, Approval::Approved));
    }

    #[test]
    fn a_file_that_cannot_be_read_leaves_everything_off() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("transports.json");
        let settings = Settings::open(&path).unwrap();
        settings.switch(Transport::Usb, true).unwrap();
        let good = fs::read_to_string(&path).unwrap();
        for text in ["", "{}", &good.replace("\"version\": 1", "\"version\": 2")] {
            fs::write(&path, text).unwrap();
            let settings = Settings::open(&path).unwrap();
            assert_eq!(settings.switches(), Switches::default());
        }
    }

    #[test]
    fn a_change_takes_effect_even_when_it_cannot_be_written() {
        let folder = tempfile::tempdir().unwrap();
        // No file can take the place of a folder.
        let settings = Settings::open(&folder.path().join("in the way")).unwrap();
        fs::create_dir_all(folder.path().join("in the way").join("x")).unwrap();
        settings.switch(Transport::Usb, true).unwrap_err();
        assert!(settings.switches().is_on(Transport::Usb));
    }
}
