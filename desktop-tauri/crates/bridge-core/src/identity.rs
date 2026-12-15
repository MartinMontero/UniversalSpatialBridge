//! The desktop's TLS identity: a self-signed certificate whose SHA-256 fingerprint the
//! phone pins at pairing time. Created once and kept in the config folder.

use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::Error;

const CERT_FILE: &str = "desktop-cert.der";
const KEY_FILE: &str = "desktop-key.der";

#[derive(Clone)]
pub struct Identity {
    pub cert_der: Vec<u8>,
    /// PKCS#8 private key bytes.
    pub key_der: Vec<u8>,
    /// SHA-256 of `cert_der`, 64 lowercase hex characters.
    pub fingerprint: String,
}

impl std::fmt::Debug for Identity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Identity")
            .field("fingerprint", &self.fingerprint)
            .finish_non_exhaustive()
    }
}

pub fn fingerprint(cert_der: &[u8]) -> String {
    hex::encode(Sha256::digest(cert_der))
}

impl Identity {
    /// Loads the identity from `dir`, creating and saving a new one if none exists.
    pub fn load_or_create(dir: &Path) -> Result<Self, Error> {
        let cert_path = dir.join(CERT_FILE);
        let key_path = dir.join(KEY_FILE);
        if cert_path.exists() && key_path.exists() {
            let cert_der = fs::read(&cert_path)?;
            let key_der = fs::read(&key_path)?;
            let fingerprint = fingerprint(&cert_der);
            return Ok(Self {
                cert_der,
                key_der,
                fingerprint,
            });
        }

        fs::create_dir_all(dir)?;
        let certified = rcgen::generate_simple_self_signed(vec!["usbridge.local".to_string()])
            .map_err(|e| Error::Tls(e.to_string()))?;
        let cert_der = certified.cert.der().to_vec();
        let key_der = certified.signing_key.serialize_der();
        crate::store::write_private(&key_path, &key_der)?;
        fs::write(&cert_path, &cert_der)?;
        let fingerprint = fingerprint(&cert_der);
        Ok(Self {
            cert_der,
            key_der,
            fingerprint,
        })
    }

    pub fn server_config(&self) -> Result<rustls::ServerConfig, Error> {
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
        let provider = std::sync::Arc::new(rustls::crypto::aws_lc_rs::default_provider());
        let mut config = rustls::ServerConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| Error::Tls(e.to_string()))?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(self.cert_der.clone())],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(self.key_der.clone())),
            )
            .map_err(|e| Error::Tls(e.to_string()))?;
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        Ok(config)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_persists_across_loads() {
        let dir = tempfile::tempdir().unwrap();
        let a = Identity::load_or_create(dir.path()).unwrap();
        let b = Identity::load_or_create(dir.path()).unwrap();
        assert_eq!(a.fingerprint, b.fingerprint);
        assert_eq!(a.fingerprint.len(), 64);
        a.server_config().unwrap();
    }
}
