//! The key and certificate a server makes for itself.

use anyhow::{Context, Result};
use rcgen::{
    CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256, PublicKeyData,
};
use rustls::pki_types::{
    CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer,
};

use crate::Pin;

/// An ECDSA P-256 key and the self-signed certificate that holds its
/// public half, kept as DER.
#[derive(Clone)]
pub struct Identity {
    certificate: Vec<u8>,
    key: Vec<u8>,
}

impl Identity {
    /// Makes a key and a certificate for it. The certificate says no
    /// more than it must: no client reads it for its name or dates.
    pub fn make() -> Result<Self> {
        let key = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)
            .context("cannot make a key")?;
        let params = CertificateParams::new(vec![
            crate::SERVER_NAME.to_owned(),
        ])?;
        let certificate = params
            .self_signed(&key)
            .context("cannot sign a certificate")?;
        Ok(Self {
            certificate: certificate.der().to_vec(),
            key: key.serialize_der(),
        })
    }

    /// The identity a server kept: its certificate and its key, both
    /// DER, the key PKCS #8. Refused when they are not a pair.
    pub fn from_der(
        certificate: Vec<u8>,
        key: Vec<u8>,
    ) -> Result<Self> {
        let found = Self { certificate, key };
        let kept = found.pin()?;
        let pair = KeyPair::try_from(found.key.as_slice())
            .context("the key is not a PKCS #8 key")?;
        anyhow::ensure!(
            Pin::of(&pair.subject_public_key_info()) == kept,
            "the key is not the certificate's"
        );
        Ok(found)
    }

    pub fn certificate_der(&self) -> &[u8] {
        &self.certificate
    }

    pub fn key_der(&self) -> &[u8] {
        &self.key
    }

    pub(crate) fn certificate(&self) -> CertificateDer<'static> {
        CertificateDer::from(self.certificate.clone())
    }

    pub(crate) fn private_key(&self) -> PrivateKeyDer<'static> {
        PrivatePkcs8KeyDer::from(self.key.clone()).into()
    }

    /// The pin of the certificate's public key.
    pub fn pin(&self) -> Result<Pin> {
        crate::verifier::pin_of(&self.certificate())
            .map_err(|error| anyhow::anyhow!("{error}"))
    }
}
