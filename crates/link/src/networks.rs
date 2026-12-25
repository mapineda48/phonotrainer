//! On which networks the computer may look for a phone. `docs/phone-link.md`, 6.3.
//!
//! Nothing is sent on a network before somebody said that it is theirs: to the system, as people
//! do on Windows when they call a network private, or to the application, which asks once.

use std::fmt;

use aws_lc_rs::hmac::{self, HMAC_SHA256};
use data_encoding::HEXLOWER;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

use crate::{
    identity::id,
    secrets::{CryptoFailed, random},
};

/// Where an adapter is connected, as the system tells it.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct Network {
    /// What tells it from any other network, today and another day. It may be an address, so only
    /// [`Networks`] looks at it, and it is not kept.
    pub(crate) mark: Vec<u8>,
    /// The person told the system that it is theirs.
    pub(crate) is_private: bool,
    /// What the system calls it: only for the person to know which one is meant.
    pub(crate) name: Option<String>,
}

impl fmt::Debug for Network {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Network")
            .field("is_private", &self.is_private)
            .finish_non_exhaustive()
    }
}

/// A network, for this installation alone: it says nothing about which one it is.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct NetworkId(String);

/// Whether the computer looks for phones on a network.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Approval {
    Approved,
    Refused,
    /// The person has to be asked. Until then nothing is sent there.
    Unanswered,
}

/// What the person has answered.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Networks {
    salt: Salt,
    answers: Vec<Said>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Said {
    network: NetworkId,
    approved: bool,
}

/// Without it, whoever read the file could try the address of every router to see which it is.
#[derive(Clone)]
struct Salt([u8; 16]);

impl Networks {
    pub(crate) fn new() -> Result<Self, CryptoFailed> {
        Ok(Self {
            salt: Salt(random()?),
            answers: Vec::new(),
        })
    }

    pub(crate) fn id(&self, network: &Network) -> NetworkId {
        let key = hmac::Key::new(HMAC_SHA256, &self.salt.0);
        let hash = hmac::sign(&key, &network.mark);
        NetworkId(id("net", &hash.as_ref()[..16]))
    }

    /// What the person said here counts more than what they told the system.
    pub(crate) fn approval(&self, network: &Network) -> Approval {
        let id = self.id(network);
        let said = self.answers.iter().find(|said| said.network == id);
        match said {
            Some(said) if said.approved => Approval::Approved,
            Some(_) => Approval::Refused,
            None if network.is_private => Approval::Approved,
            None => Approval::Unanswered,
        }
    }

    pub(crate) fn answer(&mut self, network: &NetworkId, approved: bool) {
        self.answers.retain(|said| said.network != *network);
        self.answers.push(Said {
            network: network.clone(),
            approved,
        });
    }
}

impl fmt::Debug for Salt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Salt")
    }
}

impl Serialize for Salt {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&HEXLOWER.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Salt {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = HEXLOWER.decode(text.as_bytes()).map_err(D::Error::custom)?;
        let salt = bytes
            .try_into()
            .map_err(|_| D::Error::custom("not 16 bytes"))?;
        Ok(Self(salt))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(mark: &str, is_private: bool) -> Network {
        Network {
            mark: mark.into(),
            is_private,
            name: Some("Example".into()),
        }
    }

    #[test]
    fn only_a_private_network_needs_no_answer() {
        let mut networks = Networks::new().unwrap();
        let (home, cafe) = (network("home", true), network("cafe", false));
        assert_eq!(networks.approval(&home), Approval::Approved);
        assert_eq!(networks.approval(&cafe), Approval::Unanswered);

        networks.answer(&networks.id(&cafe), true);
        networks.answer(&networks.id(&home), false);
        assert_eq!(networks.approval(&cafe), Approval::Approved);
        assert_eq!(networks.approval(&home), Approval::Refused);

        // They can change their mind, and there is still one answer.
        networks.answer(&networks.id(&cafe), false);
        assert_eq!(networks.approval(&cafe), Approval::Refused);
        assert_eq!(networks.answers.len(), 2);
    }

    #[test]
    fn what_is_written_does_not_say_which_network_it_is() {
        let (mut here, mut there) = (Networks::new().unwrap(), Networks::new().unwrap());
        let cafe = network("00-00-5e-00-53-01", false);
        assert_ne!(here.id(&cafe), there.id(&cafe));
        here.answer(&here.id(&cafe), true);
        there.answer(&there.id(&cafe), true);
        let text = serde_json::to_string(&here).unwrap();
        for said in ["00-00-5e", "Example", &HEXLOWER.encode(&cafe.mark)] {
            assert!(!text.contains(said), "{said}");
        }
        assert!(!format!("{here:?} {cafe:?}").contains("Example"));
        let read: Networks = serde_json::from_str(&text).unwrap();
        assert_eq!(read.approval(&cafe), Approval::Approved);
    }
}
