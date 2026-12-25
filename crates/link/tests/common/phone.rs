//! The phone: its key, its TLS and its requests. Written from `docs/phone-link.md`, sharing with
//! the computer only the libraries.

use std::{convert::Infallible, io, sync::Arc, time::Duration};

use http_body_util::{BodyExt as _, Full, combinators::UnsyncBoxBody};
use hyper::{
    HeaderMap, Method, Request, Response, StatusCode,
    body::{Bytes, Incoming},
    client::conn::http2::{self, SendRequest},
};
use hyper_util::rt::{TokioExecutor, TokioIo};
use pt_link::Pin;
use rcgen::{
    CertificateParams, DistinguishedName, DnType, KeyPair, KeyUsagePurpose, SerialNumber,
    SignatureAlgorithm, date_time_ymd,
};
use rustls::{
    CertificateError, ClientConfig, DigitallySignedStruct, Error as TlsError, SignatureScheme,
    SupportedProtocolVersion,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{
        SupportedKxGroup,
        aws_lc_rs::{
            self,
            kx_group::{SECP256R1, SECP384R1, X25519},
        },
        verify_tls12_signature, verify_tls13_signature,
    },
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    sign::{CertifiedKey, SingleCertAndKey},
    version::TLS13,
};
use serde_json::Value;
use tokio::{
    io::{AsyncRead, AsyncWrite},
    time::timeout,
};
use tokio_rustls::{TlsConnector, client::TlsStream};

#[derive(Clone, Debug)]
pub struct Key {
    certified: Arc<CertifiedKey>,
    pub pin: Pin,
}

impl Key {
    pub fn new() -> Self {
        Self::of_kind(&rcgen::PKCS_ECDSA_P256_SHA256)
    }

    /// With the certificate that the Keystore of Android 16 makes.
    pub fn of_kind(kind: &'static SignatureAlgorithm) -> Self {
        let pair = KeyPair::generate_for(kind).unwrap();
        let mut params = CertificateParams::default();
        params.distinguished_name = DistinguishedName::new();
        params.distinguished_name.push(DnType::CommonName, "device");
        params.serial_number = Some(SerialNumber::from(1));
        params.not_before = date_time_ymd(1970, 1, 1);
        params.not_after = date_time_ymd(2048, 1, 1);
        params.key_usages = vec![KeyUsagePurpose::DigitalSignature];
        let certificate = params.self_signed(&pair).unwrap().der().clone();
        let key = PrivatePkcs8KeyDer::from(pair.serialize_der()).into();
        let signer = aws_lc_rs::sign::any_supported_type(&key).unwrap();
        Self {
            pin: Pin::of_certificate(&certificate).unwrap(),
            certified: Arc::new(CertifiedKey::new(vec![certificate], signer)),
        }
    }

    pub fn resolver(&self) -> SingleCertAndKey {
        self.certified.clone().into()
    }

    /// The certificate is public: this is who shows somebody else's.
    pub fn posing_as(&self, other: &Self) -> Self {
        let certificate = other.certified.cert.clone();
        let signer = self.certified.key.clone();
        Self {
            certified: Arc::new(CertifiedKey::new(certificate, signer)),
            pin: other.pin,
        }
    }
}

/// What a phone does to start a session. The tests change one thing at a time.
#[derive(Clone)]
pub struct Dial {
    pub key: Option<Key>,
    /// The computer that has to be there. Nothing with the typed code.
    pub computer: Option<Pin>,
    pub version: &'static SupportedProtocolVersion,
    pub protocols: &'static [&'static [u8]],
    pub server_name: &'static str,
    /// Of the first one, and of nothing else that is not post-quantum, it sends a share.
    pub groups: Vec<&'static dyn SupportedKxGroup>,
}

impl Dial {
    pub fn with(key: &Key) -> Self {
        Self {
            key: Some(key.clone()),
            computer: None,
            version: &TLS13,
            protocols: &[b"h2"],
            server_name: "computer.invalid",
            // Those of Android 16.
            groups: vec![X25519, SECP256R1, SECP384R1],
        }
    }

    pub async fn tls<S>(&self, stream: S) -> io::Result<TlsStream<S>>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let mut provider = aws_lc_rs::default_provider();
        provider.kx_groups = self.groups.clone();
        let builder = ClientConfig::builder_with_provider(Arc::new(provider))
            .with_protocol_versions(&[self.version])
            .unwrap()
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(ComputerKey(self.computer)));
        let mut config = match &self.key {
            Some(key) => builder.with_client_cert_resolver(Arc::new(key.resolver())),
            None => builder.with_no_client_auth(),
        };
        config.alpn_protocols = self.protocols.iter().map(|name| name.to_vec()).collect();
        config.enable_early_data = true;
        let name = ServerName::try_from(self.server_name).unwrap();
        TlsConnector::from(Arc::new(config))
            .connect(name, stream)
            .await
    }
}

#[derive(Debug)]
struct ComputerKey(Option<Pin>);

impl ServerCertVerifier for ComputerKey {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, TlsError> {
        match self.0 {
            Some(pin) if Pin::of_certificate(certificate)? != pin => {
                Err(CertificateError::ApplicationVerificationFailure.into())
            }
            _ => Ok(ServerCertVerified::assertion()),
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        let algorithms = aws_lc_rs::default_provider().signature_verification_algorithms;
        verify_tls12_signature(message, certificate, signature, &algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        let algorithms = aws_lc_rs::default_provider().signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, &algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}

pub struct Session {
    /// Of the certificate of this very connection.
    pub computer: Pin,
    requests: SendRequest<Sent>,
}

/// The body of a request, whole or in pieces.
pub type Sent = UnsyncBoxBody<Bytes, Infallible>;

/// An answer that has arrived to its end.
#[derive(Debug)]
pub struct Reply {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: Bytes,
}

impl Reply {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).map(|value| value.to_str().unwrap())
    }

    pub fn json(&self) -> Value {
        assert_eq!(
            self.header("content-type"),
            Some("application/json; charset=utf-8")
        );
        assert_eq!(self.header("cache-control"), Some("no-store"));
        serde_json::from_slice(&self.body).unwrap()
    }

    /// Of a refusal, which always has them, and a sentence.
    pub fn code(&self) -> (u16, String) {
        let content = self.json();
        let detail = content["detail"].as_str().unwrap();
        assert!(detail.ends_with('.'), "{detail}");
        let code = content["code"].as_str().unwrap();
        (self.status.as_u16(), code.to_owned())
    }
}

pub type Failure = Box<dyn std::error::Error + Send + Sync>;

impl Session {
    pub async fn open<S>(stream: S, dial: &Dial) -> Result<Self, Failure>
    where
        S: AsyncRead + AsyncWrite + Send + Unpin + 'static,
    {
        let stream = dial.tls(stream).await?;
        let (_, connection) = stream.get_ref();
        let certificate = &connection.peer_certificates().unwrap()[0];
        let computer = Pin::of_certificate(certificate).unwrap();
        let (requests, connection) =
            http2::handshake(TokioExecutor::new(), TokioIo::new(stream)).await?;
        tokio::spawn(connection);
        Ok(Self { computer, requests })
    }

    pub async fn send(
        &mut self,
        method: Method,
        path: &str,
        body: String,
    ) -> Result<(StatusCode, Value), Failure> {
        self.requests.ready().await?;
        let request = Request::builder()
            .method(method)
            .uri(format!("https://computer.invalid{path}"))
            .body(Full::from(body).boxed_unsync())?;
        let answer = self.requests.send_request(request).await?;
        let status = answer.status();
        let body = answer.into_body().collect().await?.to_bytes();
        let body = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&body)?
        };
        Ok((status, body))
    }

    pub async fn get(&mut self, path: &str) -> Result<(StatusCode, Value), Failure> {
        self.send(Method::GET, path, String::new()).await
    }

    pub async fn post(&mut self, path: &str, body: &Value) -> Result<(StatusCode, Value), Failure> {
        self.send(Method::POST, path, body.to_string()).await
    }

    /// Any request, up to the head of its answer.
    pub async fn start(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: Sent,
    ) -> Result<Response<Incoming>, Failure> {
        self.requests.ready().await?;
        let mut request = Request::builder()
            .method(method)
            .uri(format!("https://computer.invalid{path}"));
        for (name, value) in headers {
            request = request.header(*name, *value);
        }
        Ok(self.requests.send_request(request.body(body)?).await?)
    }

    pub async fn ask(
        &mut self,
        method: &str,
        path: &str,
        headers: &[(&str, &str)],
        body: impl Into<Bytes>,
    ) -> Reply {
        let body = Full::new(body.into()).boxed_unsync();
        let answer = self.start(method, path, headers, body).await.unwrap();
        Reply {
            status: answer.status(),
            headers: answer.headers().clone(),
            body: answer.into_body().collect().await.unwrap().to_bytes(),
        }
    }

    /// Another request on the same connection, while this one waits.
    pub fn another(&self) -> Self {
        Self {
            computer: self.computer,
            requests: self.requests.clone(),
        }
    }

    /// Whether the computer still takes requests on this connection.
    pub async fn is_open(&mut self) -> bool {
        let hello = self.get("/api/phone/hello");
        matches!(timeout(Duration::from_secs(1), hello).await, Ok(Ok(_)))
    }
}
