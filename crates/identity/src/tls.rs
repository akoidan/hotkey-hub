use std::fmt;
use std::sync::Arc;

use anyhow::Result;
use rcgen::CertificateParams;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::server::ParsedCertificate;
use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, Error, SignatureScheme};
use rustls_pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};

use crate::{PrivateKey, PublicKey};

/// Offered in the handshake (ALPN), so that the PC answers with its permanent key and not with the one for browsers.
pub const HUB_PROTOCOL: &[u8] = b"hotkey-hub";

/// Gets the key that the PC has proved to own, and says whether to talk to it.
pub type CheckServer = Arc<dyn Fn(PublicKey) -> bool + Send + Sync>;

/// A server that isn't trusted fails with `UnknownIssuer`.
/// `ring` is marked as deprecated for having no post-quantum keys. The alternative needs a C toolchain with CMake.
#[allow(deprecated)]
pub fn client_config(key: &PrivateKey, check: CheckServer) -> Result<ClientConfig> {
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    // only a wrapper of the key, nobody looks at the name and the dates
    let certificate = CertificateParams::new(vec!["hotkey-hub".to_owned()])?.self_signed(&key.key_pair()?)?;
    let mut config = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(Verifier { provider, check }))
        .with_client_auth_cert(vec![certificate.der().clone()], PrivateKeyDer::Pkcs8(key.pkcs8().into()))?;
    config.alpn_protocols = vec![HUB_PROTOCOL.to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

struct Verifier {
    provider: Arc<CryptoProvider>,
    check: CheckServer,
}

impl fmt::Debug for Verifier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Verifier")
    }
}

/// Names and dates of certificates don't matter, only the key. The signature checks prove that the server owns it.
impl ServerCertVerifier for Verifier {
    fn verify_server_cert(
        &self,
        certificate: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        let key = PublicKey(ParsedCertificate::try_from(certificate)?.subject_public_key_info().to_vec());
        if (self.check)(key) {
            Ok(ServerCertVerified::assertion())
        } else {
            Err(Error::InvalidCertificate(CertificateError::UnknownIssuer))
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, certificate, signature, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        certificate: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, certificate, signature, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}
