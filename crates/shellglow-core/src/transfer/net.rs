// SPDX-License-Identifier: GPL-3.0-only
//! How the file and screen protocols reach a server: an injected dialler, and TLS that verifies.

use crate::fs::BoxFuture;
pub(crate) use crate::tools::hex;
use crate::{Error, Result};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use tokio_rustls::rustls::crypto::{CryptoProvider, ring};
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use tokio_rustls::rustls::{self, ClientConfig, DigitallySignedStruct, SignatureScheme};

/// Any two-way byte stream: a socket, a TLS session, or a channel through an SSH tunnel.
pub trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}
pub type BoxStream = Box<dyn Stream>;

/// Opens a connection to a host and port. Replace it to go through a proxy or jump host.
pub type Dial = Arc<dyn Fn(String, u16) -> BoxFuture<'static, Result<BoxStream>> + Send + Sync>;

/// Connects straight to the server over TCP.
pub fn direct_dial() -> Dial {
    Arc::new(|host, port| {
        Box::pin(async move {
            let socket = tokio::net::TcpStream::connect((host.as_str(), port))
                .await
                .map_err(|e| Error::Connect(format!("{host}:{port}: {e}")))?;
            let _ = socket.set_nodelay(true);
            Ok(Box::new(socket) as BoxStream)
        })
    })
}

/// Fails with a clear message when `future` takes longer than `limit`.
pub(crate) async fn in_time<T>(
    limit: Duration,
    what: &str,
    future: impl Future<Output = Result<T>>,
) -> Result<T> {
    tokio::time::timeout(limit, future)
        .await
        .unwrap_or_else(|_| Err(Error::Connect(format!("{what} took too long"))))
}

/// Seconds since 1970, from the injected clock.
pub type Clock = Arc<dyn Fn() -> i64 + Send + Sync>;

pub fn system_clock() -> Clock {
    Arc::new(|| {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
    })
}

/// A certificate that did not pass verification, for the person to look at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UntrustedCertificate {
    pub host: String,
    /// SHA-256 of the certificate, as lowercase hex.
    pub fingerprint: String,
    /// Why it was not trusted.
    pub reason: String,
    pub der: Vec<u8>,
}

/// Decides whether a certificate that failed verification is trusted anyway. Called from inside the
/// TLS handshake, so it answers from saved decisions instead of waiting for a person.
pub type TrustCertificate = Arc<dyn Fn(&UntrustedCertificate) -> bool + Send + Sync>;

/// What a server showed while TLS started.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShownByServer {
    /// Its own certificate, as DER.
    pub certificate: Vec<u8>,
    /// The version that was agreed, as people write it ("TLS 1.3").
    pub protocol: String,
}

/// TLS settings. Certificates are always verified by the operating system's rules.
#[derive(Clone)]
pub struct Tls {
    config: Arc<ClientConfig>,
}

impl Tls {
    /// Verifies against the system's trusted authorities; `trust` may accept what that rejects.
    pub fn new(trust: Option<TrustCertificate>) -> Result<Self> {
        let provider = Arc::new(ring::default_provider());
        let inner = rustls_platform_verifier::Verifier::new(provider).map_err(tls_setup)?;
        Self::with_verifier(Arc::new(inner), trust)
    }

    /// Uses another verifier than the system's.
    pub fn with_verifier(
        inner: Arc<dyn ServerCertVerifier>,
        trust: Option<TrustCertificate>,
    ) -> Result<Self> {
        let provider: Arc<CryptoProvider> = Arc::new(ring::default_provider());
        let config = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(tls_setup)?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Verifier { inner, trust }))
            .with_no_client_auth();
        Ok(Self { config: Arc::new(config) })
    }

    /// Wraps a stream in TLS, checking that the server is `host`.
    pub async fn connect(&self, host: &str, stream: BoxStream) -> Result<BoxStream> {
        Ok(self.connect_shown(host, stream).await?.0)
    }

    /// As [`Self::connect`], and says what the server showed: for protocols that tie something to the
    /// certificate (RDP's sign-in) or show it to the person.
    pub async fn connect_shown(&self, host: &str, stream: BoxStream) -> Result<(BoxStream, ShownByServer)> {
        let name = ServerName::try_from(host.to_string())
            .map_err(|_| Error::Invalid(format!("{host} is not a valid server name")))?;
        match TlsConnector::from(self.config.clone()).connect(name, stream).await {
            Ok(s) => {
                let session = s.get_ref().1;
                let shown = ShownByServer {
                    certificate: session
                        .peer_certificates()
                        .and_then(<[_]>::first)
                        .map(|c| c.as_ref().to_vec())
                        .unwrap_or_default(),
                    protocol: match session.protocol_version() {
                        Some(rustls::ProtocolVersion::TLSv1_3) => "TLS 1.3".into(),
                        Some(rustls::ProtocolVersion::TLSv1_2) => "TLS 1.2".into(),
                        _ => "TLS".into(),
                    },
                };
                Ok((Box::new(s), shown))
            }
            Err(e) => {
                let untrusted = e
                    .get_ref()
                    .and_then(|e| e.downcast_ref::<rustls::Error>())
                    .is_some_and(|e| matches!(e, rustls::Error::InvalidCertificate(_)));
                Err(if untrusted {
                    Error::HostKey(format!("{host}: {e}"))
                } else {
                    Error::Connect(format!("{host}: TLS: {e}"))
                })
            }
        }
    }
}

fn tls_setup(e: rustls::Error) -> Error {
    Error::Connect(format!("TLS could not start: {e}"))
}

struct Verifier {
    inner: Arc<dyn ServerCertVerifier>,
    trust: Option<TrustCertificate>,
}

impl std::fmt::Debug for Verifier {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Verifier")
    }
}

impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        cert: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        name: &ServerName<'_>,
        ocsp: &[u8],
        now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let Err(error) = self.inner.verify_server_cert(cert, intermediates, name, ocsp, now) else {
            return Ok(ServerCertVerified::assertion());
        };
        let trusted = matches!(error, rustls::Error::InvalidCertificate(_))
            && self.trust.as_ref().is_some_and(|trust| {
                trust(&UntrustedCertificate {
                    host: name.to_str().into_owned(),
                    fingerprint: hex(&Sha256::digest(cert.as_ref())),
                    reason: error.to_string(),
                    der: cert.as_ref().to_vec(),
                })
            });
        if trusted { Ok(ServerCertVerified::assertion()) } else { Err(error) }
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}
