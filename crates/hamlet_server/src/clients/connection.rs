//! The WebSocket connections: accepting them, carrying each one's
//! frames to the serve loop and back, and closing them with their
//! codes. A message is only text here: what it requests is for the
//! requests to read.

#[cfg(test)]
mod tests;

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use bevy_ecs::component::Component;
use bevy_ecs::entity::Entity;
use futures::{SinkExt, StreamExt};
use hamlet_protocol::client::ServerMessage;
use hamlet_store::ids::DeviceId;
use hamlet_tls::TlsAcceptor;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::{
    Notify, OwnedSemaphorePermit, Semaphore, mpsc, watch,
};
use tokio::task::JoinSet;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{
    CloseFrame, WebSocketConfig,
};
use tokio_tungstenite::tungstenite::{Error, Message};

use super::check::fault;
use super::handlers::ClientEvent;
use crate::app::input::InputSender;
use crate::realm::credentials::Credentials;
use crate::society::devices::Level;

const LARGEST: usize = 1_048_576;
pub(crate) const GRACE: Duration = Duration::from_secs(1);

/// The longest one message may take to write before its client is
/// taken as gone: long enough for a whole state over a slow link.
const WRITING: Duration = Duration::from_secs(30);

/// The bytes of one connection's messages the server holds until it
/// takes them in. The socket is read all the while, so a busy server
/// still answers pings; a client that sends more is closed as too far
/// ahead.
const WAITING: usize = 64 * LARGEST;

/// The fewest bytes a message holds of [`WAITING`], however short:
/// the input it becomes costs the server more than its text.
const LIGHTEST: usize = 1024;

/// The most messages the server holds for one client before it
/// closes the connection as too far behind; the client connects again
/// for a whole state.
const QUEUED: usize = 1024;

/// The code a connection too far behind or ahead is closed with: Try
/// Again Later.
const BEHIND: u16 = 1013;

/// A client's TCP connection, with the acceptor that takes it into
/// TLS when the listener that took it holds one (S36).
pub(crate) struct Incoming {
    pub stream: TcpStream,
    pub tls: Option<TlsAcceptor>,
    /// The pin of the key the TLS link presents: what a device's
    /// proof is bound to (S33).
    pub pin: Option<hamlet_tls::Pin>,
}

/// What a WebSocket is carried on: a TCP stream, or one in TLS.
trait Wire: AsyncRead + AsyncWrite + Unpin + Send {}

impl<T: AsyncRead + AsyncWrite + Unpin + Send> Wire for T {}

/// A connection's event, for the server.
pub(crate) enum Event {
    /// A message, holding its bytes of its connection's [`WAITING`]
    /// until the server takes it in.
    Message(u64, String, OwnedSemaphorePermit),
    Late(u64),
    Gone(u64),
}

pub(crate) enum Out {
    Message(String),
    Close(u16),
}

/// The serve loop's end of one connection: an entity of its own,
/// despawned when the connection goes, which takes what the client
/// held with it.
#[derive(Component)]
pub(crate) struct Connection {
    /// The id the inputs of this connection carry.
    pub(crate) id: u64,
    pub(crate) send: mpsc::Sender<Out>,
    /// Closes the connection when its queue is full.
    behind: Arc<Notify>,
    pub(crate) welcomed: bool,
    pub(crate) refused: bool,
    /// The device this connection is, once it said hello or paired.
    pub(crate) device: Option<DeviceId>,
    /// How far its device may go.
    pub(crate) level: Level,
    /// When its device was last noted seen, in unix milliseconds.
    pub(crate) seen: i64,
    /// The pin of the server key its link is in TLS with, none on
    /// plain loopback.
    pub(crate) pin: Option<hamlet_tls::Pin>,
    /// The challenge a device was asked to sign, good once.
    pub(crate) challenge: Option<Pending>,
}

/// A challenge sent to the device `device`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pending {
    pub device: DeviceId,
    pub bytes: [u8; 32],
}

/// Something a connection is sending in parts, such as an image or a
/// file: an entity of its own, which goes when the connection goes.
#[derive(Component)]
#[relationship(relationship_target = Uploading)]
pub(crate) struct UploadOf(pub Entity);

/// The uploads a connection is sending in parts.
#[derive(Component)]
#[relationship_target(relationship = UploadOf, linked_spawn)]
pub(crate) struct Uploading(Vec<Entity>);

/// Starts carrying `stream` as connection `id`, its task in `tasks`
/// on `sockets`; returns the loop's end of it.
pub(crate) fn accept(
    incoming: Incoming,
    id: u64,
    inputs: InputSender,
    closing: watch::Receiver<bool>,
    tasks: &mut JoinSet<()>,
    sockets: &Handle,
) -> Connection {
    let (mut opened, receive) = open(id);
    opened.pin = incoming.pin;
    tasks.spawn_on(
        connection(
            incoming,
            id,
            inputs,
            receive,
            closing,
            Arc::clone(&opened.behind),
        ),
        sockets,
    );
    opened
}

/// Connection `id`, not yet welcomed, and the receiving end of what
/// it is sent.
pub(crate) fn open(id: u64) -> (Connection, mpsc::Receiver<Out>) {
    let (send, receive) = mpsc::channel(QUEUED);
    let opened = Connection {
        id,
        send,
        behind: Arc::new(Notify::new()),
        welcomed: false,
        refused: false,
        device: None,
        level: Level::View,
        seen: 0,
        pin: None,
        challenge: None,
    };
    (opened, receive)
}

pub(crate) fn send(
    client: &mut Connection,
    credentials: &Credentials,
    message: ServerMessage,
) -> Result<()> {
    if client.refused {
        return Ok(());
    }
    let mut value = serde_json::to_value(message)?;
    credentials.scrub(&mut value);
    if let Err(mpsc::error::TrySendError::Full(_)) =
        client.send.try_send(Out::Message(value.to_string()))
    {
        // A message dropped would leave the client's state behind
        // the server's for good.
        client.refused = true;
        client.behind.notify_one();
    }
    Ok(())
}

pub(crate) fn refuse(
    client: &mut Connection,
    text: &str,
    code: u16,
) -> Result<()> {
    client.refused = true;
    let queued = client
        .send
        .try_send(Out::Message(serde_json::to_string(&fault(
            None, text,
        ))?))
        .is_ok()
        && client.send.try_send(Out::Close(code)).is_ok();
    if !queued {
        client.behind.notify_one();
    }
    Ok(())
}

async fn connection(
    incoming: Incoming,
    id: u64,
    inputs: InputSender,
    mut outgoing: mpsc::Receiver<Out>,
    mut closing: watch::Receiver<bool>,
    behind: Arc<Notify>,
) {
    let _ = talk(
        incoming,
        id,
        &inputs,
        &mut outgoing,
        &mut closing,
        &behind,
    )
    .await;
    let _ = inputs.send(ClientEvent(Event::Gone(id)));
}

/// The cause that woke a connection's task.
enum Woke {
    Out(Out),
    Late,
    Frame(Option<Result<Message, Error>>),
}

/// Carries one connection: its frames to the loop as events, and what
/// the loop sends back, until either side closes.
async fn talk(
    incoming: Incoming,
    id: u64,
    inputs: &InputSender,
    outgoing: &mut mpsc::Receiver<Out>,
    closing: &mut watch::Receiver<bool>,
    behind: &Notify,
) -> Result<()> {
    let waiting = Arc::new(Semaphore::new(WAITING));
    // Sends the server `text` with its place among the waiting
    // messages, or returns the code to close with when there is none.
    let message = |text: String| {
        let weight = text.len().max(LIGHTEST);
        let place = u32::try_from(weight).ok().and_then(|weight| {
            Arc::clone(&waiting).try_acquire_many_owned(weight).ok()
        });
        let Some(place) = place else {
            return Some(BEHIND);
        };
        let event = ClientEvent(Event::Message(id, text, place));
        inputs.send(event).is_err().then_some(1001)
    };
    let config = WebSocketConfig::default()
        .max_message_size(Some(LARGEST))
        .max_frame_size(Some(LARGEST));
    // A client on the network says nothing until its TLS handshake is
    // done; one that never finishes it is let go as one that never
    // says hello.
    let secured = async {
        anyhow::Ok(match incoming.tls {
            Some(acceptor) => {
                Box::new(acceptor.accept(incoming.stream).await?)
                    as Box<dyn Wire>
            }
            None => Box::new(incoming.stream) as Box<dyn Wire>,
        })
    };
    let secured =
        tokio::time::timeout(Duration::from_secs(10), secured);
    let stream = tokio::select! {
        _ = closing.changed() => return Ok(()),
        secured = secured => secured??,
    };
    let handshake = tokio_tungstenite::accept_async_with_config(
        stream,
        Some(config),
    );
    let handshake =
        tokio::time::timeout(Duration::from_secs(10), handshake);
    let mut socket = tokio::select! {
        _ = closing.changed() => return Ok(()),
        accepted = handshake => accepted??,
    };
    let hello = tokio::time::sleep(Duration::from_secs(10));
    tokio::pin!(hello);
    let mut timed = false;
    loop {
        let woke = tokio::select! {
            biased;
            _ = closing.changed() => Woke::Out(Out::Close(1001)),
            () = behind.notified() => Woke::Out(Out::Close(BEHIND)),
            out = outgoing.recv() => {
                Woke::Out(out.unwrap_or(Out::Close(1011)))
            }
            _ = &mut hello, if !timed => Woke::Late,
            frame = socket.next() => Woke::Frame(frame),
        };
        let out = match woke {
            Woke::Out(out) => out,
            Woke::Late => {
                timed = true;
                let _ = inputs.send(ClientEvent(Event::Late(id)));
                continue;
            }
            Woke::Frame(Some(Ok(Message::Text(text)))) => {
                match message(text.to_string()) {
                    Some(code) => Out::Close(code),
                    None => continue,
                }
            }
            Woke::Frame(Some(Ok(Message::Binary(bytes)))) => {
                let text =
                    String::from_utf8_lossy(&bytes).into_owned();
                match message(text) {
                    Some(code) => Out::Close(code),
                    None => continue,
                }
            }
            Woke::Frame(Some(Ok(Message::Close(_))) | None) => {
                let _ = socket.flush().await;
                break;
            }
            Woke::Frame(Some(Ok(_))) => continue,
            Woke::Frame(Some(Err(Error::Capacity(_)))) => {
                let text = format!(
                    "A message is larger than the {LARGEST} bytes \
                     this connection takes."
                );
                let text = serde_json::to_string(&fault(None, text))?;
                let sent = socket.send(Message::Text(text.into()));
                let _ = tokio::time::timeout(GRACE, sent).await;
                Out::Close(1009)
            }
            Woke::Frame(Some(Err(_))) => break,
        };
        let code = match out {
            Out::Message(text) => {
                let sent = tokio::time::timeout(
                    WRITING,
                    socket.send(Message::Text(text.into())),
                );
                // A queue that fills while this write is stuck closes
                // the connection without waiting the write out.
                tokio::select! {
                    biased;
                    () = behind.notified() => BEHIND,
                    written = sent => {
                        written??;
                        continue;
                    }
                }
            }
            Out::Close(code) => code,
        };
        let reason = if code == 1009 {
            "Message too large."
        } else {
            ""
        };
        let frame = CloseFrame {
            code: CloseCode::from(code),
            reason: reason.into(),
        };
        let _ =
            tokio::time::timeout(GRACE, socket.close(Some(frame)))
                .await;
        // Drain bytes already in flight so closing a large frame does
        // not reset TCP before the client reads the fault.
        if code == 1009 {
            use tokio::io::AsyncReadExt;
            let drain = async {
                let mut bytes = [0; 8192];
                while socket
                    .get_mut()
                    .read(&mut bytes)
                    .await
                    .is_ok_and(|n| n > 0)
                {}
            };
            let _ = tokio::time::timeout(GRACE, drain).await;
        } else {
            let _ = tokio::time::timeout(GRACE, socket.next()).await;
        }
        break;
    }
    Ok(())
}
