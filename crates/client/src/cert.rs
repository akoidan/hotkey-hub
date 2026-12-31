use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{Context, Result};
use rustls::client::WebPkiServerVerifier;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};

use rustls::{CertificateError, ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme};
use rustls_pki_types::pem::PemObject;
use rustls_pki_types::{CertificateDer, PrivateKeyDer, ServerName, UnixTime};
use tracing::info;

use crate::color::yellow;

/// Reads key.pem, cert.pem and ca-cert.pem.
pub struct CertService {
    dir: PathBuf,
}

impl CertService {
    pub fn new(dir: PathBuf) -> Self {
        Self { dir }
    }

    /// `ring` is marked as deprecated for having no post-quantum keys. The alternative needs a C toolchain with CMake.
    #[allow(deprecated)]
    pub fn http_agent(&self) -> Result<reqwest::Client> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut roots = RootCertStore::empty();
        for cert in self.certificates("ca-cert.pem")? {
            roots.add(cert).context("Invalid ca-cert.pem")?;
        }
        self.log_ca_cert()?;
        let verifier = CaOnlyVerifier {
            inner: WebPkiServerVerifier::builder_with_provider(Arc::new(roots), provider.clone()).build()?,
        };
        let key_path = self.dir.join("key.pem");
        let key = PrivateKeyDer::from_pem_file(&key_path)
            .with_context(|| format!("Unable to read private key {}", key_path.display()))?;
        let tls = ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()?
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(verifier))
            .with_client_auth_cert(self.certificates("cert.pem")?, key)
            .context("cert.pem and key.pem don't fit together")?;
        Ok(reqwest::Client::builder()
            .tls_backend_preconfigured(tls)
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            // a new connection for every request: the PC closes idle ones at any moment
            .pool_max_idle_per_host(0)
            .build()?)
    }

    /// The same ending is printed by the server, so it's easy to see whether both have the same CA.
    fn log_ca_cert(&self) -> Result<()> {
        let path = self.dir.join("ca-cert.pem");
        let text = std::fs::read_to_string(&path)?;
        let line = text.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("-----END"));
        let line = line.unwrap_or_default();
        let ending = &line[line.len().saturating_sub(4)..];
        info!("CA cert loaded from {} endswith {}", yellow(path.display()), yellow(ending));
        Ok(())
    }

    fn certificates(&self, name: &str) -> Result<Vec<CertificateDer<'static>>> {
        let path = self.dir.join(name);
        CertificateDer::pem_file_iter(&path)
            .and_then(Iterator::collect)
            .with_context(|| format!("Unable to read certificate {}", path.display()))
    }
}

/// Checks that the certificate is signed by our CA, but not the host name: PCs are addressed by IP.
#[derive(Debug)]
struct CaOnlyVerifier {
    inner: Arc<WebPkiServerVerifier>,
}

impl ServerCertVerifier for CaOnlyVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        intermediates: &[CertificateDer<'_>],
        server_name: &ServerName<'_>,
        ocsp_response: &[u8],
        now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        // the host name is checked last, so this error means that everything else is fine
        match self.inner.verify_server_cert(end_entity, intermediates, server_name, ocsp_response, now) {
            Err(Error::InvalidCertificate(
                CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
            )) => Ok(ServerCertVerified::assertion()),
            result => result,
        }
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls12_signature(message, cert, dss)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        self.inner.verify_tls13_signature(message, cert, dss)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.inner.supported_verify_schemes()
    }
}
