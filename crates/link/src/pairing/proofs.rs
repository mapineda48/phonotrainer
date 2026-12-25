//! What pairing computes: the notation of `docs/phone-link.md`, 4.2, and nothing else.
//! `tests/vectors.json` says what the results are.

use aws_lc_rs::{
    error::Unspecified,
    hkdf::{HKDF_SHA256, Salt},
    hmac::{self, HMAC_SHA256},
};
use data_encoding::BASE32_NOPAD;

use crate::{
    identity::{Pin, sha256},
    secrets::{CryptoFailed, Secret},
};

pub(super) type Nonce = [u8; 16];
pub(super) type Hash = [u8; 32];

/// `S`, and the keys that come from it.
pub(super) struct Code {
    secret: Secret<[u8; 10]>,
    pub(super) proof_key: ProofKey,
    pub(super) probe_key: Secret<Hash>,
}

impl Code {
    pub(super) fn random() -> Result<Self, CryptoFailed> {
        Self::of(Secret::random()?)
    }

    fn of(secret: Secret<[u8; 10]>) -> Result<Self, CryptoFailed> {
        let derive = |info: &[u8]| {
            let mut key = [0; 32];
            Salt::new(HKDF_SHA256, &[])
                .extract(secret.expose())
                .expand(&[info], HKDF_SHA256)?
                .fill(&mut key)?;
            Ok::<_, Unspecified>(key)
        };
        let proof_key = derive(b"pt2/pair/proof").map_err(|_| CryptoFailed)?;
        let probe_key = derive(b"pt2/pair/probe").map_err(|_| CryptoFailed)?;
        Ok(Self {
            secret,
            proof_key: ProofKey(hmac::Key::new(HMAC_SHA256, &proof_key)),
            probe_key: Secret::new(probe_key),
        })
    }

    pub(super) fn qr(&self, computer: &Pin) -> String {
        let content = [&[1], self.secret.expose().as_slice(), computer.as_bytes()].concat();
        format!("PT2:{}", BASE32_NOPAD.encode(&content))
    }

    pub(super) fn typed(&self) -> String {
        let mut text = BASE32_NOPAD.encode(self.secret.expose());
        for place in [12, 8, 4] {
            text.insert(place, '-');
        }
        text
    }
}

/// What the phone promises about its nonce before it sees that of the computer.
pub(super) fn seal(nonce: &Nonce) -> Hash {
    sha256(&[b"pt2/pair/nonce", nonce])
}

/// `T`: this connection, and what was said on it. Every part has a fixed length.
pub(super) struct Transcript(Vec<u8>);

impl Transcript {
    pub(super) fn new(computer: &Pin, phone: &Pin, seal: &Hash, nonce: &Nonce) -> Self {
        let parts: [&[u8]; 6] = [
            b"pt2-pair",
            &[1],
            computer.as_bytes(),
            phone.as_bytes(),
            seal,
            nonce,
        ];
        Self(parts.concat())
    }
}

/// `Kproof`.
pub(super) struct ProofKey(hmac::Key);

impl ProofKey {
    pub(super) fn computer_proof(&self, transcript: &Transcript) -> Hash {
        self.sign(&[b"c", &transcript.0])
    }

    /// In constant time.
    pub(super) fn is_phone_proof(
        &self,
        proof: &Hash,
        transcript: &Transcript,
        nonce: &Nonce,
    ) -> bool {
        let message = [b"p", transcript.0.as_slice(), nonce].concat();
        hmac::verify(&self.0, &message, proof).is_ok()
    }

    /// The six digits that both screens show.
    pub(super) fn digits(&self, transcript: &Transcript, nonce: &Nonce) -> String {
        let [a, b, c, d, ..] = self.sign(&[b"n", &transcript.0, nonce]);
        format!("{:06}", u32::from_be_bytes([a, b, c, d]) % 1_000_000)
    }

    fn sign(&self, message: &[&[u8]]) -> Hash {
        let mut hash = [0; 32];
        hash.copy_from_slice(hmac::sign(&self.0, &message.concat()).as_ref());
        hash
    }
}

#[cfg(test)]
mod tests {
    use data_encoding::HEXLOWER;
    use rustls::pki_types::SubjectPublicKeyInfoDer;
    use serde_json::Value;

    use super::*;

    fn bytes<const N: usize>(pairing: &Value, name: &str) -> [u8; N] {
        let text = pairing[name].as_str().unwrap();
        HEXLOWER
            .decode(text.as_bytes())
            .unwrap()
            .try_into()
            .unwrap()
    }

    #[test]
    fn everything_is_as_a_third_program_computed_it() {
        let vectors: Value =
            serde_json::from_str(include_str!("../../tests/vectors.json")).unwrap();
        let pairings = vectors["pairings"].as_array().unwrap();
        assert_eq!(pairings.len(), 3);
        for pairing in pairings {
            let pin = |name| {
                let key: [u8; 91] = bytes(pairing, name);
                Pin::of_key(&SubjectPublicKeyInfoDer::from(key.as_slice()))
            };
            let (computer, phone) = (pin("computer_spki"), pin("phone_spki"));
            assert_eq!(computer.as_bytes(), &bytes(pairing, "computer_pin"));
            assert_eq!(phone.as_bytes(), &bytes(pairing, "phone_pin"));

            let code = Code::of(Secret::new(bytes(pairing, "secret"))).unwrap();
            assert_eq!(code.qr(&computer), pairing["qr"]);
            assert_eq!(code.qr(&computer).len(), 73);
            assert_eq!(code.typed(), pairing["typed"]);
            assert_eq!(code.probe_key.expose(), &bytes(pairing, "probe_key"));

            let nonce = bytes(pairing, "phone_nonce");
            let seal = seal(&nonce);
            assert_eq!(seal, bytes(pairing, "phone_seal"));
            let other = bytes(pairing, "computer_nonce");
            let transcript = Transcript::new(&computer, &phone, &seal, &other);
            assert_eq!(transcript.0, bytes::<121>(pairing, "transcript"));

            let key = &code.proof_key;
            // The key of the proofs does not come out of the library.
            let expected = hmac::Key::new(HMAC_SHA256, &bytes::<32>(pairing, "proof_key"));
            let same = hmac::sign(&expected, b"anything");
            hmac::verify(&key.0, b"anything", same.as_ref()).unwrap();
            assert_eq!(
                key.computer_proof(&transcript),
                bytes(pairing, "computer_proof")
            );
            let mut proof: Hash = bytes(pairing, "phone_proof");
            assert!(key.is_phone_proof(&proof, &transcript, &nonce));
            assert_eq!(key.digits(&transcript, &nonce), pairing["digits"]);
            proof[31] ^= 1;
            assert!(!key.is_phone_proof(&proof, &transcript, &nonce));
        }
    }
}
