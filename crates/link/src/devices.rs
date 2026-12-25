//! The phones of this computer: `devices.json`, and one secret of each in the credential store.

use std::{
    fmt, fs,
    io::{self, Write as _},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError, RwLock},
    thread,
    time::{Duration, SystemTime},
};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::{
    identity::{Pin, id},
    secrets::{CryptoFailed, Secret, SecretError, SecretStore, random},
};

const FORMAT: u32 = 1;
/// While a removed phone is remembered, to tell it so when it comes back.
const REMEMBERED: Duration = Duration::from_secs(90 * 24 * 60 * 60);
/// After it, a phone that never came back from its pairing counts as removed: it may not even
/// know that it was stored.
const FIRST_SESSION: Duration = Duration::from_secs(10 * 60);

/// Windows does not replace a file that another program is reading, such as an antivirus. It
/// takes a moment.
const REPLACE_TRIES: u32 = 20;
const REPLACE_PAUSE: Duration = Duration::from_millis(50);

/// The time of day, which the dates of the phones need: they outlive the process.
#[derive(Clone)]
pub struct WallClock(Arc<dyn Fn() -> SystemTime + Send + Sync>);

impl WallClock {
    pub fn new(now: impl Fn() -> SystemTime + Send + Sync + 'static) -> Self {
        Self(Arc::new(now))
    }

    pub(crate) fn now(&self) -> u64 {
        self.0()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |time| time.as_secs())
    }
}

impl Default for WallClock {
    fn default() -> Self {
        Self::new(SystemTime::now)
    }
}

impl fmt::Debug for WallClock {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("WallClock")
    }
}

/// `dev_` and 26 characters. It is not a secret.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct DeviceId(String);

impl DeviceId {
    fn random() -> Result<Self, CryptoFailed> {
        let bytes: [u8; 16] = random()?;
        Ok(Self(id("dev", &bytes)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// What a log may say.
    pub(crate) fn short(&self) -> &str {
        self.0.get(..12).unwrap_or(&self.0)
    }
}

/// Dates are seconds since 1970, UTC.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Phone {
    pub device_id: DeviceId,
    /// What the phone calls itself, already cleaned.
    pub name: String,
    pub pin: Pin,
    pub paired_at: u64,
    /// When its last session began or ended. Nothing until the first one.
    pub last_seen_at: Option<u64>,
    removed_at: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Standing {
    Paired,
    /// It may enter only to hear that it was removed.
    Removed,
}

impl Phone {
    /// Nothing when it is a stranger again.
    fn standing(&self, now: u64) -> Option<Standing> {
        let removed_at = self.removed_at.or_else(|| {
            let limit = self.paired_at + FIRST_SESSION.as_secs();
            (self.last_seen_at.is_none() && now >= limit).then_some(limit)
        });
        match removed_at {
            None => Some(Standing::Paired),
            Some(at) if now.saturating_sub(at) < REMEMBERED.as_secs() => Some(Standing::Removed),
            Some(_) => None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum DevicesError {
    /// Starting an empty list over it would forget every phone, so the person decides.
    #[error("the list of phones cannot be read")]
    Unreadable(#[source] Option<serde_json::Error>),
    #[error("the list of phones cannot be used")]
    File(#[from] io::Error),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error(transparent)]
    Crypto(#[from] CryptoFailed),
}

#[derive(Serialize, Deserialize)]
struct Contents {
    version: u32,
    devices: Vec<Phone>,
}

pub struct Devices {
    path: PathBuf,
    secrets: Arc<dyn SecretStore>,
    clock: WallClock,
    /// Read at each handshake and at each request, so nobody holds it while the disk works.
    phones: RwLock<Vec<Phone>>,
    /// Held while the list changes.
    changing: Mutex<()>,
    changes: watch::Sender<()>,
}

impl fmt::Debug for Devices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Devices")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

/// Everything that changes the list, and `discovery_key`, waits for the disk or for the
/// credential store.
impl Devices {
    /// Creates the folder of `path` when it is missing.
    pub fn open(
        path: &Path,
        secrets: Arc<dyn SecretStore>,
        clock: WallClock,
    ) -> Result<Self, DevicesError> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let devices = Self {
            path: path.to_owned(),
            secrets,
            clock,
            phones: RwLock::new(read(path)?),
            changing: Mutex::new(()),
            changes: watch::Sender::new(()),
        };
        devices.forget_strangers();
        Ok(devices)
    }

    /// Without the removed ones.
    pub fn paired(&self) -> Vec<Phone> {
        let now = self.clock.now();
        let mut phones = self.all();
        phones.retain(|phone| phone.standing(now) == Some(Standing::Paired));
        phones
    }

    /// Those to call: also the removed ones, which do not know it yet.
    pub(crate) fn expected(&self) -> Vec<(Phone, Standing)> {
        let now = self.clock.now();
        let phones = self.all().into_iter();
        let expected = phones.filter_map(|phone| Some((phone.standing(now)?, phone)));
        expected
            .map(|(standing, phone)| (phone, standing))
            .collect()
    }

    pub(crate) fn clock(&self) -> WallClock {
        self.clock.clone()
    }

    /// Told whenever the list changes. What time alone changes, it does not tell.
    pub(crate) fn changes(&self) -> watch::Receiver<()> {
        self.changes.subscribe()
    }

    /// What the computer signs its calls to this phone with. Nothing if the store lost it: then
    /// the phone has to be paired again.
    pub fn discovery_key(&self, id: &DeviceId) -> Result<Option<Secret<[u8; 32]>>, SecretError> {
        let key = self.secrets.read(&key_name(id))?;
        Ok(key
            .and_then(|key| <[u8; 32]>::try_from(key.expose().as_slice()).ok())
            .map(Secret::new))
    }

    pub(crate) fn recognize(&self, pin: &Pin) -> Option<(Phone, Standing)> {
        self.find(|phone| phone.pin == *pin)
    }

    pub(crate) fn standing(&self, id: &DeviceId) -> Option<Standing> {
        self.find(|phone| phone.device_id == *id)
            .map(|(_, standing)| standing)
    }

    /// A phone that comes again with a key of the list is the same phone.
    pub(crate) fn add(
        &self,
        name: String,
        pin: Pin,
    ) -> Result<(Phone, Secret<[u8; 32]>), DevicesError> {
        let known = self.all().into_iter().find(|phone| phone.pin == pin);
        let device_id = match &known {
            Some(phone) => phone.device_id.clone(),
            None => DeviceId::random()?,
        };
        let phone = Phone {
            device_id,
            name,
            pin,
            paired_at: self.clock.now(),
            last_seen_at: None,
            removed_at: None,
        };
        let key = Secret::random()?;
        let key_name = key_name(&phone.device_id);
        let key_before = self.secrets.read(&key_name)?;
        self.secrets
            .write(&key_name, &Secret::new(key.expose().to_vec()))?;
        let saved = self.change(|phones| {
            phones.retain(|other| other.pin != pin);
            phones.push(phone.clone());
        });
        if let Err(error) = saved {
            // The person is told that it was not paired: it must not be, until the next start.
            self.take_back(&phone, known);
            let _ = match key_before {
                Some(before) => self.secrets.write(&key_name, &before),
                None => self.secrets.delete(&key_name),
            };
            return Err(error.into());
        }
        Ok((phone, key))
    }

    /// Only what `add` did: the rest of the list may have changed meanwhile, and so may this
    /// phone, which can be removed as soon as it is there.
    fn take_back(&self, added: &Phone, before: Option<Phone>) {
        // What cannot be written now could not be written before either.
        let _ = self.change(|phones| {
            let is_added = |phone: &Phone| phone.device_id == added.device_id;
            let Some(place) = phones.iter().position(is_added) else {
                return;
            };
            let removed_at = phones.remove(place).removed_at;
            phones.extend(before.map(|before| Phone {
                removed_at: removed_at.or(before.removed_at),
                ..before
            }));
        });
    }

    /// Takes effect even when it cannot be written, which is an error because the phone would be
    /// back at the next start.
    pub(crate) fn remove(&self, id: &DeviceId) -> Result<(), DevicesError> {
        let now = self.clock.now();
        self.change(|phones| {
            for phone in phones.iter_mut().filter(|phone| phone.device_id == *id) {
                phone.removed_at.get_or_insert(now);
            }
        })?;
        Ok(())
    }

    /// For the phone that forgets this computer: there is nobody left to tell anything.
    pub(crate) fn forget(&self, id: &DeviceId) -> Result<(), DevicesError> {
        self.change(|phones| phones.retain(|phone| phone.device_id != *id))?;
        self.secrets.delete(&key_name(id))?;
        Ok(())
    }

    pub(crate) fn seen(&self, id: &DeviceId) -> Result<(), DevicesError> {
        let now = self.clock.now();
        self.change(|phones| {
            for phone in phones.iter_mut().filter(|phone| phone.device_id == *id) {
                phone.last_seen_at = Some(now);
            }
        })?;
        Ok(())
    }

    fn all(&self) -> Vec<Phone> {
        self.phones
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn find(&self, wanted: impl Fn(&Phone) -> bool) -> Option<(Phone, Standing)> {
        let now = self.clock.now();
        let phones = self.phones.read().unwrap_or_else(PoisonError::into_inner);
        let phone = phones.iter().find(|phone| wanted(phone))?;
        Some((phone.clone(), phone.standing(now)?))
    }

    /// In memory at once, and then in the file.
    fn change(&self, edit: impl FnOnce(&mut Vec<Phone>)) -> io::Result<()> {
        let _changing = self.changing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut devices = self.all();
        edit(&mut devices);
        self.phones
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .clone_from(&devices);
        self.changes.send_replace(());
        let contents = Contents {
            version: FORMAT,
            devices,
        };
        write(&self.path, &serde_json::to_vec_pretty(&contents)?)
    }

    /// Those removed too long ago. The dates decide who is a stranger; this only cleans.
    fn forget_strangers(&self) {
        let now = self.clock.now();
        for phone in self.all() {
            if phone.standing(now).is_none()
                && let Err(error) = self.forget(&phone.device_id)
            {
                tracing::warn!(%error, device = phone.device_id.short(), "a removed phone left something behind");
            }
        }
    }
}

fn key_name(id: &DeviceId) -> String {
    format!("discovery-key {}", id.as_str())
}

fn read(path: &Path) -> Result<Vec<Phone>, DevicesError> {
    let text = match fs::read(path) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.into()),
    };
    let contents: Contents =
        serde_json::from_slice(&text).map_err(|error| DevicesError::Unreadable(Some(error)))?;
    if contents.version != FORMAT {
        return Err(DevicesError::Unreadable(None));
    }
    Ok(contents.devices)
}

/// Writes a file whole or not at all.
pub(crate) fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    let mut file = tempfile::NamedTempFile::new_in(path.parent().unwrap_or(Path::new(".")))?;
    file.write_all(content)?;
    file.as_file().sync_all()?;
    let mut tries = REPLACE_TRIES;
    loop {
        tries -= 1;
        file = match file.persist(path) {
            Ok(_) => return Ok(()),
            Err(failed) if cfg!(windows) && tries > 0 && is_in_use(&failed.error) => failed.file,
            Err(failed) => return Err(failed.error),
        };
        thread::sleep(REPLACE_PAUSE);
    }
}

fn is_in_use(error: &io::Error) -> bool {
    /// `ERROR_SHARING_VIOLATION`.
    const SHARING_VIOLATION: i32 = 32;
    error.kind() == io::ErrorKind::PermissionDenied
        || error.raw_os_error() == Some(SHARING_VIOLATION)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU64, Ordering};

    use data_encoding::{BASE32_NOPAD, BASE64, BASE64URL_NOPAD, HEXLOWER, HEXUPPER};

    use super::*;
    use crate::common::MemorySecrets;

    const START: u64 = 1_798_200_000;
    const DAY: u64 = 24 * 60 * 60;

    /// A computer that can be started again, and whose clock obeys.
    struct Computer {
        folder: tempfile::TempDir,
        secrets: Arc<MemorySecrets>,
        time: Arc<AtomicU64>,
    }

    impl Computer {
        fn new() -> Self {
            Self {
                folder: tempfile::tempdir().unwrap(),
                secrets: Arc::default(),
                time: Arc::new(AtomicU64::new(START)),
            }
        }

        fn file(&self) -> PathBuf {
            self.folder.path().join("link").join("devices.json")
        }

        fn open(&self) -> Result<Devices, DevicesError> {
            let time = Arc::clone(&self.time);
            let clock = WallClock::new(move || {
                SystemTime::UNIX_EPOCH + Duration::from_secs(time.load(Ordering::Relaxed))
            });
            Devices::open(&self.file(), self.secrets.clone(), clock)
        }

        fn wait(&self, seconds: u64) {
            self.time.fetch_add(seconds, Ordering::Relaxed);
        }
    }

    fn pin(number: u8) -> Pin {
        serde_json::from_value(HEXLOWER.encode(&[number; 32]).into()).unwrap()
    }

    #[test]
    fn a_paired_phone_is_there_after_a_restart() {
        let computer = Computer::new();
        let devices = computer.open().unwrap();
        assert!(devices.paired().is_empty());
        let (phone, key) = devices.add("Pixel 9".into(), pin(1)).unwrap();
        assert!(phone.device_id.as_str().starts_with("dev_"));
        assert_eq!(phone.device_id.as_str().len(), 30);
        computer.wait(5);
        devices.seen(&phone.device_id).unwrap();

        computer.wait(300 * DAY);
        let devices = computer.open().unwrap();
        let expected = Phone {
            last_seen_at: Some(START + 5),
            ..phone
        };
        assert_eq!(devices.paired(), std::slice::from_ref(&expected));
        assert_eq!(
            devices.recognize(&pin(1)),
            Some((expected.clone(), Standing::Paired))
        );
        assert_eq!(devices.recognize(&pin(2)), None);
        let kept = devices.discovery_key(&expected.device_id).unwrap().unwrap();
        assert_eq!(kept.expose(), key.expose());
    }

    #[test]
    fn a_removed_phone_is_remembered_for_ninety_days() {
        let computer = Computer::new();
        let devices = computer.open().unwrap();
        let (phone, _) = devices.add("Pixel 9".into(), pin(1)).unwrap();
        devices.seen(&phone.device_id).unwrap();
        devices.remove(&phone.device_id).unwrap();
        assert!(devices.paired().is_empty());

        computer.wait(90 * DAY - 1);
        let devices = computer.open().unwrap();
        // Removing it again does not start the count again.
        devices.remove(&phone.device_id).unwrap();
        assert_eq!(devices.standing(&phone.device_id), Some(Standing::Removed));
        // The computer still has to call it.
        assert!(devices.discovery_key(&phone.device_id).unwrap().is_some());

        computer.wait(1);
        assert_eq!(devices.recognize(&pin(1)), None);
        let devices = computer.open().unwrap();
        assert_eq!(devices.all(), []);
        assert!(computer.secrets.is_empty());
    }

    #[test]
    fn a_phone_that_never_opens_a_session_counts_as_removed_after_ten_minutes() {
        let computer = Computer::new();
        let devices = computer.open().unwrap();
        let (silent, _) = devices.add("Silent".into(), pin(1)).unwrap();
        let (other, _) = devices.add("Pixel 9".into(), pin(2)).unwrap();
        computer.wait(599);
        devices.seen(&other.device_id).unwrap();
        assert_eq!(devices.standing(&silent.device_id), Some(Standing::Paired));
        computer.wait(1);
        assert_eq!(devices.standing(&silent.device_id), Some(Standing::Removed));
        assert_eq!(devices.standing(&other.device_id), Some(Standing::Paired));
        computer.wait(90 * DAY);
        assert_eq!(computer.open().unwrap().all().len(), 1);
    }

    #[test]
    fn pairing_again_with_the_same_key_is_the_same_phone() {
        let computer = Computer::new();
        let devices = computer.open().unwrap();
        let (first, old) = devices.add("Pixel 9".into(), pin(1)).unwrap();
        devices.remove(&first.device_id).unwrap();
        let (second, new) = devices.add("Pixel 9 again".into(), pin(1)).unwrap();
        assert_eq!(second.device_id, first.device_id);
        assert_ne!(new.expose(), old.expose());
        assert_eq!(devices.paired(), [second]);
    }

    #[test]
    fn a_forgotten_phone_leaves_nothing() {
        let computer = Computer::new();
        let devices = computer.open().unwrap();
        let (phone, _) = devices.add("Pixel 9".into(), pin(1)).unwrap();
        devices.forget(&phone.device_id).unwrap();
        assert_eq!(devices.recognize(&pin(1)), None);
        assert!(computer.secrets.is_empty());
        assert!(
            !fs::read_to_string(computer.file())
                .unwrap()
                .contains("Pixel")
        );
    }

    #[test]
    fn a_list_that_cannot_be_read_is_left_alone() {
        for text in ["", "{\"version\": 1}", r#"{"version": 2, "devices": []}"#] {
            let computer = Computer::new();
            fs::create_dir_all(computer.file().parent().unwrap()).unwrap();
            fs::write(computer.file(), text).unwrap();
            assert!(matches!(computer.open(), Err(DevicesError::Unreadable(_))));
            assert_eq!(fs::read_to_string(computer.file()).unwrap(), text);
        }
    }

    #[test]
    fn a_phone_that_cannot_be_stored_is_not_paired() {
        let computer = Computer::new();
        let devices = computer.open().unwrap();
        computer.secrets.refuse(true);
        assert!(matches!(
            devices.add("One".into(), pin(1)),
            Err(DevicesError::Secret(_))
        ));
        computer.secrets.refuse(false);
        // No file can take the place of a folder.
        fs::create_dir_all(computer.file().join("in the way")).unwrap();
        assert!(matches!(
            devices.add("Two".into(), pin(2)),
            Err(DevicesError::File(_))
        ));
        assert_eq!(devices.all(), []);
        assert!(computer.secrets.is_empty());
    }

    #[test]
    fn a_phone_is_removed_even_when_it_cannot_be_written() {
        let computer = Computer::new();
        let devices = computer.open().unwrap();
        let (phone, _) = devices.add("Pixel 9".into(), pin(1)).unwrap();
        fs::remove_file(computer.file()).unwrap();
        fs::create_dir_all(computer.file().join("in the way")).unwrap();
        devices.remove(&phone.device_id).unwrap_err();
        assert_eq!(devices.standing(&phone.device_id), Some(Standing::Removed));
    }

    #[test]
    fn no_file_holds_a_secret() {
        let computer = Computer::new();
        let devices = computer.open().unwrap();
        crate::Identity::load_or_create(&*computer.secrets).unwrap();
        devices.add("Pixel 9".into(), pin(1)).unwrap();
        let folder = computer.file();
        let written: Vec<String> = fs::read_dir(folder.parent().unwrap())
            .unwrap()
            .map(|file| fs::read_to_string(file.unwrap().path()).unwrap())
            .collect();
        assert_eq!(written.len(), 1, "a partial file was left");
        let secrets = computer.secrets.all();
        assert_eq!(secrets.len(), 2);
        for secret in secrets {
            for form in [
                HEXLOWER.encode(&secret),
                HEXUPPER.encode(&secret),
                BASE64.encode(&secret),
                BASE64URL_NOPAD.encode(&secret),
                BASE32_NOPAD.encode(&secret),
                serde_json::to_string(&secret).unwrap(),
            ] {
                assert!(!written[0].contains(&form));
            }
        }
    }
}
