//! The datagrams with which the computer finds a phone. `docs/phone-link.md`, 6.1.
//!
//! The tag is a filter, not the authentication: whoever forged one would only get a call that
//! ends in the handshake.

use std::num::NonZeroU16;

use aws_lc_rs::{
    constant_time::verify_slices_are_equal,
    hmac::{self, HMAC_SHA256},
};

use crate::secrets::Secret;

/// Where the phone listens to the question.
pub(crate) const PORT: u16 = 45317;
/// More than any answer takes.
pub(crate) const LONGEST: usize = 64;

const NAME: &[u8; 4] = b"PTL1";
const PROBE: u8 = 1;
const HERE: u8 = 2;
const TAG: usize = 16;

/// The discovery key of a phone, or `Kprobe` while pairing.
pub(crate) type Key = Secret<[u8; 32]>;
pub(crate) type Nonce = [u8; 16];

/// "Is my phone there?", for the only one that has the key. The nonce makes each one different for
/// everybody else, and the time, seconds since 1970, makes it useless after an hour.
pub(crate) fn probe(key: &Key, nonce: &Nonce, seconds: u64) -> Vec<u8> {
    let mut datagram = [&NAME[..], &[PROBE], nonce, &seconds.to_be_bytes()].concat();
    let tag = tag(key, &datagram);
    datagram.extend(tag);
    datagram
}

/// "Here", before knowing whether who says it has the key.
pub(crate) struct Here<'a> {
    /// Of the question that it answers.
    pub(crate) nonce: &'a Nonce,
    port: &'a [u8; 2],
    signed: &'a [u8],
    tag: &'a [u8; TAG],
}

impl<'a> Here<'a> {
    /// Nothing if it is something else: anybody can send anything.
    pub(crate) fn read(datagram: &'a [u8]) -> Option<Self> {
        let (signed, tag) = datagram.split_last_chunk()?;
        let rest = signed.strip_prefix(NAME)?.strip_prefix(&[HERE])?;
        let (nonce, port) = rest.split_first_chunk()?;
        Some(Self {
            nonce,
            port: port.try_into().ok()?,
            signed,
            tag,
        })
    }

    /// Where the phone listens to the call. Nothing if it does not have the key.
    pub(crate) fn port(&self, key: &Key) -> Option<NonZeroU16> {
        verify_slices_are_equal(&tag(key, self.signed), self.tag).ok()?;
        NonZeroU16::new(u16::from_be_bytes(*self.port))
    }
}

fn tag(key: &Key, message: &[u8]) -> [u8; TAG] {
    let hash = hmac::sign(&hmac::Key::new(HMAC_SHA256, key.expose()), message);
    let mut tag = [0; TAG];
    tag.copy_from_slice(&hash.as_ref()[..TAG]);
    tag
}

/// What the phone answers, for the tests of the others.
#[cfg(test)]
pub(crate) fn here(key: &Key, nonce: &Nonce, port: u16) -> Vec<u8> {
    let mut datagram = [&NAME[..], &[HERE], nonce, &port.to_be_bytes()].concat();
    let tag = tag(key, &datagram);
    datagram.extend(tag);
    datagram
}

#[cfg(test)]
mod tests {
    use data_encoding::HEXLOWER;
    use serde_json::Value;

    use super::*;

    fn bytes(vector: &Value, name: &str) -> Vec<u8> {
        let text = vector[name].as_str().unwrap();
        HEXLOWER.decode(text.as_bytes()).unwrap()
    }

    /// The key, the nonce and the datagrams of each vector.
    fn vectors() -> Vec<(Key, Nonce, Value)> {
        let vectors: Value = serde_json::from_str(include_str!("../tests/vectors.json")).unwrap();
        let datagrams = vectors["datagrams"].as_array().unwrap();
        assert_eq!(datagrams.len(), 2);
        let of = |vector: &Value| {
            let key = Secret::new(bytes(vector, "key").try_into().unwrap());
            let nonce = bytes(vector, "nonce").try_into().unwrap();
            (key, nonce, vector.clone())
        };
        datagrams.iter().map(of).collect()
    }

    #[test]
    fn everything_is_as_a_third_program_computed_it() {
        for (key, nonce, vector) in vectors() {
            let seconds = vector["seconds"].as_u64().unwrap();
            let port = u16::try_from(vector["port"].as_u64().unwrap()).unwrap();
            let asked = probe(&key, &nonce, seconds);
            assert_eq!(asked, bytes(&vector, "probe"));
            assert_eq!(asked.len(), 45);
            let answer = bytes(&vector, "here");
            assert_eq!(answer.len(), 39);
            let read = Here::read(&answer).unwrap();
            assert_eq!(read.nonce, &nonce);
            assert_eq!(read.port(&key).unwrap().get(), port);
            assert_eq!(here(&key, &nonce, port), answer);
        }
    }

    #[test]
    fn a_changed_answer_is_nobody() {
        let (key, _, vector) = vectors().remove(0);
        let answer = bytes(&vector, "here");
        for place in 0..answer.len() {
            let mut answer = answer.clone();
            answer[place] ^= 1;
            let port = Here::read(&answer).and_then(|here| here.port(&key));
            assert_eq!(port, None, "byte {place}");
        }
        let other = Secret::new([7; 32]);
        assert_eq!(Here::read(&answer).unwrap().port(&other), None);
    }

    #[test]
    fn what_is_not_an_answer_is_not_read() {
        let (key, nonce, vector) = vectors().remove(0);
        let answer = bytes(&vector, "here");
        for length in 0..answer.len() {
            assert!(Here::read(&answer[..length]).is_none(), "{length} bytes");
        }
        assert!(Here::read(&[&answer[..], &[0]].concat()).is_none());
        // Its own question, which a broadcast can bring back.
        for name in ["probe", "remote_probe"] {
            assert!(Here::read(&bytes(&vector, name)).is_none(), "{name}");
        }
        // Nobody listens on port 0.
        let answer = here(&key, &nonce, 0);
        assert_eq!(Here::read(&answer).unwrap().port(&key), None);
    }
}
