//! How the window reaches a server: the addresses of one, tried in
//! order, plain on loopback and in TLS pinned to the server's key
//! elsewhere (S31).

use std::io;
use std::pin::Pin as Pinned;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use hamlet_protocol::client::DeviceId;
use hamlet_tls::{DeviceKey, Pin};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpStream;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

/// The longest one address is given before the next is tried.
pub(crate) const ATTEMPT: Duration = Duration::from_secs(5);

pub(crate) type Socket = WebSocketStream<Stream>;

/// A device's key pair, shared by what holds it. Its private half is
/// never written out but to the file that keeps it.
#[derive(Clone)]
pub struct Key(Arc<DeviceKey>);

impl Key {
    /// A new key pair.
    pub fn make() -> anyhow::Result<Self> {
        Ok(Self(Arc::new(DeviceKey::make()?)))
    }

    /// The key pair `text` keeps, as unpadded URL-safe base64.
    pub fn from_text(text: &str) -> Option<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(text).ok()?;
        let key = DeviceKey::from_pkcs8(&bytes).ok()?;
        Some(Self(Arc::new(key)))
    }

    /// The private half as text, to keep in a file only its owner
    /// reads.
    pub fn to_text(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0.pkcs8())
    }

    pub fn public(&self) -> hamlet_tls::PublicKey {
        self.0.public()
    }

    /// The proof of `challenge` as device `id`, for a server of
    /// `pin`.
    pub fn prove(
        &self,
        challenge: &[u8; 32],
        id: DeviceId,
        pin: Option<&Pin>,
    ) -> hamlet_tls::Signature {
        self.0.prove(challenge, id.0, pin)
    }
}

impl PartialEq for Key {
    fn eq(&self, other: &Self) -> bool {
        self.0.pkcs8() == other.0.pkcs8()
    }
}

impl Eq for Key {}

impl std::fmt::Debug for Key {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str("Key([REDACTED])")
    }
}

/// What the window says to prove who it is.
#[derive(Clone, PartialEq, Eq)]
pub enum Credential {
    /// The token of the local device, sent in `hello`.
    Token(String),
    /// A paired device: it says its id in `hello` and signs the
    /// challenge that answers with `key`.
    Device { id: DeviceId, key: Key },
    /// A pairing code, the name of this device and the key it made
    /// for the server to keep the public half of, sent in `pair`
    /// once, in place of `hello`.
    Pair {
        code: String,
        name: String,
        key: Key,
    },
}

impl std::fmt::Debug for Credential {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        match self {
            Self::Token(_) => f.write_str("Token([REDACTED])"),
            Self::Device { id, .. } => {
                write!(f, "Device {{ id: {id:?}, key: [REDACTED] }}")
            }
            Self::Pair { name, .. } => {
                write!(
                    f,
                    "Pair {{ code: [REDACTED], name: {name:?} }}"
                )
            }
        }
    }
}

/// Where and how to reach one server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    /// Each a `ws://` or `wss://` URL, best first.
    pub addresses: Vec<String>,
    /// The key a `wss://` server must have, as the invitation gave
    /// it.
    pub pin: Option<Pin>,
    pub credential: Credential,
}

impl Target {
    /// The server a local record names: one plain address.
    pub fn local(url: String, token: String) -> Self {
        Self {
            addresses: vec![url],
            pin: None,
            credential: Credential::Token(token),
        }
    }

    /// Whether this is the one plain address of a local server.
    pub(crate) fn is_plain(&self) -> bool {
        self.pin.is_none() && self.addresses.len() == 1
    }

    /// The addresses as words.
    pub(crate) fn words(&self) -> String {
        self.addresses.join(", ")
    }
}

/// An address this window cannot connect to.
#[derive(Debug, thiserror::Error)]
pub(crate) enum InvalidAddress {
    #[error("Not a WebSocket address: {0}. Use ws://host:port.")]
    NotWebSocket(String),
    #[error(
        "Cannot connect to {0}: a wss:// address needs the key of \
         its server, which comes with a pairing link."
    )]
    NoPin(String),
    #[error(
        "Cannot connect to {0}: a ws:// address must be on this \
         machine; use a pairing link for a server on the network."
    )]
    Plain(String),
    #[error("No address to connect to.")]
    None,
}

/// What an address may be: `ws://`, or `wss://` when there is a pin.
pub(crate) fn validate(
    address: &str,
    pinned: bool,
) -> Result<(), InvalidAddress> {
    let invalid = || InvalidAddress::NotWebSocket(address.to_owned());
    let request =
        address.into_client_request().map_err(|_| invalid())?;
    match request.uri().scheme_str() {
        Some("ws") if loopback(request.uri().host()) => Ok(()),
        Some("ws") => Err(InvalidAddress::Plain(address.to_owned())),
        Some("wss") if pinned => Ok(()),
        Some("wss") => Err(InvalidAddress::NoPin(address.to_owned())),
        _ => Err(invalid()),
    }
}

/// Whether `host` is this machine: `localhost`, `127.0.0.0/8` or
/// `::1`. Nothing else may be spoken to in plain.
pub(crate) fn loopback(host: Option<&str>) -> bool {
    let Some(host) = host else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("localhost")
        || host
            .parse::<std::net::IpAddr>()
            .is_ok_and(|ip| ip.is_loopback())
}

/// Checks every address of `target`.
pub(crate) fn validate_all(
    target: &Target,
) -> Result<(), InvalidAddress> {
    if target.addresses.is_empty() {
        return Err(InvalidAddress::None);
    }
    for address in &target.addresses {
        validate(address, target.pin.is_some())?;
    }
    Ok(())
}

/// The stream of a connection: plain, or in TLS.
pub(crate) enum Stream {
    Plain(TcpStream),
    Tls(Box<hamlet_tls::client::TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pinned<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => {
                Pinned::new(stream).poll_read(cx, buf)
            }
            Self::Tls(stream) => {
                Pinned::new(stream).poll_read(cx, buf)
            }
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pinned<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        match self.get_mut() {
            Self::Plain(stream) => {
                Pinned::new(stream).poll_write(cx, buf)
            }
            Self::Tls(stream) => {
                Pinned::new(stream).poll_write(cx, buf)
            }
        }
    }

    fn poll_flush(
        self: Pinned<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => Pinned::new(stream).poll_flush(cx),
            Self::Tls(stream) => Pinned::new(stream).poll_flush(cx),
        }
    }

    fn poll_shutdown(
        self: Pinned<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<io::Result<()>> {
        match self.get_mut() {
            Self::Plain(stream) => {
                Pinned::new(stream).poll_shutdown(cx)
            }
            Self::Tls(stream) => {
                Pinned::new(stream).poll_shutdown(cx)
            }
        }
    }
}

/// The socket to one `address`, or why there is none.
async fn dial(
    address: &str,
    pin: Option<&Pin>,
) -> Result<Socket, String> {
    let request =
        address.into_client_request().map_err(|e| e.to_string())?;
    let secure = request.uri().scheme_str() == Some("wss");
    let host = request
        .uri()
        .host()
        .ok_or_else(|| "it names no host".to_string())?
        .to_owned();
    let port = request.uri().port_u16().unwrap_or(if secure {
        443
    } else {
        80
    });
    // Belt and braces: nothing crosses a network in plain.
    if !secure && !loopback(Some(&host)) {
        return Err("a ws:// address must be on this machine".into());
    }
    let tcp = TcpStream::connect((host.as_str(), port))
        .await
        .map_err(|e| format!("cannot connect: {e}"))?;
    let stream = match (secure, pin) {
        (true, Some(pin)) => {
            let connector = hamlet_tls::connector(&[*pin])
                .map_err(|e| e.to_string())?;
            let tls = connector
                .connect(hamlet_tls::server_name(), tcp)
                .await
                .map_err(trust)?;
            Stream::Tls(Box::new(tls))
        }
        (true, None) => {
            return Err("it needs the key of its server".into());
        }
        (false, _) => Stream::Plain(tcp),
    };
    let (socket, _) =
        tokio_tungstenite::client_async(request, stream)
            .await
            .map_err(|e| format!("not a Hamlet server: {e}"))?;
    Ok(socket)
}

/// Why a TLS handshake failed, plainly when the key was wrong.
fn trust(error: io::Error) -> String {
    if format!("{error:?}").contains("ApplicationVerificationFailure")
    {
        "this is not the server you paired with".into()
    } else {
        format!("TLS failed: {error}")
    }
}

/// The first address of `target` that answers, with its socket, or
/// each address with its reason.
pub(crate) async fn dial_all(
    target: &Target,
) -> Result<(Socket, String), String> {
    let mut reasons = Vec::new();
    for address in &target.addresses {
        let tried = tokio::time::timeout(
            ATTEMPT,
            dial(address, target.pin.as_ref()),
        )
        .await;
        match tried {
            Ok(Ok(socket)) => return Ok((socket, address.clone())),
            Ok(Err(reason)) => {
                reasons.push(format!("{address}: {reason}"));
            }
            Err(_) => reasons.push(format!(
                "{address}: no answer in {} s",
                ATTEMPT.as_secs()
            )),
        }
    }
    Err(reasons.join("; "))
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;
    use hamlet_tls::Identity;
    use tokio::net::TcpListener;

    use super::*;

    /// A TLS server that answers one WebSocket client, and its
    /// address.
    async fn serve_tls(identity: &Identity) -> String {
        let acceptor = hamlet_tls::acceptor(identity).unwrap();
        let listener =
            TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address =
            format!("wss://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            loop {
                let Ok((tcp, _)) = listener.accept().await else {
                    return;
                };
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(tls) = acceptor.accept(tcp).await else {
                        return;
                    };
                    if let Ok(mut socket) =
                        tokio_tungstenite::accept_async(tls).await
                    {
                        let _ = socket.next().await;
                    }
                });
            }
        });
        address
    }

    fn target(addresses: Vec<String>, pin: Option<Pin>) -> Target {
        Target {
            addresses,
            pin,
            credential: Credential::Token("t".into()),
        }
    }

    #[tokio::test]
    async fn a_server_with_the_pinned_key_is_reached_in_tls() {
        let identity = Identity::make().unwrap();
        let address = serve_tls(&identity).await;
        let target = target(
            vec![address.clone()],
            Some(identity.pin().unwrap()),
        );
        let (_, used) = dial_all(&target).await.unwrap();
        assert_eq!(used, address);
    }

    #[tokio::test]
    async fn another_key_is_not_the_server_you_paired_with() {
        let identity = Identity::make().unwrap();
        let other = Identity::make().unwrap();
        let address = serve_tls(&identity).await;
        let target =
            target(vec![address], Some(other.pin().unwrap()));
        let Err(why) = dial_all(&target).await else {
            panic!("a wrong key was trusted");
        };
        assert!(
            why.contains("this is not the server you paired with"),
            "{why}"
        );
    }

    #[tokio::test]
    async fn the_addresses_are_tried_in_order_and_each_failure_is_told()
     {
        let identity = Identity::make().unwrap();
        let live = serve_tls(&identity).await;
        // A port nothing listens on.
        let dead = {
            let listener =
                TcpListener::bind("127.0.0.1:0").await.unwrap();
            format!("wss://{}", listener.local_addr().unwrap())
        };
        let pin = Some(identity.pin().unwrap());
        let (_, used) =
            dial_all(&target(vec![dead.clone(), live.clone()], pin))
                .await
                .unwrap();
        assert_eq!(used, live);
        let Err(why) =
            dial_all(&target(vec![dead.clone()], pin)).await
        else {
            panic!("a dead address answered");
        };
        assert!(
            why.starts_with(&dead) && why.contains("cannot connect")
        );
    }

    #[test]
    fn plain_ws_is_only_for_this_machine() {
        for good in [
            "ws://127.0.0.1:1",
            "ws://127.9.9.9:1",
            "ws://localhost:1",
            "ws://[::1]:1",
        ] {
            assert!(validate(good, false).is_ok(), "{good}");
            assert!(validate(good, true).is_ok(), "{good}");
        }
        for bad in [
            "ws://203.0.113.9:7000",
            "ws://192.168.1.4:1",
            "ws://example.com:1",
            "ws://127.0.0.1.evil.example:1",
        ] {
            assert!(
                matches!(
                    validate(bad, true),
                    Err(InvalidAddress::Plain(_))
                ),
                "{bad}"
            );
        }
    }

    #[tokio::test]
    async fn dial_refuses_a_plain_address_off_this_machine() {
        let Err(why) = dial("ws://203.0.113.9:7000", None).await
        else {
            panic!("a plain remote address was dialled");
        };
        assert!(why.contains("must be on this machine"), "{why}");
    }

    #[test]
    fn wss_needs_a_pin_and_ws_needs_none() {
        assert!(validate("ws://127.0.0.1:1", false).is_ok());
        assert!(validate("wss://10.0.0.2:1", true).is_ok());
        assert!(matches!(
            validate("wss://10.0.0.2:1", false),
            Err(InvalidAddress::NoPin(_))
        ));
        assert!(validate("https://example.com", true).is_err());
    }
}
