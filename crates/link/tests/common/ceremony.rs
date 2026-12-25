//! The phone's side of pairing, written again from `docs/phone-link.md`, 4.2: nothing here comes
//! from the crate, or the computer would be tested against itself.

use aws_lc_rs::{
    digest::{SHA256, digest},
    hmac,
    rand::fill,
};
use data_encoding::{BASE32_NOPAD, BASE64URL_NOPAD, HEXLOWER};
use hyper::StatusCode;
use pt_link::Pin;
use serde_json::{Value, json};

use super::phone::{Failure, Key, Session};

fn mac(key: &[u8], parts: &[&[u8]]) -> Vec<u8> {
    let key = hmac::Key::new(hmac::HMAC_SHA256, key);
    hmac::sign(&key, &parts.concat()).as_ref().to_vec()
}

fn hkdf(secret: &[u8], info: &[u8]) -> Vec<u8> {
    mac(&mac(&[0; 32], &[secret]), &[info, &[1]])
}

pub fn seal(nonce: &[u8]) -> Vec<u8> {
    let sealed = [b"pt2/pair/nonce", nonce].concat();
    digest(&SHA256, &sealed).as_ref().to_vec()
}

pub fn random<const N: usize>() -> [u8; N] {
    let mut bytes = [0; N];
    fill(&mut bytes).unwrap();
    bytes
}

pub fn encode(bytes: &[u8]) -> String {
    BASE64URL_NOPAD.encode(bytes)
}

pub fn decode(text: &Value) -> Vec<u8> {
    BASE64URL_NOPAD
        .decode(text.as_str().unwrap().as_bytes())
        .unwrap()
}

/// What the phone reads from the screen.
#[derive(Clone)]
pub struct Code {
    pub secret: Vec<u8>,
    /// Nothing in the typed one.
    pub computer: Option<Pin>,
}

impl Code {
    pub fn scan(qr: &str) -> Self {
        let content = qr.strip_prefix("PT2:").unwrap();
        let content = BASE32_NOPAD.decode(content.as_bytes()).unwrap();
        assert_eq!((content.len(), content[0]), (43, 1));
        let pin = HEXLOWER.encode(&content[11..]);
        Self {
            secret: content[1..11].to_vec(),
            computer: Some(serde_json::from_value(pin.into()).unwrap()),
        }
    }

    pub fn typed(text: &str) -> Self {
        let text = text.replace('-', "");
        Self {
            secret: BASE32_NOPAD.decode(text.as_bytes()).unwrap(),
            computer: None,
        }
    }

    pub fn probe_key(&self) -> Vec<u8> {
        hkdf(&self.secret, b"pt2/pair/probe")
    }

    fn sign(&self, what: &[u8], transcript: &[u8], nonce: &[u8]) -> Vec<u8> {
        let key = hkdf(&self.secret, b"pt2/pair/proof");
        mac(&key, &[what, transcript, nonce])
    }

    pub fn computer_proof(&self, transcript: &[u8]) -> Vec<u8> {
        self.sign(b"c", transcript, &[])
    }

    pub fn phone_proof(&self, transcript: &[u8], nonce: &[u8]) -> Vec<u8> {
        self.sign(b"p", transcript, nonce)
    }

    pub fn digits(&self, transcript: &[u8], nonce: &[u8]) -> String {
        let hash = self.sign(b"n", transcript, nonce);
        let number = hash[..4]
            .iter()
            .fold(0_u32, |number, byte| (number << 8) | u32::from(*byte));
        format!("{:06}", number % 1_000_000)
    }
}

pub fn transcript(computer: &Pin, phone: &Pin, seal: &[u8], nonce: &[u8]) -> Vec<u8> {
    let (computer, phone) = (computer.as_bytes(), phone.as_bytes());
    [b"pt2-pair\x01", &computer[..], &phone[..], seal, nonce].concat()
}

/// A connection that has started, with the digits that the phone shows.
pub struct Started {
    pub session: Session,
    pub code: Code,
    pub nonce: [u8; 16],
    pub transcript: Vec<u8>,
    pub digits: String,
    /// Whether the computer showed that it knows the code. If not, a phone closes.
    pub is_genuine: bool,
}

/// The stable code of an answer that is not a success.
pub fn refusal((status, body): (StatusCode, Value)) -> Result<Value, String> {
    if status == StatusCode::OK {
        return Ok(body);
    }
    assert_eq!(body.as_object().unwrap().len(), 2, "{body}");
    assert!(body["detail"].is_string());
    Err(format!(
        "{} {}",
        status.as_u16(),
        body["code"].as_str().unwrap()
    ))
}

impl Started {
    pub async fn new(mut session: Session, key: &Key, code: &Code) -> Result<Self, String> {
        let nonce: [u8; 16] = random();
        let seal = seal(&nonce);
        let start = json!({"protocol": 2, "seal": encode(&seal)});
        let answer = session.post("/api/phone/pair/start", &start).await.unwrap();
        let answer = refusal(answer)?;
        let theirs = decode(&answer["nonce"]);
        assert_eq!(theirs.len(), 16);
        let transcript = transcript(&session.computer, &key.pin, &seal, &theirs);
        Ok(Self {
            is_genuine: decode(&answer["proof"]) == code.computer_proof(&transcript),
            digits: code.digits(&transcript, &nonce),
            code: code.clone(),
            session,
            nonce,
            transcript,
        })
    }

    pub fn finish(&self, name: &str) -> Value {
        json!({
            "nonce": encode(&self.nonce),
            "proof": encode(&self.code.phone_proof(&self.transcript, &self.nonce)),
            "name": name,
        })
    }

    pub async fn send(&mut self, finish: &Value) -> Result<Result<Value, String>, Failure> {
        let answer = self.session.post("/api/phone/pair/finish", finish).await?;
        Ok(refusal(answer))
    }
}
