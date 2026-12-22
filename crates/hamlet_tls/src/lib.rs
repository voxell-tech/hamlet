//! The TLS of the link between a server and the devices and hosts
//! that reach it (S36): TLS 1.3 only, on ring, with a certificate the
//! server makes for itself. A client trusts no authority and no
//! address: it trusts the hash of the server's public key, its
//! [`Pin`], which an invitation carries, and still checks the
//! handshake's signature.

mod device;
mod identity;
mod pin;
mod verifier;

use std::sync::Arc;

use anyhow::Result;
pub use device::{DeviceKey, DeviceKeyError, PublicKey, Signature};
pub use identity::Identity;
pub use pin::{Pin, PinError};
use rustls::crypto::CryptoProvider;
use rustls::pki_types::ServerName;
use rustls::{ClientConfig, ServerConfig};
pub use tokio_rustls::{TlsAcceptor, TlsConnector, client, server};

/// The name a client asks for. The certificate is never checked by
/// name, since a server has no name a client could hold it to; this
/// is only the name the handshake needs.
const SERVER_NAME: &str = "hamlet";

/// The name a client gives a server in its handshake.
pub fn server_name() -> ServerName<'static> {
    ServerName::try_from(SERVER_NAME).expect("a valid name")
}

/// The one provider the link uses: ring, never aws-lc-rs, which
/// builds C.
fn provider() -> Arc<CryptoProvider> {
    Arc::new(rustls::crypto::ring::default_provider())
}

/// What a server answers a client's handshake with: `identity`'s
/// certificate, on TLS 1.3 alone.
pub fn server_config(
    identity: &Identity,
) -> Result<Arc<ServerConfig>> {
    let config = ServerConfig::builder_with_provider(provider())
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .with_no_client_auth()
        .with_single_cert(
            vec![identity.certificate()],
            identity.private_key(),
        )?;
    Ok(Arc::new(config))
}

/// What a client trusts a server by: any of `pins`, on TLS 1.3
/// alone. With no pin it trusts none.
pub fn client_config(pins: &[Pin]) -> Result<Arc<ClientConfig>> {
    let provider = provider();
    let verifier = verifier::Pinned::new(
        pins.to_vec(),
        provider.signature_verification_algorithms,
    );
    let config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13])?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(verifier))
        .with_no_client_auth();
    Ok(Arc::new(config))
}

/// What takes a client's TCP connection into TLS: `identity`'s
/// certificate, on TLS 1.3 alone.
pub fn acceptor(identity: &Identity) -> Result<TlsAcceptor> {
    Ok(TlsAcceptor::from(server_config(identity)?))
}

/// What takes a TCP connection to a server into TLS, trusting the
/// server whose key one of `pins` names. The handshake is asked for
/// [`server_name`].
pub fn connector(pins: &[Pin]) -> Result<TlsConnector> {
    Ok(TlsConnector::from(client_config(pins)?))
}

#[cfg(test)]
mod tests;
