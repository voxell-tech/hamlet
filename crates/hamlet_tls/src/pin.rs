//! The hash of a server's public key.

use std::fmt;
use std::str::FromStr;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use sha2::{Digest, Sha256};

/// The SHA-256 of a server's `SubjectPublicKeyInfo`, which names its
/// key and so survives the certificate being made again. Written as
/// 43 characters of unpadded URL-safe base64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pin([u8; 32]);

/// A pin that does not read.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum PinError {
    #[error("A pin is 43 characters of URL-safe base64.")]
    Unreadable,
}

impl Pin {
    /// The pin of the key whose `SubjectPublicKeyInfo` is `spki`.
    pub fn of(spki: &[u8]) -> Self {
        Self(Sha256::digest(spki).into())
    }

    /// The hash itself.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl fmt::Display for Pin {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&URL_SAFE_NO_PAD.encode(self.0))
    }
}

impl FromStr for Pin {
    type Err = PinError;

    fn from_str(text: &str) -> Result<Self, PinError> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text)
            .map_err(|_| PinError::Unreadable)?;
        let hash = <[u8; 32]>::try_from(bytes.as_slice())
            .map_err(|_| PinError::Unreadable)?;
        Ok(Self(hash))
    }
}
