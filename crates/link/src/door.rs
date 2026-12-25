//! The door: TLS 1.3 as `docs/phone-link.md`, 3.2, fixes it. Both sides must agree on all of it.

use std::{fmt, sync::Arc, time::Duration};

use rustls::{
    CertificateError, DigitallySignedStruct, DistinguishedName, Error as TlsError, NamedGroup,
    ServerConfig, SignatureScheme,
    client::danger::HandshakeSignatureValid,
    crypto::{CryptoProvider, aws_lc_rs, verify_tls13_signature},
    pki_types::{CertificateDer, UnixTime},
    server::{
        ClientHello, ResolvesServerCert,
        danger::{ClientCertVerified, ClientCertVerifier},
    },
    sign::CertifiedKey,
    version::TLS13,
};
use tokio::{
    io::{AsyncRead, AsyncWrite},
    sync::Semaphore,
    time::timeout,
};
use tokio_rustls::{TlsAcceptor, server::TlsStream};

use crate::{
    devices::Devices,
    identity::{Identity, Pin},
    session::SessionError,
};

/// It never reaches a resolver, and tells an observer nothing.
const SERVER_NAME: &str = "computer.invalid";
const HTTP2: &[u8] = b"h2";
const HANDSHAKE_LIMIT: Duration = Duration::from_secs(10);
const UNFINISHED_HANDSHAKES: usize = 4;

/// Which keys may enter. The library checks afterwards that the phone holds the key it shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guests {
    /// Those of the list. A removed phone enters too, to be told so.
    Known,
    /// Any key: it is about to be paired, and pairing decides.
    Anyone,
}

pub(crate) struct Door {
    known: TlsAcceptor,
    anyone: TlsAcceptor,
    unfinished: Semaphore,
}

impl Door {
    pub(crate) fn new(identity: &Identity, devices: &Arc<Devices>) -> Result<Self, TlsError> {
        let acceptor = |guests| {
            let config = config(identity, Arc::clone(devices), guests)?;
            Ok::<_, TlsError>(TlsAcceptor::from(Arc::new(config)))
        };
        Ok(Self {
            known: acceptor(Guests::Known)?,
            anyone: acceptor(Guests::Anyone)?,
            unfinished: Semaphore::new(UNFINISHED_HANDSHAKES),
        })
    }

    /// The stream inside TLS, and the key of who is at the other end.
    pub(crate) async fn open<S>(
        &self,
        stream: S,
        guests: Guests,
    ) -> Result<(TlsStream<S>, Pin), SessionError>
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let _place = self
            .unfinished
            .try_acquire()
            .map_err(|_| SessionError::Busy)?;
        let acceptor = match guests {
            Guests::Known => &self.known,
            Guests::Anyone => &self.anyone,
        };
        let stream = timeout(HANDSHAKE_LIMIT, acceptor.accept(stream))
            .await
            .map_err(|_| SessionError::Slow)?
            .map_err(SessionError::Handshake)?;
        let (_, connection) = stream.get_ref();
        // The library refuses other protocols, but not a phone that names none.
        if connection.alpn_protocol() != Some(HTTP2) {
            return Err(SessionError::NotHttp2);
        }
        let certificate = connection
            .peer_certificates()
            .and_then(<[_]>::first)
            .ok_or(SessionError::Stranger)?;
        let pin = Pin::of_certificate(certificate).map_err(|_| SessionError::Stranger)?;
        Ok((stream, pin))
    }
}

/// Without P-384. Android lists it but sends a share for X25519 only, and the library prefers P-384
/// whatever the order here is: it would ask for that share, one more round trip in every session.
fn provider() -> CryptoProvider {
    let mut provider = aws_lc_rs::default_provider();
    provider
        .kx_groups
        .retain(|group| group.name() != NamedGroup::secp384r1);
    provider
}

fn config(
    identity: &Identity,
    devices: Arc<Devices>,
    guests: Guests,
) -> Result<ServerConfig, TlsError> {
    let provider = Arc::new(provider());
    let phones = PhoneKeys {
        guests,
        devices,
        provider: Arc::clone(&provider),
    };
    // The downloads compile TLS 1.2 into the library, so its absence has to be said.
    let mut config = ServerConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&TLS13])?
        .with_client_cert_verifier(Arc::new(phones))
        .with_cert_resolver(Arc::new(ThisComputer(identity.certified())));
    config.alpn_protocols = vec![HTTP2.to_vec()];
    config.max_early_data_size = 0;
    config.send_tls13_tickets = 0;
    Ok(config)
}

#[derive(Debug)]
struct ThisComputer(Arc<CertifiedKey>);

impl ResolvesServerCert for ThisComputer {
    fn resolve(&self, hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
        (hello.server_name() == Some(SERVER_NAME)).then(|| Arc::clone(&self.0))
    }
}

struct PhoneKeys {
    guests: Guests,
    devices: Arc<Devices>,
    provider: Arc<CryptoProvider>,
}

impl fmt::Debug for PhoneKeys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("PhoneKeys").field(&self.guests).finish()
    }
}

/// There are no authorities: the names, the dates and the issuer of a certificate mean nothing.
impl ClientCertVerifier for PhoneKeys {
    fn client_auth_mandatory(&self) -> bool {
        true
    }

    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _now: UnixTime,
    ) -> Result<ClientCertVerified, TlsError> {
        let pin = Pin::of_certificate(certificate)?;
        match self.guests {
            Guests::Anyone => {}
            Guests::Known if self.devices.recognize(&pin).is_some() => {}
            Guests::Known => {
                return Err(CertificateError::ApplicationVerificationFailure.into());
            }
        }
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _certificate: &CertificateDer<'_>,
        _signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        Err(TlsError::General("TLS 1.2 is not spoken here".into()))
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, TlsError> {
        // The library knows more kinds of key than the only one that was offered.
        if signature.scheme != SignatureScheme::ECDSA_NISTP256_SHA256 {
            return Err(CertificateError::BadSignature.into());
        }
        let algorithms = &self.provider.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![SignatureScheme::ECDSA_NISTP256_SHA256]
    }
}
