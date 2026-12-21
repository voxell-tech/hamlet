//! The key a device proves itself with (S33): it makes a key pair
//! of its own and keeps the private half, the server keeps the public
//! half, and every connection of the device signs a challenge the
//! server just made.

use std::fmt;
use std::str::FromStr;

use anyhow::{Result, anyhow};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::SystemRandom;
use ring::signature::{
    ED25519, Ed25519KeyPair, KeyPair, UnparsedPublicKey,
};

use crate::Pin;

/// What every proof begins with, so a signature made for it is of no
/// other use.
const CONTEXT: &[u8] = b"hamlet-device-v1";

/// A device's key pair: Ed25519, on ring.
pub struct DeviceKey {
    pair: Ed25519KeyPair,
    pkcs8: Vec<u8>,
}

/// A key or a signature that does not read.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum DeviceKeyError {
    #[error("A public key is 43 characters of URL-safe base64.")]
    PublicKey,
    #[error("A signature is 86 characters of URL-safe base64.")]
    Signature,
    #[error("This is not a key.")]
    Key,
}

/// A device's public key, written as 43 characters of unpadded
/// URL-safe base64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PublicKey([u8; 32]);

/// A signature, written as 86 characters of unpadded URL-safe base64.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Signature([u8; 64]);

impl DeviceKey {
    /// A new key pair.
    pub fn make() -> Result<Self> {
        let pkcs8 =
            Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
                .map_err(|_| anyhow!("cannot make a key"))?;
        Self::from_pkcs8(pkcs8.as_ref()).map_err(Into::into)
    }

    /// The key pair kept as `pkcs8`.
    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Self, DeviceKeyError> {
        let pair = Ed25519KeyPair::from_pkcs8(pkcs8)
            .map_err(|_| DeviceKeyError::Key)?;
        Ok(Self {
            pair,
            pkcs8: pkcs8.to_vec(),
        })
    }

    /// The private half, to keep in a file only its owner reads.
    pub fn pkcs8(&self) -> &[u8] {
        &self.pkcs8
    }

    pub fn public(&self) -> PublicKey {
        let mut key = [0; 32];
        key.copy_from_slice(self.pair.public_key().as_ref());
        PublicKey(key)
    }

    /// Signs the proof for `challenge`, which `device` was given by a
    /// server whose key has `pin` (none on a plain loopback link).
    pub fn prove(
        &self,
        challenge: &[u8; 32],
        device: u64,
        pin: Option<&Pin>,
    ) -> Signature {
        let signed = self.pair.sign(&message(challenge, device, pin));
        let mut signature = [0; 64];
        signature.copy_from_slice(signed.as_ref());
        Signature(signature)
    }
}

impl fmt::Debug for DeviceKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceKey({})", self.public())
    }
}

impl PublicKey {
    /// Whether `signature` is `device`'s proof of `challenge` for a
    /// server of `pin`.
    pub fn verifies(
        &self,
        signature: &Signature,
        challenge: &[u8; 32],
        device: u64,
        pin: Option<&Pin>,
    ) -> bool {
        UnparsedPublicKey::new(&ED25519, self.0)
            .verify(&message(challenge, device, pin), &signature.0)
            .is_ok()
    }
}

/// What a proof signs: the context, the challenge, the device and the
/// key of the server it is given to, so a proof made for one server
/// is of no use to another that relays it.
fn message(
    challenge: &[u8; 32],
    device: u64,
    pin: Option<&Pin>,
) -> Vec<u8> {
    let mut message = Vec::with_capacity(CONTEXT.len() + 32 + 8 + 33);
    message.extend_from_slice(CONTEXT);
    message.extend_from_slice(challenge);
    message.extend_from_slice(&device.to_be_bytes());
    match pin {
        Some(pin) => {
            message.push(1);
            message.extend_from_slice(pin.as_bytes());
        }
        None => message.push(0),
    }
    message
}

macro_rules! text {
    ($name:ident, $len:literal, $error:ident) => {
        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&URL_SAFE_NO_PAD.encode(self.0))
            }
        }

        impl FromStr for $name {
            type Err = DeviceKeyError;

            fn from_str(text: &str) -> Result<Self, DeviceKeyError> {
                let bytes = URL_SAFE_NO_PAD
                    .decode(text)
                    .map_err(|_| DeviceKeyError::$error)?;
                <[u8; $len]>::try_from(bytes.as_slice())
                    .map(Self)
                    .map_err(|_| DeviceKeyError::$error)
            }
        }
    };
}

text!(PublicKey, 32, PublicKey);
text!(Signature, 64, Signature);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proof_verifies_for_its_challenge_device_and_server() {
        let key = DeviceKey::make().unwrap();
        let challenge = [7; 32];
        let pin = Pin::of(b"a server's key");
        let proof = key.prove(&challenge, 3, Some(&pin));
        assert!(key.public().verifies(
            &proof,
            &challenge,
            3,
            Some(&pin)
        ));
        assert!(!key.public().verifies(
            &proof,
            &[8; 32],
            3,
            Some(&pin)
        ));
        assert!(!key.public().verifies(
            &proof,
            &challenge,
            4,
            Some(&pin)
        ));
        assert!(!key.public().verifies(&proof, &challenge, 3, None));
        let other = Pin::of(b"another server's key");
        assert!(!key.public().verifies(
            &proof,
            &challenge,
            3,
            Some(&other)
        ));
    }

    #[test]
    fn another_key_does_not_verify() {
        let key = DeviceKey::make().unwrap();
        let other = DeviceKey::make().unwrap();
        let proof = key.prove(&[1; 32], 1, None);
        assert!(!other.public().verifies(&proof, &[1; 32], 1, None));
    }

    #[test]
    fn a_key_is_kept_and_read_again() {
        let key = DeviceKey::make().unwrap();
        let again = DeviceKey::from_pkcs8(key.pkcs8()).unwrap();
        assert_eq!(key.public(), again.public());
        assert_eq!(
            DeviceKey::from_pkcs8(b"not a key").unwrap_err(),
            DeviceKeyError::Key
        );
    }

    #[test]
    fn keys_and_signatures_read_as_text() {
        let key = DeviceKey::make().unwrap();
        let text = key.public().to_string();
        assert_eq!(text.len(), 43);
        assert_eq!(text.parse::<PublicKey>().unwrap(), key.public());
        let proof = key.prove(&[2; 32], 1, None);
        let text = proof.to_string();
        assert_eq!(text.len(), 86);
        assert_eq!(text.parse::<Signature>().unwrap(), proof);
        assert_eq!(
            "short".parse::<PublicKey>(),
            Err(DeviceKeyError::PublicKey)
        );
        assert_eq!(
            text.parse::<PublicKey>(),
            Err(DeviceKeyError::PublicKey)
        );
    }

    #[test]
    fn a_key_does_not_show_its_private_half() {
        let key = DeviceKey::make().unwrap();
        let shown = format!("{key:?}");
        assert!(shown.contains(&key.public().to_string()));
        assert!(
            !shown.contains(&URL_SAFE_NO_PAD.encode(key.pkcs8()))
        );
    }
}
