//! Somebody in the middle, for real: it ends the TLS of the phone and that of the computer, each
//! with a key of its own, and sees and changes everything that goes between them.

use std::{convert::Infallible, sync::Arc};

use http_body_util::{BodyExt as _, Full};
use hyper::{
    Request, Response, StatusCode,
    body::{Bytes, Incoming},
    server::conn::http2,
    service::service_fn,
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use rustls::{
    DigitallySignedStruct, DistinguishedName, Error as TlsError, ServerConfig, SignatureScheme,
    client::danger::HandshakeSignatureValid,
    crypto::aws_lc_rs,
    pki_types::{CertificateDer, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
    version::TLS13,
};
use serde_json::{Value, json};
use tokio::{io::DuplexStream, sync::Mutex, task::JoinHandle};
use tokio_rustls::TlsAcceptor;

use super::{
    ceremony::{Code, decode, encode, transcript},
    phone::{Dial, Key, Session},
};

/// Any phone will do, and what it signs is not looked at.
#[derive(Debug)]
struct AnyPhone;

impl ClientCertVerifier for AnyPhone {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, TlsError> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

struct Middle {
    key: Key,
    phone: Key,
    /// What it photographed, if it did.
    code: Option<Code>,
    computer: Mutex<Session>,
    /// What it needs to remember between the two requests: its transcript with the computer.
    transcript: Mutex<Vec<u8>>,
}

/// Sits between the two, until the phone leaves. An error is a phone that hung up in the handshake,
/// before it said anything.
pub fn sit(
    to_phone: DuplexStream,
    to_computer: DuplexStream,
    phone: Key,
    code: Option<Code>,
) -> JoinHandle<Result<(), std::io::Error>> {
    tokio::spawn(async move {
        let key = Key::new();
        let mut config =
            ServerConfig::builder_with_provider(Arc::new(aws_lc_rs::default_provider()))
                .with_protocol_versions(&[&TLS13])
                .unwrap()
                .with_client_cert_verifier(Arc::new(AnyPhone))
                .with_cert_resolver(Arc::new(key.resolver()));
        config.alpn_protocols = vec![b"h2".to_vec()];
        let stream = TlsAcceptor::from(Arc::new(config)).accept(to_phone).await?;
        let computer = Session::open(to_computer, &Dial::with(&key)).await.unwrap();
        let middle = Arc::new(Middle {
            key,
            phone,
            code,
            computer: Mutex::new(computer),
            transcript: Mutex::default(),
        });
        let service = service_fn(|request| {
            let middle = middle.clone();
            async move { Ok::<_, Infallible>(middle.pass(request).await) }
        });
        let _ = http2::Builder::new(TokioExecutor::new())
            .serve_connection(TokioIo::new(stream), service)
            .await;
        Ok(())
    })
}

impl Middle {
    async fn pass(&self, request: Request<Incoming>) -> Response<Full<Bytes>> {
        let path = request.uri().path().to_owned();
        let body = request.into_body().collect().await.unwrap().to_bytes();
        let mut body: Value = serde_json::from_slice(&body).unwrap();
        let is_start = path.ends_with("start");
        let seal = body["seal"].clone();
        if let (Some(code), false) = (&self.code, is_start) {
            // It opens the seal of the phone as if it were its own, with a proof of its own.
            let nonce = decode(&body["nonce"]);
            let transcript = self.transcript.lock().await;
            body["proof"] = encode(&code.phone_proof(&transcript, &nonce)).into();
        }
        let mut computer = self.computer.lock().await;
        let (status, mut answer) = computer.post(&path, &body).await.unwrap();
        if let (Some(code), true, StatusCode::OK) = (&self.code, is_start, status) {
            let (seal, nonce) = (decode(&seal), decode(&answer["nonce"]));
            // As much the same on both sides as it can be: only the keys differ.
            *self.transcript.lock().await =
                transcript(&computer.computer, &self.key.pin, &seal, &nonce);
            let to_phone = transcript(&self.key.pin, &self.phone.pin, &seal, &nonce);
            answer = json!({
                "nonce": encode(&nonce),
                "proof": encode(&code.computer_proof(&to_phone)),
            });
        }
        let mut response = Response::new(Full::from(answer.to_string()));
        *response.status_mut() = status;
        response
    }
}
