//! Where the secrets are kept: the credential store of the system, and nowhere else.
//!
//! `docs/phone-link.md`, 3.7, says what that is worth.

use std::{collections::HashMap, fmt, sync::Arc};

use aws_lc_rs::rand;
use keyring_core::{CredentialStore, Entry, Error as KeyringError};

/// Something that no log, message or file may show.
#[derive(Clone)]
pub struct Secret<T>(T);

impl<T> Secret<T> {
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// To use it, not to show it.
    pub fn expose(&self) -> &T {
        &self.0
    }
}

impl<const N: usize> Secret<[u8; N]> {
    pub(crate) fn random() -> Result<Self, NoRandomness> {
        random().map(Self)
    }
}

impl<T> fmt::Debug for Secret<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

#[derive(Clone, Copy, Debug, thiserror::Error)]
#[error("the system gives no random numbers")]
pub struct NoRandomness;

pub(crate) fn random<const N: usize>() -> Result<[u8; N], NoRandomness> {
    let mut bytes = [0; N];
    rand::fill(&mut bytes).map_err(|_| NoRandomness)?;
    Ok(bytes)
}

/// Small secrets by name. Calls block, and may wait for the person to unlock the store.
pub trait SecretStore: Send + Sync {
    /// Nothing when it was never written.
    fn read(&self, name: &str) -> Result<Option<Secret<Vec<u8>>>, SecretError>;

    fn write(&self, name: &str, secret: &Secret<Vec<u8>>) -> Result<(), SecretError>;

    /// Deleting what is not there is not a failure.
    fn delete(&self, name: &str) -> Result<(), SecretError>;
}

type Cause = Box<dyn std::error::Error + Send + Sync>;

#[derive(Debug, thiserror::Error)]
pub enum SecretError {
    /// A Linux desktop without a Secret Service, for one. The link stays off: a plain file is not
    /// a place for a key.
    #[error("this computer has no credential store that can be used")]
    NoStore(#[source] Option<Cause>),
    /// The person did not unlock it, or the system refuses.
    #[error("the credential store does not let its secrets be used")]
    Denied(#[source] Cause),
    #[error("the credential store failed")]
    Failed(#[source] Option<Cause>),
}

impl From<KeyringError> for SecretError {
    /// Some errors of `keyring_core` carry the secret itself. Only the cause that the system gave
    /// goes on.
    fn from(error: KeyringError) -> Self {
        match error {
            KeyringError::NoStorageAccess(cause) => Self::Denied(cause),
            KeyringError::PlatformFailure(cause) => Self::Failed(Some(cause)),
            _ => Self::Failed(None),
        }
    }
}

/// The Credential Manager of Windows, or the Secret Service of a Linux desktop.
pub struct SystemSecrets {
    store: Arc<CredentialStore>,
    /// Under which the system lists them.
    service: String,
}

impl fmt::Debug for SystemSecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemSecrets")
            .field("service", &self.service)
            .finish_non_exhaustive()
    }
}

impl SystemSecrets {
    pub fn open(service: &str) -> Result<Self, SecretError> {
        Ok(Self {
            store: system_store()?,
            service: service.to_owned(),
        })
    }

    fn entry(&self, name: &str) -> Result<Entry, SecretError> {
        // Otherwise a domain would copy them to the other computers of the person, and one key
        // must mean one computer.
        let modifiers = cfg!(windows).then(|| HashMap::from([("persistence", "Local")]));
        Ok(self.store.build(&self.service, name, modifiers.as_ref())?)
    }
}

#[cfg(windows)]
fn system_store() -> Result<Arc<CredentialStore>, SecretError> {
    match windows_native_keyring_store::Store::new() {
        Ok(store) => Ok(store),
        Err(error) => Err(no_store(error)),
    }
}

#[cfg(target_os = "linux")]
fn system_store() -> Result<Arc<CredentialStore>, SecretError> {
    match zbus_secret_service_keyring_store::Store::new() {
        Ok(store) => Ok(store),
        Err(error) => Err(no_store(error)),
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
fn system_store() -> Result<Arc<CredentialStore>, SecretError> {
    Err(SecretError::NoStore(None))
}

#[cfg(any(windows, target_os = "linux"))]
fn no_store(error: KeyringError) -> SecretError {
    match SecretError::from(error) {
        SecretError::Denied(cause) => SecretError::NoStore(Some(cause)),
        SecretError::NoStore(cause) | SecretError::Failed(cause) => SecretError::NoStore(cause),
    }
}

impl SecretStore for SystemSecrets {
    fn read(&self, name: &str) -> Result<Option<Secret<Vec<u8>>>, SecretError> {
        match self.entry(name)?.get_secret() {
            Ok(secret) => Ok(Some(Secret::new(secret))),
            Err(KeyringError::NoEntry) => Ok(None),
            Err(error) => Err(error.into()),
        }
    }

    fn write(&self, name: &str, secret: &Secret<Vec<u8>>) -> Result<(), SecretError> {
        Ok(self.entry(name)?.set_secret(secret.expose())?)
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_does_not_show_itself() {
        let secret = Secret::new(String::from("ABCD"));
        assert_eq!(
            format!("{secret:?} {:#?}", Some(&secret))
                .matches("ABCD")
                .count(),
            0
        );
        assert_eq!(secret.expose(), "ABCD");
    }

    #[test]
    fn an_error_of_the_store_does_not_carry_the_secret() {
        let raw = b"a secret".to_vec();
        for error in [
            KeyringError::BadEncoding(raw.clone()),
            KeyringError::BadDataFormat(raw.clone(), "unreadable".into()),
        ] {
            assert!(format!("{error:?}").contains(&format!("{raw:?}")));
            let error = SecretError::from(error);
            assert!(!format!("{error:?}").contains(&format!("{raw:?}")));
        }
    }

    /// It touches the credentials of whoever runs it: by hand, `cargo test -p pt-link -- --ignored`.
    #[test]
    #[ignore = "writes to the real credential store of this user, and deletes what it wrote"]
    fn the_store_of_the_system_keeps_and_deletes_a_secret() {
        struct Clean<'a>(&'a SystemSecrets);
        impl Drop for Clean<'_> {
            fn drop(&mut self) {
                self.0.delete("a test").unwrap();
            }
        }
        let open = || SystemSecrets::open("PhonoTrainer tests").unwrap();
        let store = open();
        let _clean = Clean(&store);

        assert!(store.read("a test").unwrap().is_none());
        for bytes in [vec![0, 159, 146, 150], vec![7; 200]] {
            store.write("a test", &Secret::new(bytes.clone())).unwrap();
            assert_eq!(open().read("a test").unwrap().unwrap().expose(), &bytes);
        }
        store.delete("a test").unwrap();
        assert!(open().read("a test").unwrap().is_none());
        store.delete("a test").unwrap();
    }
}
