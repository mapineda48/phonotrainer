//! A credential store that lasts as long as the test.

use std::{
    collections::BTreeMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use super::{Secret, SecretError, SecretStore};

#[derive(Default)]
pub struct MemorySecrets {
    secrets: Mutex<BTreeMap<String, Vec<u8>>>,
    refuses: AtomicBool,
}

impl MemorySecrets {
    /// As when the person does not unlock it.
    pub fn refuse(&self, refuses: bool) {
        self.refuses.store(refuses, Ordering::Relaxed);
    }

    pub fn all(&self) -> Vec<Vec<u8>> {
        self.secrets.lock().unwrap().values().cloned().collect()
    }

    pub fn is_empty(&self) -> bool {
        self.all().is_empty()
    }

    fn check(&self) -> Result<(), SecretError> {
        if self.refuses.load(Ordering::Relaxed) {
            return Err(SecretError::Denied("locked".into()));
        }
        Ok(())
    }
}

impl SecretStore for MemorySecrets {
    fn read(&self, name: &str) -> Result<Option<Secret<Vec<u8>>>, SecretError> {
        self.check()?;
        let secret = self.secrets.lock().unwrap().get(name).cloned();
        Ok(secret.map(Secret::new))
    }

    fn write(&self, name: &str, secret: &Secret<Vec<u8>>) -> Result<(), SecretError> {
        self.check()?;
        let secret = secret.expose().clone();
        self.secrets.lock().unwrap().insert(name.into(), secret);
        Ok(())
    }

    fn delete(&self, name: &str) -> Result<(), SecretError> {
        self.check()?;
        self.secrets.lock().unwrap().remove(name);
        Ok(())
    }
}
