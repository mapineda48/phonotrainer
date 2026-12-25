//! The two routes of pairing: what they read, what they answer, and the wait for the person.

use std::{
    mem,
    ops::RangeInclusive,
    sync::{Arc, Mutex},
    time::Duration,
};

use data_encoding::BASE64URL_NOPAD;
use hyper::{Method, Request, StatusCode, body::Incoming};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use tokio::time::timeout;

use super::{PairingEnd, Shared, Stage, Turn, lock};
use crate::{
    answer::{Answer, Refusal, json, read_json},
    devices::DeviceId,
    identity::Pin,
    link::PROTOCOL,
};

const CONFIRM_WITHIN: Duration = Duration::from_secs(60);
const LONGEST_NAME: usize = 60;
/// Of the number that both screens show.
const DIGITS: usize = 6;

impl Shared {
    /// All there is for a phone that nobody knows yet.
    pub(super) async fn answer(
        self: Arc<Self>,
        phone: Pin,
        turn: Arc<Mutex<Turn>>,
        request: Request<Incoming>,
    ) -> Answer {
        let answer = match (request.method(), request.uri().path()) {
            (&Method::POST, "/api/phone/pair/start") => {
                self.answer_start(phone, &turn, request.into_body()).await
            }
            (&Method::POST, "/api/phone/pair/finish") => {
                self.answer_finish(&turn, request.into_body()).await
            }
            _ => Err(Refusal::UnknownRoute),
        };
        answer.unwrap_or_else(Answer::from)
    }

    async fn answer_start(
        &self,
        phone: Pin,
        turn: &Mutex<Turn>,
        body: Incoming,
    ) -> Result<Answer, Refusal> {
        #[derive(Deserialize)]
        struct Start {
            protocol: u32,
            seal: Base64<32>,
        }
        #[derive(Serialize)]
        struct Shown {
            nonce: Base64<16>,
            proof: Base64<32>,
        }
        let start: Start = read_json(body).await?;
        if start.protocol != PROTOCOL {
            return Err(Refusal::InvalidRequest);
        }
        let mut turn = lock(turn);
        if !matches!(*turn, Turn::Fresh) {
            return Err(Refusal::InvalidRequest);
        }
        *turn = Turn::Done;
        let (started, nonce, proof) = self.start(phone, start.seal.0)?;
        *turn = Turn::Started(started);
        let shown = Shown {
            nonce: Base64(nonce),
            proof: Base64(proof),
        };
        Ok(json(StatusCode::OK, &shown))
    }

    async fn answer_finish(&self, turn: &Mutex<Turn>, body: Incoming) -> Result<Answer, Refusal> {
        #[derive(Deserialize)]
        struct Finish {
            nonce: Base64<16>,
            proof: Base64<32>,
            name: String,
        }
        #[derive(Serialize)]
        struct Granted<'a> {
            device_id: &'a DeviceId,
            computer_id: String,
            library_id: String,
            name: String,
            discovery_key: Base64<32>,
        }
        let Finish { nonce, proof, name } = read_json(body).await?;
        let name = clean(&name).ok_or(Refusal::InvalidRequest)?;
        // One proof for each start, right or wrong.
        let Turn::Started(started) = mem::replace(&mut *lock(turn), Turn::Done) else {
            return Err(Refusal::InvalidRequest);
        };
        self.finish(started, nonce.0, proof.0, name)?;

        // From here on this phone is the one the person is asked about. If its connection ends,
        // so does this function, wherever it is.
        let _presence = Presence(self);
        let mut stages = self.stage.subscribe();
        let decided = stages.wait_for(|stage| !matches!(stage, Stage::Asking { .. }));
        let in_time = timeout(CONFIRM_WITHIN, decided).await.is_ok();
        if !in_time {
            self.end(PairingEnd::NotConfirmed);
        }
        // Storing it takes what the credential store takes.
        let stage = stages
            .wait_for(Stage::is_final)
            .await
            .map_err(|_| Refusal::ServerError)?;
        match &*stage {
            Stage::Paired {
                phone,
                discovery_key,
            } => {
                let computer = self.link.computer();
                let granted = Granted {
                    device_id: &phone.device_id,
                    computer_id: self.link.identity.computer_id(),
                    library_id: computer.library_id,
                    name: computer.name,
                    discovery_key: Base64(*discovery_key.expose()),
                };
                Ok(json(StatusCode::OK, &granted))
            }
            Stage::Over(PairingEnd::NotStored) => Err(Refusal::ServerError),
            _ => Err(Refusal::NotConfirmed),
        }
    }
}

/// While the phone waits for the person.
struct Presence<'a>(&'a Shared);

impl Drop for Presence<'_> {
    fn drop(&mut self) {
        self.0.end(PairingEnd::PhoneLeft);
    }
}

/// Bytes as the document writes them in JSON: base64url without padding.
struct Base64<const N: usize>([u8; N]);

impl<const N: usize> Serialize for Base64<N> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&BASE64URL_NOPAD.encode(&self.0))
    }
}

impl<'de, const N: usize> Deserialize<'de> for Base64<N> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        let bytes = BASE64URL_NOPAD.decode(text.as_bytes()).ok();
        let bytes = bytes.and_then(|bytes| bytes.try_into().ok());
        bytes
            .map(Self)
            .ok_or_else(|| D::Error::custom("wrong bytes"))
    }
}

/// The name of a phone goes next to the digits, and whoever chose it already knew them. So it must
/// not be able to move or to hide anything (`android/docs/server-contract.md`, 2.3): no `Cc`, `Cf`,
/// `Zl` nor `Zp`. Nor to pass for the digits: with as many as they are, it loses them all. Nothing if
/// there is no name left, or if it is too long.
fn clean(name: &str) -> Option<String> {
    /// The categories `Cf`, `Zl` and `Zp` of Unicode 15.1.
    const INVISIBLE: [RangeInclusive<char>; 21] = [
        '\u{ad}'..='\u{ad}',
        '\u{600}'..='\u{605}',
        '\u{61c}'..='\u{61c}',
        '\u{6dd}'..='\u{6dd}',
        '\u{70f}'..='\u{70f}',
        '\u{890}'..='\u{891}',
        '\u{8e2}'..='\u{8e2}',
        '\u{180e}'..='\u{180e}',
        '\u{200b}'..='\u{200f}',
        '\u{2028}'..='\u{202e}',
        '\u{2060}'..='\u{2064}',
        '\u{2066}'..='\u{206f}',
        '\u{feff}'..='\u{feff}',
        '\u{fff9}'..='\u{fffb}',
        '\u{110bd}'..='\u{110bd}',
        '\u{110cd}'..='\u{110cd}',
        '\u{13430}'..='\u{1343f}',
        '\u{1bca0}'..='\u{1bca3}',
        '\u{1d173}'..='\u{1d17a}',
        '\u{e0001}'..='\u{e0001}',
        '\u{e0020}'..='\u{e007f}',
    ];
    /// Letters and symbols for Unicode, and nothing for the eye.
    const BLANK: [char; 5] = ['\u{115f}', '\u{1160}', '\u{2800}', '\u{3164}', '\u{ffa0}'];
    let is_seen = |c: &char| {
        !c.is_control() && !BLANK.contains(c) && !INVISIBLE.iter().any(|range| range.contains(c))
    };
    let mut name: String = name.chars().filter(is_seen).collect();
    if name.chars().filter(|c| c.is_numeric()).count() >= DIGITS {
        name.retain(|c| !c.is_numeric());
    }
    let name = name.trim();
    (1..=LONGEST_NAME)
        .contains(&name.chars().count())
        .then(|| name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_cannot_hide_nor_move_anything() {
        for (name, expected) in [
            ("Pixel 9", Some("Pixel 9")),
            ("  Zo\u{eb}'s phone \n", Some("Zo\u{eb}'s phone")),
            ("\u{202e}9 lexiP\u{2069}\u{200b}", Some("9 lexiP")),
            ("one\u{2028}two\u{2029}three\0", Some("onetwothree")),
            ("\u{200b}\u{feff} \t", None),
            ("\u{3164}\u{2800}", None),
            ("Redmi Note 12 (2023)", Some("Redmi Note  ()")),
            ("Galaxy S25 5G", Some("Galaxy S25 5G")),
            ("482 913", None),
            ("Shows 482 913?", Some("Shows  ?")),
            ("", None),
        ] {
            assert_eq!(clean(name).as_deref(), expected, "{name:?}");
        }
        assert_eq!(
            clean(&"\u{65e5}".repeat(60)).map(|name| name.len()),
            Some(180)
        );
        assert_eq!(clean(&"a".repeat(61)), None);
    }

    #[test]
    fn the_invisible_characters_are_as_many_as_in_unicode() {
        // Of `Cf`, according to the `unicodedata` of Python, and five that are blank. The
        // separators count as spaces.
        let removed = (0x80..=0x10_ffff_u32)
            .filter_map(char::from_u32)
            .filter(|c| !c.is_control() && !c.is_whitespace())
            .filter(|c| clean(&format!("a{c}")).as_deref() == Some("a"))
            .count();
        assert_eq!(removed, 170 + 5);
    }
}
