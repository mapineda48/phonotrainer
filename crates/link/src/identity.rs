//! Who this computer is for the phones: a key, and the certificate that carries it.

use std::{fmt, sync::Arc};

use aws_lc_rs::digest;
use data_encoding::{BASE32_NOPAD, HEXLOWER};
use rcgen::{CertificateParams, DistinguishedName, DnType, KeyPair, PKCS_ECDSA_P256_SHA256};
use rustls::{
    crypto::aws_lc_rs::sign::any_ecdsa_type,
    pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, SubjectPublicKeyInfoDer},
    server::ParsedCertificate,
    sign::CertifiedKey,
};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

use crate::secrets::{Secret, SecretError, SecretStore};

const KEY_NAME: &str = "computer-key";

/// The SHA-256 of a public key as certificates carry it (`SubjectPublicKeyInfo`). It is all that
/// one side checks of the other's certificate, and it is not a secret.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Pin([u8; 32]);

impl Pin {
    pub fn of_key(key: &SubjectPublicKeyInfoDer<'_>) -> Self {
        Self(sha256(&[key]))
    }

    /// Read with the parser that checks the signature of the handshake, so that both look at the
    /// same key.
    pub fn of_certificate(certificate: &CertificateDer<'_>) -> Result<Self, rustls::Error> {
        let certificate = ParsedCertificate::try_from(certificate)?;
        Ok(Self::of_key(&certificate.subject_public_key_info()))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Debug for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pin({})", HEXLOWER.encode(&self.0))
    }
}

impl Serialize for Pin {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&HEXLOWER.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Pin {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = HEXLOWER.decode(text.as_bytes()).map_err(D::Error::custom)?;
        let pin = bytes
            .try_into()
            .map_err(|_| D::Error::custom("not 32 bytes"))?;
        Ok(Self(pin))
    }
}

pub(crate) fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut context = digest::Context::new(&digest::SHA256);
    for part in parts {
        context.update(part);
    }
    let mut hash = [0; 32];
    hash.copy_from_slice(context.finish().as_ref());
    hash
}

/// The form of the identifiers in `android/docs/server-contract.md`, 6.1, for 16 bytes.
pub(crate) fn id(prefix: &str, bytes: &[u8]) -> String {
    format!("{prefix}_{}", BASE32_NOPAD.encode(bytes).to_lowercase())
}

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("the key of this computer cannot be kept")]
    Store(#[from] SecretError),
    /// Making another one in its place would leave out every phone, so the person decides.
    #[error("the stored key of this computer cannot be read")]
    Unreadable,
    #[error("a key for this computer could not be made")]
    NotMade,
}

/// The key of this computer. It is made once; another one is another computer for the phones.
pub struct Identity {
    pin: Pin,
    certified: Arc<CertifiedKey>,
}

impl fmt::Debug for Identity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Identity")
            .field("pin", &self.pin)
            .finish_non_exhaustive()
    }
}

impl Identity {
    /// The one in the store, or a new one if there was never any.
    pub fn load_or_create(secrets: &dyn SecretStore) -> Result<Self, IdentityError> {
        if let Some(key) = secrets.read(KEY_NAME)? {
            return Self::from_key(&key).ok_or(IdentityError::Unreadable);
        }
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
            .map(|pair| Secret::new(pair.serialize_der()))
            .map_err(|_| IdentityError::NotMade)?;
        let identity = Self::from_key(&key).ok_or(IdentityError::NotMade)?;
        secrets.write(KEY_NAME, &key)?;
        Ok(identity)
    }

    /// The certificate is made each time: the phones look only at the key in it. The reasons for a
    /// failure are not told, because they would be about the bytes of a secret.
    fn from_key(key: &Secret<Vec<u8>>) -> Option<Self> {
        let key = PrivatePkcs8KeyDer::from(key.expose().as_slice());
        let pair = KeyPair::from_pkcs8_der_and_sign_algo(&key, &PKCS_ECDSA_P256_SHA256).ok()?;
        let mut certificate = CertificateParams::default();
        certificate.distinguished_name = DistinguishedName::new();
        certificate
            .distinguished_name
            .push(DnType::CommonName, "device");
        let certificate = certificate.self_signed(&pair).ok()?.der().clone();
        let signer = any_ecdsa_type(&PrivateKeyDer::from(key)).ok()?;
        Some(Self {
            pin: Pin::of_certificate(&certificate).ok()?,
            certified: Arc::new(CertifiedKey::new(vec![certificate], signer)),
        })
    }

    pub fn pin(&self) -> Pin {
        self.pin
    }

    /// Whoever has another key is another computer, so its name comes from the key.
    pub fn computer_id(&self) -> String {
        id("srv", &self.pin.0[..16])
    }

    pub(crate) fn certified(&self) -> Arc<CertifiedKey> {
        Arc::clone(&self.certified)
    }
}

#[cfg(test)]
mod tests {
    use data_encoding::BASE64;

    use super::*;
    use crate::memory_secrets::MemorySecrets;

    #[test]
    fn it_survives_a_restart() {
        let secrets = MemorySecrets::default();
        let first = Identity::load_or_create(&secrets).unwrap();
        let second = Identity::load_or_create(&secrets).unwrap();
        assert_eq!(first.pin(), second.pin());
        let other = Identity::load_or_create(&MemorySecrets::default()).unwrap();
        assert_ne!(first.pin(), other.pin());
        assert_eq!(first.computer_id(), second.computer_id());
        assert_ne!(first.computer_id(), other.computer_id());
        assert!(first.computer_id().starts_with("srv_"));
        assert_eq!(first.computer_id().len(), 30);
    }

    #[test]
    fn a_key_that_cannot_be_read_is_not_replaced() {
        let secrets = MemorySecrets::default();
        let broken = Secret::new(b"not a key".to_vec());
        secrets.write(KEY_NAME, &broken).unwrap();
        assert!(matches!(
            Identity::load_or_create(&secrets),
            Err(IdentityError::Unreadable)
        ));
        assert_eq!(secrets.all(), [b"not a key"]);

        // Nor is one that the store does not give.
        secrets.refuse(true);
        assert!(matches!(
            Identity::load_or_create(&secrets),
            Err(IdentityError::Store(SecretError::Denied(_)))
        ));
        secrets.refuse(false);
        assert_eq!(secrets.all(), [b"not a key"]);
    }

    #[test]
    fn its_certificate_says_what_the_document_says() {
        let identity = Identity::load_or_create(&MemorySecrets::default()).unwrap();
        let certified = identity.certified();
        let [certificate] = certified.cert.as_slice() else {
            panic!("one certificate, signed by itself");
        };
        let has = |part: &[u8]| certificate.windows(part.len()).any(|bytes| bytes == part);
        assert!(has(&[0xa0, 3, 2, 1, 2]), "version 3");
        assert!(has(b"device"));
        certified.keys_match().unwrap();
        // What comes before the point of any P-256 key.
        let key = ParsedCertificate::try_from(certificate)
            .unwrap()
            .subject_public_key_info();
        let kind = "3059301306072a8648ce3d020106082a8648ce3d03010703420004";
        assert!(HEXLOWER.encode(&key).starts_with(kind));
        assert_eq!(identity.pin(), Pin::of_key(&key));
    }

    #[test]
    fn it_does_not_show_its_key() {
        let secrets = MemorySecrets::default();
        let identity = Identity::load_or_create(&secrets).unwrap();
        let shown = format!("{identity:?} {:?}", identity.certified());
        let key = secrets.all().remove(0);
        // In the stored form, what comes after these 32 bytes is the public key.
        let private = &key[36..68];
        assert_eq!(key[..36].last_chunk(), Some(&[4, 32]));
        for part in private.windows(8) {
            assert!(!shown.contains(&HEXLOWER.encode(part)));
            assert!(!shown.contains(&BASE64.encode(part)));
            assert!(!shown.contains(format!("{part:?}").trim_matches(['[', ']'])));
        }
    }
}
