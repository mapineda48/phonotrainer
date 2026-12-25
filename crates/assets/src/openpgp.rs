//! The one kind of OpenPGP signature that yt-dlp publishes: of a whole file, with RSA, in a packet
//! of version 4 (RFC 9580, section 5.2.3). Anything else counts as not signed.
//!
//! The arithmetic is of AWS-LC, which already checks the certificates of every download. What is
//! here only takes the packets apart.

use aws_lc_rs::signature::{
    RSA_PKCS1_2048_8192_SHA256, RSA_PKCS1_2048_8192_SHA512, RsaPublicKeyComponents,
};

const SIGNATURE: u8 = 2;
const PUBLIC_KEY: u8 = 6;
const RSA: u8 = 1;
const SHA256: u8 = 8;
const SHA512: u8 = 10;

/// Whether one of the `signatures` of this document was made with `key`, a public key as `gpg
/// --export` writes it.
pub(crate) fn is_signed(document: &[u8], signatures: &[u8], key: &[u8]) -> bool {
    let Some(key) = packets(key).find(|(kind, _)| *kind == PUBLIC_KEY) else {
        return false;
    };
    let Some(key) = public_key(key.1) else {
        return false;
    };
    packets(signatures)
        .filter(|(kind, _)| *kind == SIGNATURE)
        .any(|(_, signature)| verify(document, signature, &key) == Some(()))
}

fn public_key(packet: &[u8]) -> Option<RsaPublicKeyComponents<Vec<u8>>> {
    let mut rest = Reader(packet);
    let version = rest.byte()?;
    let _created = rest.take(4)?;
    if (version, rest.byte()?) != (4, RSA) {
        return None;
    }
    Some(RsaPublicKeyComponents {
        n: rest.number()?.to_vec(),
        e: rest.number()?.to_vec(),
    })
}

fn verify(document: &[u8], signature: &[u8], key: &RsaPublicKeyComponents<Vec<u8>>) -> Option<()> {
    /// The kind of a signature of a file as it is, byte by byte.
    const WHOLE_FILE: u8 = 0;

    let mut rest = Reader(signature);
    let (version, kind, algorithm, hash) = (rest.byte()?, rest.byte()?, rest.byte()?, rest.byte()?);
    if (version, kind, algorithm) != (4, WHOLE_FILE, RSA) {
        return None;
    }
    let algorithm = match hash {
        SHA256 => &RSA_PKCS1_2048_8192_SHA256,
        SHA512 => &RSA_PKCS1_2048_8192_SHA512,
        _ => return None,
    };
    let signed_details = usize::from(rest.short()?);
    rest.take(signed_details)?;
    // What the signature says of itself is signed after the document, with its length at the end.
    let signed = signature.get(..signature.len() - rest.0.len())?;
    let mut message = [document, signed, &[4, 0xFF]].concat();
    message.extend_from_slice(&u32::try_from(signed.len()).ok()?.to_be_bytes());

    let unsigned_details = usize::from(rest.short()?);
    rest.take(unsigned_details)?;
    let _start_of_hash = rest.take(2)?;
    let number = rest.number()?;
    // It is written without the zeros at its start.
    let mut padded = vec![0; key.n.len().checked_sub(number.len())?];
    padded.extend_from_slice(number);
    key.verify(algorithm, &message, &padded).ok()
}

/// The kind and the content of each packet, up to the first that cannot be read.
fn packets(bytes: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut rest = Reader(bytes);
    std::iter::from_fn(move || rest.packet())
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Option<&'a [u8]> {
        let (taken, rest) = self.0.split_at_checked(length)?;
        self.0 = rest;
        Some(taken)
    }

    fn byte(&mut self) -> Option<u8> {
        self.take(1).map(|bytes| bytes[0])
    }

    fn short(&mut self) -> Option<u16> {
        Some(u16::from_be_bytes(self.take(2)?.try_into().ok()?))
    }

    fn long(&mut self) -> Option<usize> {
        let long = u32::from_be_bytes(self.take(4)?.try_into().ok()?);
        usize::try_from(long).ok()
    }

    /// The length of a number is in bits.
    fn number(&mut self) -> Option<&'a [u8]> {
        let bits = usize::from(self.short()?);
        self.take(bits.div_ceil(8))
    }

    fn packet(&mut self) -> Option<(u8, &'a [u8])> {
        let header = self.byte()?;
        let (kind, length) = match header >> 6 {
            0b10 => {
                let length = match header & 0b11 {
                    0 => usize::from(self.byte()?),
                    1 => usize::from(self.short()?),
                    2 => self.long()?,
                    _ => return None,
                };
                ((header >> 2) & 0b1111, length)
            }
            0b11 => {
                let length = match self.byte()? {
                    short @ 0..192 => usize::from(short),
                    first @ 192..224 => {
                        ((usize::from(first) - 192) << 8) + usize::from(self.byte()?) + 192
                    }
                    255 => self.long()?,
                    _ => return None,
                };
                (header & 0b11_1111, length)
            }
            _ => return None,
        };
        Some((kind, self.take(length)?))
    }
}

/// Signs as yt-dlp does, with a key that lasts one test.
#[cfg(test)]
pub(crate) mod signer {
    use aws_lc_rs::{
        rand::SystemRandom,
        rsa::KeySize,
        signature::{KeyPair, RSA_PKCS1_SHA512, RsaKeyPair},
    };

    use super::{PUBLIC_KEY, RSA, SHA512, SIGNATURE};

    pub(crate) struct Signer(RsaKeyPair);

    impl Signer {
        pub(crate) fn new() -> Self {
            Self(RsaKeyPair::generate(KeySize::Rsa2048).unwrap())
        }

        pub(crate) fn public_key(&self) -> Vec<u8> {
            // In DER, a key of this size is always 270 bytes: the headers, a zero, the modulus,
            // another header and the exponent.
            let key = self.0.public_key().as_ref();
            assert_eq!(key.len(), 270);
            let mut packet = vec![4, 0, 0, 0, 0, RSA];
            packet.extend(number(&key[9..265]));
            packet.extend(number(&key[267..]));
            framed(PUBLIC_KEY, &packet)
        }

        pub(crate) fn sign(&self, document: &[u8]) -> Vec<u8> {
            let created = [5, 2, 0, 0, 0, 0];
            let mut packet = vec![4, 0, RSA, SHA512, 0, 6];
            packet.extend(created);
            let mut message = [document, &packet, &[4, 0xFF]].concat();
            message.extend((packet.len() as u32).to_be_bytes());
            let mut signature = vec![0; self.0.public_modulus_len()];
            let random = SystemRandom::new();
            self.0
                .sign(&RSA_PKCS1_SHA512, &random, &message, &mut signature)
                .unwrap();
            packet.extend([0, 0, 0, 0]);
            let zeros = signature.iter().take_while(|byte| **byte == 0).count();
            packet.extend(number(&signature[zeros..]));
            framed(SIGNATURE, &packet)
        }
    }

    fn number(bytes: &[u8]) -> Vec<u8> {
        let bits = bytes.len() * 8 - bytes[0].leading_zeros() as usize;
        [&(bits as u16).to_be_bytes(), bytes].concat()
    }

    fn framed(kind: u8, packet: &[u8]) -> Vec<u8> {
        let mut framed = vec![0b1100_0000 | kind, 255];
        framed.extend((packet.len() as u32).to_be_bytes());
        framed.extend(packet);
        framed
    }
}

#[cfg(test)]
mod tests {
    use aws_lc_rs::digest::{SHA1_FOR_LEGACY_USE_ONLY, digest};

    use super::{signer::Signer, *};
    use crate::yt_dlp::KEY;

    const CHECKSUMS: &[u8] = include_bytes!("../tests/yt-dlp/SHA2-256SUMS");
    const SIGNED: &[u8] = include_bytes!("../tests/yt-dlp/SHA2-256SUMS.sig");

    #[test]
    fn a_release_of_yt_dlp_is_signed_with_its_key() {
        assert!(is_signed(CHECKSUMS, SIGNED, KEY));

        let mut changed = CHECKSUMS.to_vec();
        changed[0] ^= 1;
        assert!(!is_signed(&changed, SIGNED, KEY));
        assert!(!is_signed(CHECKSUMS, SIGNED, &Signer::new().public_key()));
    }

    /// `keys/yt-dlp.gpg` is `public.key` of the repository of yt-dlp, through `gpg --dearmor`. `gpg
    /// --show-keys` says the same of both.
    #[test]
    fn the_key_has_the_fingerprint_of_the_one_yt_dlp_publishes() {
        let (kind, packet) = packets(KEY).next().unwrap();
        assert_eq!(kind, PUBLIC_KEY);
        let framed = [&[0x99], &(packet.len() as u16).to_be_bytes()[..], packet].concat();
        let fingerprint = digest(&SHA1_FOR_LEGACY_USE_ONLY, &framed);
        let fingerprint: String = fingerprint
            .as_ref()
            .iter()
            .map(|byte| format!("{byte:02X}"))
            .collect();
        assert_eq!(fingerprint, "AC0CBBE6848D6A873464AF4E57CF65933B5A7581");
    }

    #[test]
    fn what_a_signature_says_of_itself_is_signed_too() {
        let signer = Signer::new();
        let (document, key) = (b"a document", signer.public_key());
        let signature = signer.sign(document);
        assert!(is_signed(document, &signature, &key));
        // Two of them, as when a project changes its key.
        let both = [Signer::new().sign(document), signature.clone()].concat();
        assert!(is_signed(document, &both, &key));

        // One second later.
        let mut changed = signature.clone();
        changed[17] ^= 1;
        assert!(!is_signed(document, &changed, &key));
    }

    #[test]
    fn a_damaged_signature_is_no_signature() {
        let signer = Signer::new();
        let (document, key) = (b"a document", signer.public_key());
        let signature = signer.sign(document);
        for length in 0..signature.len() {
            assert!(!is_signed(document, &signature[..length], &key), "{length}");
            assert!(!is_signed(
                document,
                &signature,
                &key[..length.min(key.len() - 1)]
            ));
        }
        assert!(!is_signed(document, b"<!DOCTYPE html>", &key));
    }
}
