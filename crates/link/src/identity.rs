//! Who a PC is, and the encrypted connections that prove it.
//!
//! Each PC has a key and a certificate that it signed itself. No authority
//! vouches for them: pairing does. The fingerprint of the certificate is then
//! enough to recognise the PC, whatever its name or address.

use std::{fmt, str::FromStr, sync::Arc};

use rustls::{
    ClientConfig, DigitallySignedStruct, DistinguishedName, ServerConfig, SignatureScheme,
    client::{
        Resumption,
        danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    },
    crypto::{CryptoProvider, aws_lc_rs, verify_tls13_signature},
    pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime},
    server::danger::{ClientCertVerified, ClientCertVerifier},
    version::TLS13,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::net::TcpStream;
use tokio_rustls::{TlsAcceptor, TlsConnector, TlsStream};

use bakingcore::model::SourceId;

/// The name is only there because TLS wants one.
const TLS_NAME: &str = "bakingcore";
const EXPORTER_LABEL: &[u8] = b"EXPORTER-bakingcore-pairing";

/// Recognises a PC: the SHA-256 fingerprint of its certificate.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct PeerId(String);

impl PeerId {
    fn of(certificate: &CertificateDer<'_>) -> Self {
        Self(hex(&Sha256::digest(certificate)))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// How the core and the plugins call the game of this PC.
    pub fn source(&self) -> SourceId {
        SourceId(format!("pc-{}", &self.0[..12]))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the identifier of a PC has 64 hexadecimal digits")]
pub struct InvalidPeerId;

impl FromStr for PeerId {
    type Err = InvalidPeerId;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let valid = |byte: u8| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte);
        if text.len() == 64 && text.bytes().all(valid) {
            Ok(Self(text.into()))
        } else {
            Err(InvalidPeerId)
        }
    }
}

impl TryFrom<String> for PeerId {
    type Error = InvalidPeerId;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

impl From<PeerId> for String {
    fn from(id: PeerId) -> Self {
        id.0
    }
}

impl fmt::Display for PeerId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// What a PC keeps to be recognised. The key must stay on the PC.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct Credentials {
    certificate: String,
    key: String,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum IdentityError {
    #[error("the key of this PC could not be made: {0}")]
    Generate(#[from] rcgen::Error),
    #[error("the key of this PC is damaged")]
    Damaged,
    #[error("the key of this PC cannot be used: {0}")]
    Tls(#[from] rustls::Error),
}

impl Credentials {
    pub(crate) fn generate() -> Result<Self, IdentityError> {
        let made = rcgen::generate_simple_self_signed([TLS_NAME.to_owned()])?;
        Ok(Self {
            certificate: hex(made.cert.der()),
            key: hex(made.signing_key.serialized_der()),
        })
    }
}

pub(crate) struct Identity {
    pub(crate) id: PeerId,
    connector: TlsConnector,
    acceptor: TlsAcceptor,
}

impl Identity {
    pub(crate) fn new(credentials: &Credentials) -> Result<Self, IdentityError> {
        let read = |text: &str| unhex(text).ok_or(IdentityError::Damaged);
        let certificate = CertificateDer::from(read(&credentials.certificate)?);
        let key = PrivatePkcs8KeyDer::from(read(&credentials.key)?);
        let provider = Arc::new(aws_lc_rs::default_provider());
        let anyone = Arc::new(Anyone(Arc::clone(&provider)));

        let mut client = ClientConfig::builder_with_provider(Arc::clone(&provider))
            .with_protocol_versions(&[&TLS13])?
            .dangerous()
            .with_custom_certificate_verifier(Arc::clone(&anyone) as _)
            .with_client_auth_cert(vec![certificate.clone()], key.clone_key().into())?;
        // Every connection has to prove again who is there.
        client.resumption = Resumption::disabled();
        let mut server = ServerConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&TLS13])?
            .with_client_cert_verifier(anyone)
            .with_single_cert(vec![certificate.clone()], key.into())?;
        server.send_tls13_tickets = 0;

        Ok(Self {
            id: PeerId::of(&certificate),
            connector: TlsConnector::from(Arc::new(client)),
            acceptor: TlsAcceptor::from(Arc::new(server)),
        })
    }

    /// Encrypts a connection made to another PC.
    pub(crate) async fn dial(&self, stream: TcpStream) -> std::io::Result<Channel> {
        let name = ServerName::try_from(TLS_NAME).map_err(std::io::Error::other)?;
        let stream = self.connector.connect(name, stream).await?;
        Channel::new(stream.into(), true)
    }

    /// Encrypts a connection made by another PC.
    pub(crate) async fn accept(&self, stream: TcpStream) -> std::io::Result<Channel> {
        let stream = self.acceptor.accept(stream).await?;
        Channel::new(stream.into(), false)
    }
}

/// An encrypted connection. The other side has proved that it holds the key of
/// `peer`, which says nothing about whether that PC is welcome.
pub(crate) struct Channel {
    pub(crate) stream: TlsStream<TcpStream>,
    pub(crate) peer: PeerId,
    /// This PC made the connection.
    pub(crate) dialed: bool,
    /// Known by the two ends of this connection only.
    pub(crate) secret: [u8; 32],
}

impl Channel {
    fn new(stream: TlsStream<TcpStream>, dialed: bool) -> std::io::Result<Self> {
        let certificates = stream.get_ref().1.peer_certificates();
        let peer = certificates
            .and_then(|chain| chain.first())
            .map(PeerId::of)
            .ok_or_else(|| std::io::Error::other("the other PC shows no certificate"))?;
        let secret = match &stream {
            TlsStream::Client(tls) => {
                tls.get_ref()
                    .1
                    .export_keying_material([0; 32], EXPORTER_LABEL, None)
            }
            TlsStream::Server(tls) => {
                tls.get_ref()
                    .1
                    .export_keying_material([0; 32], EXPORTER_LABEL, None)
            }
        }
        .map_err(std::io::Error::other)?;
        Ok(Self {
            stream,
            peer,
            dialed,
            secret,
        })
    }
}

/// Accepts every certificate, as long as the other side holds its key. Whoever
/// uses the [`Channel`] must then check its `peer`.
#[derive(Debug)]
struct Anyone(Arc<CryptoProvider>);

impl Anyone {
    fn verify(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        let algorithms = &self.0.signature_verification_algorithms;
        verify_tls13_signature(message, certificate, signature, algorithms)
    }

    fn schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// Only TLS 1.3 is turned on.
fn no_tls12() -> Result<HandshakeSignatureValid, rustls::Error> {
    Err(rustls::Error::General("TLS 1.2 is not accepted".into()))
}

impl ServerCertVerifier for Anyone {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        no_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

impl ClientCertVerifier for Anyone {
    fn root_hint_subjects(&self) -> &[DistinguishedName] {
        &[]
    }

    fn verify_client_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: UnixTime,
    ) -> Result<ClientCertVerified, rustls::Error> {
        Ok(ClientCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _: &[u8],
        _: &CertificateDer<'_>,
        _: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        no_tls12()
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        self.verify(message, certificate, signature)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.schemes()
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    let digits = text.bytes().map(|byte| (byte as char).to_digit(16));
    let digits: Vec<_> = digits.collect::<Option<_>>()?;
    let (pairs, rest) = digits.as_chunks::<2>();
    let bytes = pairs.iter().map(|[high, low]| (high * 16 + low) as u8);
    rest.is_empty().then(|| bytes.collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    #[test]
    fn reads_what_it_writes() {
        assert_eq!(unhex(&hex(&[0, 9, 255])), Some(vec![0, 9, 255]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
    }

    #[tokio::test]
    async fn each_side_learns_who_the_other_is() {
        let new = || Identity::new(&Credentials::generate().unwrap()).unwrap();
        let (a, b) = (new(), new());
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let (dialed, accepted) = tokio::join!(
            async { a.dial(TcpStream::connect(address).await.unwrap()).await },
            async { b.accept(listener.accept().await.unwrap().0).await },
        );
        let (dialed, accepted) = (dialed.unwrap(), accepted.unwrap());
        assert_eq!((&dialed.peer, &accepted.peer), (&b.id, &a.id));
        assert_ne!(a.id, b.id);
        assert_eq!(dialed.secret, accepted.secret);
        assert!(dialed.dialed && !accepted.dialed);
    }
}
