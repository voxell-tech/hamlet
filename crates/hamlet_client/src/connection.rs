//! The server's address and the window's WebSocket connection.
//!
//! Frames are applied in `PreUpdate`, so every system of the update,
//! the realm's and the panels', sees a frame in the update it arrives
//! in. Requests leave in `Last`, so one queued anywhere in the update
//! leaves in that update.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::path::PathBuf;
use std::sync::Arc;
use std::task::Poll;
use std::time::{Duration, Instant};

use bevy_app::{App, Last, PreUpdate};
use bevy_ecs::prelude::*;
use futures::{SinkExt, StreamExt};
use hamlet_protocol::client as protocol;
use hamlet_protocol::client::discovery::ServerAddress;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;
use tokio_tungstenite::tungstenite::protocol::frame::coding;
use tokio_tungstenite::tungstenite::{Error, Message};

use crate::Tokio;
use crate::link::{
    Credential, InvalidAddress, Socket, Target, dial_all,
    validate_all,
};
use crate::messages::Reconnected;
use crate::outbox::Outbox;

/// The window's connection, its incoming frames and its requests.
pub fn plugin(app: &mut App) {
    app.init_resource::<Connection>()
        .init_resource::<Retry>()
        .init_resource::<Heartbeat>()
        .init_resource::<Discovery>()
        .add_systems(
            PreUpdate,
            (
                discover.run_if(is_searching),
                open.run_if(can_open),
                receive
                    .run_if(has_incoming)
                    .in_set(ClientSystems::Receive),
            )
                .chain(),
        )
        .add_systems(
            Last,
            send.run_if(has_requests).in_set(ClientSystems::Send),
        );
    if let Some(Server(server)) = app.world().get_resource::<Server>()
    {
        let words = format!("Connecting to {}...", server.url);
        app.insert_resource(Connection {
            state: Contact::Connecting,
            words,
        });
    }
}

/// The connection's systems.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClientSystems {
    /// Applies the frames the connection delivered.
    Receive,
    /// Sends the outbox.
    Send,
}

/// The call that wakes the window's event loop after the connect task
/// delivers it a frame or a change of the connection.
#[derive(Resource, Clone)]
pub struct Wake(
    // Shared with the tasks that wake the window, a callable of a
    // type this crate cannot name, a closure over the window's event
    // loop.
    Arc<dyn Fn() + Send + Sync>,
);

impl Wake {
    /// A wake that makes the given call.
    pub fn new(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self(Arc::new(wake))
    }

    /// Wakes the window.
    pub(crate) fn call(&self) {
        (self.0)();
    }
}

/// The chosen server.
#[derive(Resource, Clone, Debug)]
pub struct Server(pub ServerAddress);

/// A server reached by the addresses of an invitation, in place of
/// the local one: this device pairs with it, or holds its token.
#[derive(Resource, Clone, Debug)]
pub struct Remote(pub Target);

/// What the window connects to: the remote server, else the chosen
/// one.
fn target_of(world: &World) -> Option<Target> {
    if let Some(remote) = world.get_resource::<Remote>() {
        return Some(remote.0.clone());
    }
    world.get_resource::<Server>().map(|server| {
        Target::local(server.0.url.clone(), server.0.token.clone())
    })
}

/// The first reconnect wait and its ceiling.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Retry {
    pub first: Duration,
    pub cap: Duration,
}

impl Default for Retry {
    fn default() -> Self {
        Self {
            first: Duration::from_secs(1),
            cap: Duration::from_secs(10),
        }
    }
}

/// The ping interval and maximum silence from the server.
#[derive(Resource, Clone, Copy, Debug)]
pub struct Heartbeat {
    pub every: Duration,
    pub timeout: Duration,
}

impl Default for Heartbeat {
    fn default() -> Self {
        Self {
            every: Duration::from_secs(15),
            timeout: Duration::from_secs(45),
        }
    }
}

#[derive(Resource)]
struct Bridge {
    incoming: mpsc::UnboundedReceiver<Incoming>,
    outgoing: mpsc::Sender<Vec<protocol::ClientMessage>>,
    task: JoinHandle<()>,
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[expect(
    clippy::large_enum_variant,
    reason = "Protocol frames cross the channel by value."
)]
enum Incoming {
    Connected { again: bool },
    Lost { answered: bool, tried: String },
    Refused(String),
    Invalid(InvalidAddress),
    Frame(protocol::ServerMessage),
}

/// The connect task's end of the incoming channel. It never waits on
/// the window, so a window that falls behind still reads the socket
/// and answers the server's pings.
struct Handoff {
    sender: mpsc::UnboundedSender<Incoming>,
    wake: Option<Wake>,
}

impl Handoff {
    fn send(
        &self,
        incoming: Incoming,
    ) -> Result<(), mpsc::error::SendError<()>> {
        // The error drops the frame: nobody is left to read it.
        self.sender
            .send(incoming)
            .map_err(|_| mpsc::error::SendError(()))?;
        if let Some(wake) = &self.wake {
            wake.call();
        }
        Ok(())
    }
}

#[derive(Resource, Default)]
struct Discovery {
    next: Option<Instant>,
    delay: Duration,
}

fn is_searching(
    local: Option<Res<LocalServer>>,
    server: Option<Res<Server>>,
    remote: Option<Res<Remote>>,
) -> bool {
    local.is_some() && server.is_none() && remote.is_none()
}

/// Connects to the server `target` names instead of the local one,
/// dropping the connection there is.
pub fn connect_to(world: &mut World, target: Target) {
    world.remove_resource::<Bridge>();
    world.insert_resource(Connection {
        state: Contact::Connecting,
        words: format!("Connecting to {}...", target.words()),
    });
    world.insert_resource(crate::devices::PairResult::default());
    world.insert_resource(Remote(target));
}

fn discover(
    local: Res<LocalServer>,
    retry: Res<Retry>,
    mut discovery: ResMut<Discovery>,
    mut commands: Commands,
) {
    let now = Instant::now();
    if discovery.next.is_some_and(|next| now < next) {
        return;
    }
    match ServerAddress::in_home(&local.0) {
        Ok(server) => {
            commands.insert_resource(Connection {
                state: Contact::Connecting,
                words: format!("Connecting to {}...", server.url),
            });
            commands.insert_resource(Server(server));
        }
        Err(error) => {
            commands.insert_resource(Connection {
                state: Contact::Lost,
                words: error.to_string(),
            });
            discovery.delay = if discovery.next.is_none() {
                retry.first
            } else {
                discovery.delay.saturating_mul(2)
            }
            .min(retry.cap);
            discovery.next = Some(now + discovery.delay);
        }
    }
}

fn can_open(
    server: Option<Res<Server>>,
    remote: Option<Res<Remote>>,
    runtime: Option<Res<Tokio>>,
    bridge: Option<Res<Bridge>>,
) -> bool {
    (server.is_some() || remote.is_some())
        && runtime.is_some()
        && bridge.is_none()
}

/// Spawns the connect task, which shares the [`Wake`] if there is
/// one.
fn open(world: &mut World) {
    let (sender, incoming) = mpsc::unbounded_channel();
    let (outgoing, requests) = mpsc::channel(1);
    let frames = Handoff {
        sender,
        wake: world.get_resource::<Wake>().cloned(),
    };
    let target = target_of(world).expect("a server to open");
    let retry = *world.resource::<Retry>();
    let heartbeat = *world.resource::<Heartbeat>();
    let task = world
        .resource::<Tokio>()
        .0
        .spawn(connect(target, frames, requests, retry, heartbeat));
    world.insert_resource(Bridge {
        incoming,
        outgoing,
        task,
    });
}

fn has_incoming(bridge: Option<Res<Bridge>>) -> bool {
    bridge.is_some_and(|bridge| !bridge.incoming.is_empty())
}

fn receive(world: &mut World) {
    world.resource_scope(|world, mut bridge: Mut<Bridge>| {
        while let Ok(incoming) = bridge.incoming.try_recv() {
            match incoming {
                Incoming::Connected { again } => {
                    let url = target_of(world)
                        .map(|target| target.words())
                        .unwrap_or_default();
                    let words = format!("Connected to {url}.");
                    world.insert_resource(Connection {
                        state: Contact::Connected,
                        words,
                    });
                    if again {
                        world.trigger(Reconnected);
                    }
                }
                Incoming::Lost { answered, tried } => {
                    let target = target_of(world);
                    let url = target
                        .as_ref()
                        .map(Target::words)
                        .unwrap_or_default();
                    let plain =
                        target.as_ref().is_some_and(Target::is_plain);
                    let words = if answered {
                        format!(
                            "Lost the server at {url}; trying again."
                        )
                    } else if plain {
                        format!(
                            "No server answered at {url}. Start one \
                             with hamlet server."
                        )
                    } else {
                        format!("No server answered: {tried}.")
                    };
                    world.insert_resource(Connection {
                        state: Contact::Lost,
                        words,
                    });
                }
                Incoming::Refused(text) => {
                    let url = target_of(world)
                        .map(|target| target.words())
                        .unwrap_or_default();
                    let words = format!(
                        "The server at {url} refused this window: \
                         {text}"
                    );
                    world.insert_resource(Connection {
                        state: Contact::Refused,
                        words,
                    });
                }
                Incoming::Invalid(address) => {
                    world.insert_resource(Connection {
                        state: Contact::Lost,
                        words: address.to_string(),
                    });
                }
                Incoming::Frame(message) => {
                    if matches!(
                        message,
                        protocol::ServerMessage::State(_)
                    ) {
                        greeted(world);
                    }
                    crate::receive(world, message);
                }
            }
        }
    });
}

fn has_requests(outbox: Res<Outbox>) -> bool {
    !outbox.is_empty()
}

fn send(
    connection: Res<Connection>,
    bridge: Option<Res<Bridge>>,
    mut outbox: ResMut<Outbox>,
) {
    if connection.state == Contact::Connected
        && let Some(bridge) = bridge
        && let Ok(permit) = bridge.outgoing.try_reserve()
    {
        permit.send(outbox.drain().collect());
    }
}

/// Names the protocol version in the words of a connection the server
/// answered.
fn greeted(world: &mut World) {
    // The server answers only a hello whose version is compatible
    // with its own.
    let url = &world.resource::<Server>().0.url;
    let words = format!(
        "Connected to {url}, which speaks protocol version {}.",
        protocol::VERSION
    );
    let connection = world.resource::<Connection>();
    if connection.state == Contact::Connected
        && connection.words != words
    {
        world.resource_mut::<Connection>().words = words;
    }
}

async fn connect(
    mut target: Target,
    frames: Handoff,
    mut requests: mpsc::Receiver<Vec<protocol::ClientMessage>>,
    retry: Retry,
    heartbeat: Heartbeat,
) {
    if let Err(address) = validate_all(&target) {
        let _ = frames.send(Incoming::Invalid(address));
        return;
    }
    let mut delay = retry.first.min(retry.cap);
    let mut answered = false;
    let mut pending = VecDeque::new();
    let mut reported = false;
    loop {
        let mut tried = String::new();
        match dial_all(&target).await {
            Ok((mut socket, _)) => {
                let first = match &target.credential {
                    Credential::Token(token) => {
                        protocol::ClientMessage::Hello(
                            protocol::Hello {
                                v: protocol::VERSION,
                                token: token.clone(),
                            },
                        )
                    }
                    Credential::Pair { code, name } => {
                        protocol::ClientMessage::Pair(
                            protocol::Pair {
                                code: code.clone(),
                                name: name.clone(),
                                v: protocol::VERSION,
                            },
                        )
                    }
                };
                if socket.send(wire(&first)).await.is_ok() {
                    if frames
                        .send(Incoming::Connected { again: answered })
                        .is_err()
                    {
                        return;
                    }
                    answered = true;
                    delay = retry.first.min(retry.cap);
                    if let Some(text) = exchange(
                        &mut socket,
                        &frames,
                        &mut requests,
                        &mut pending,
                        &mut reported,
                        &mut target.credential,
                        heartbeat,
                    )
                    .await
                    {
                        let _ = frames.send(Incoming::Refused(text));
                        return;
                    }
                }
            }
            Err(reasons) => tried = reasons,
        }
        if frames.send(Incoming::Lost { answered, tried }).is_err() {
            return;
        }
        tokio::time::sleep(delay).await;
        delay = delay.saturating_mul(2).min(retry.cap);
    }
}

fn wire(message: &protocol::ClientMessage) -> Message {
    Message::text(serde_json::to_string(message).unwrap())
}

async fn exchange(
    socket: &mut Socket,
    frames: &Handoff,
    requests: &mut mpsc::Receiver<Vec<protocol::ClientMessage>>,
    pending: &mut VecDeque<protocol::ClientMessage>,
    reported: &mut bool,
    credential: &mut Credential,
    heartbeat: Heartbeat,
) -> Option<String> {
    let mut fault = None;
    let mut writing = None;
    let mut ping = false;
    let now = tokio::time::Instant::now();
    let mut ticks = tokio::time::interval_at(
        now + heartbeat.every,
        heartbeat.every,
    );
    ticks.set_missed_tick_behavior(
        tokio::time::MissedTickBehavior::Delay,
    );
    let deadline = tokio::time::sleep(heartbeat.timeout);
    tokio::pin!(deadline);
    loop {
        let event = tokio::select! {
            _ = &mut deadline => return None,
            _ = ticks.tick() => {
                ping = true;
                continue;
            }
            event = advance(
                socket, pending, &mut writing, &mut ping,
            ) => event,
            batch = requests.recv(), if pending.is_empty() => {
                match batch {
                    Some(batch) => pending.extend(batch),
                    None => return None,
                }
                continue;
            }
        };
        if matches!(event, SocketEvent::Frame(Some(Ok(_)))) {
            deadline.as_mut().reset(
                tokio::time::Instant::now() + heartbeat.timeout,
            );
        }
        match event {
            SocketEvent::Frame(Some(Ok(Message::Text(text)))) => {
                match serde_json::from_str::<protocol::ServerMessage>(
                    &text,
                ) {
                    Ok(message) => {
                        // A pairing is spent: from now on this device
                        // says its token.
                        if let protocol::ServerMessage::Paired(
                            paired,
                        ) = &message
                        {
                            *credential = Credential::Token(
                                paired.token.clone(),
                            );
                        }
                        if let protocol::ServerMessage::Fault(message) =
                            &message
                            && message.to.is_none()
                        {
                            fault = Some(message.text.clone());
                        }
                        if frames
                            .send(Incoming::Frame(message))
                            .is_err()
                        {
                            return None;
                        }
                    }
                    Err(_) if !*reported => {
                        bevy_log::warn!(
                            "The server sent a message that does \
                             not fit the protocol."
                        );
                        *reported = true;
                    }
                    Err(_) => {}
                }
            }
            SocketEvent::Frame(Some(Ok(Message::Close(close)))) => {
                if let Some(text) = close
                    .as_ref()
                    .and_then(|close| closed_for(close.code))
                {
                    return Some(text.into());
                }
                return close
                    .filter(|close| {
                        close.code == coding::CloseCode::Policy
                    })
                    .and(fault);
            }
            SocketEvent::Frame(Some(Err(_)) | None)
            | SocketEvent::Sent(Err(_)) => return None,
            _ => {}
        }
    }
}

/// What a close code of the devices says in words.
fn closed_for(code: coding::CloseCode) -> Option<&'static str> {
    match u16::from(code) {
        4003 => Some(
            "That pairing code is wrong, used or expired. Ask for a \
             new one.",
        ),
        4005 => Some(
            "This device was revoked. Pair it again to reconnect.",
        ),
        _ => None,
    }
}

enum SocketEvent {
    Frame(Option<Result<Message, Error>>),
    Sent(Result<(), Error>),
}

enum Writing {
    Request,
    Ping,
}

async fn advance(
    socket: &mut Socket,
    pending: &mut VecDeque<protocol::ClientMessage>,
    writing: &mut Option<Writing>,
    ping: &mut bool,
) -> SocketEvent {
    // A blocked write must not hide a refusal.
    poll_fn(|cx| {
        if let Poll::Ready(frame) = socket.poll_next_unpin(cx) {
            return Poll::Ready(SocketEvent::Frame(frame));
        }
        if writing.is_none() {
            let message = if *ping {
                Message::Ping(Vec::new().into())
            } else if let Some(message) = pending.front() {
                wire(message)
            } else {
                return Poll::Pending;
            };
            if let Err(error) =
                futures::ready!(socket.poll_ready_unpin(cx))
            {
                return Poll::Ready(SocketEvent::Sent(Err(error)));
            }
            if let Err(error) = socket.start_send_unpin(message) {
                return Poll::Ready(SocketEvent::Sent(Err(error)));
            }
            *writing = Some(if *ping {
                Writing::Ping
            } else {
                Writing::Request
            });
            *ping = false;
        }
        socket.poll_flush_unpin(cx).map(|result| {
            if result.is_ok()
                && matches!(writing, Some(Writing::Request))
            {
                pending.pop_front();
            }
            *writing = None;
            SocketEvent::Sent(result)
        })
    })
    .await
}

/// The window's standing with its server: connecting, connected,
/// lost or refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Contact {
    Connecting,
    Connected,
    Lost,
    Refused,
}

/// The connection state and words shown to the chief.
#[derive(Resource, Clone, Debug)]
pub struct Connection {
    pub state: Contact,
    pub words: String,
}

impl Default for Connection {
    fn default() -> Self {
        Self {
            state: Contact::Lost,
            words: "No server selected. Start one with hamlet \
                    server."
                .into(),
        }
    }
}

/// The local home searched while no server address is available.
#[derive(Resource, Clone, Debug)]
pub struct LocalServer(pub PathBuf);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ClientPlugin;

    #[test]
    fn a_window_started_first_discovers_its_local_server_later() {
        let home = hamlet_testing::Scratch::new("late-server");
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let task = runtime.spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            let mut socket = tokio_tungstenite::accept_async(stream)
                .await
                .unwrap();
            let hello = socket.next().await.unwrap().unwrap();
            assert!(hello.to_text().unwrap().contains("late-token"));
            tokio::time::sleep(Duration::from_secs(1)).await;
        });
        let mut app = App::new();
        app.add_plugins(ClientPlugin { server: None })
            .insert_resource(Tokio(runtime.handle().clone()))
            .insert_resource(LocalServer(home.to_path_buf()))
            .insert_resource(Retry {
                first: Duration::ZERO,
                cap: Duration::ZERO,
            });
        app.update();
        assert!(!app.world().contains_resource::<Server>());
        std::fs::write(
            home.join("server.json"),
            format!(r#"{{"url":"{url}","pid":7,"started":"2026-01-01T00:00:00.000Z"}}"#),
        )
        .unwrap();
        std::fs::write(
            home.join("credentials.json"),
            r#"{"connection":{"token":"late-token"}}"#,
        )
        .unwrap();
        let until = Instant::now() + Duration::from_secs(3);
        while Instant::now() < until
            && app.world().resource::<Connection>().state
                != Contact::Connected
        {
            app.update();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            app.world().resource::<Connection>().state,
            Contact::Connected
        );
        assert_eq!(app.world().resource::<Server>().0.url, url);
        task.abort();
    }

    #[test]
    fn a_pairing_is_said_once_and_the_token_it_gives_after() {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let listener = runtime
            .block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))
            .unwrap();
        let url = format!("ws://{}", listener.local_addr().unwrap());
        let (said, heard) = std::sync::mpsc::channel();
        runtime.spawn(async move {
            for round in 0..2 {
                let (stream, _) = listener.accept().await.unwrap();
                let mut socket =
                    tokio_tungstenite::accept_async(stream)
                        .await
                        .unwrap();
                let first = socket.next().await.unwrap().unwrap();
                said.send(first.into_text().unwrap().to_string())
                    .unwrap();
                if round == 0 {
                    let paired = protocol::ServerMessage::Paired(
                        protocol::Paired {
                            device: protocol::DeviceId(7),
                            level: protocol::DeviceLevel::Chat,
                            name: "Phone".into(),
                            token: "device-token".into(),
                        },
                    );
                    socket
                        .send(Message::text(
                            serde_json::to_string(&paired).unwrap(),
                        ))
                        .await
                        .ok();
                    socket.close(None).await.ok();
                } else {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            }
        });
        let mut app = App::new();
        app.add_plugins(ClientPlugin { server: None })
            .insert_resource(Tokio(runtime.handle().clone()))
            .insert_resource(Remote(Target {
                addresses: vec![url],
                pin: None,
                credential: Credential::Pair {
                    code: "K7M2QX9A".into(),
                    name: "Phone".into(),
                },
            }))
            .insert_resource(Retry {
                first: Duration::ZERO,
                cap: Duration::ZERO,
            });
        let first = {
            app.update();
            heard.recv_timeout(Duration::from_secs(5)).unwrap()
        };
        assert!(first.contains("\"type\":\"pair\""), "{first}");
        assert!(first.contains("K7M2QX9A"));
        let until = Instant::now() + Duration::from_secs(5);
        let second = loop {
            app.update();
            if let Ok(text) =
                heard.recv_timeout(Duration::from_millis(20))
            {
                break text;
            }
            assert!(Instant::now() < until, "no second connection");
        };
        assert!(second.contains("\"type\":\"hello\""), "{second}");
        assert!(second.contains("device-token"), "{second}");
        // The frames of the first connection reach the window.
        for _ in 0..20 {
            app.update();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            app.world()
                .resource::<crate::devices::PairResult>()
                .paired
                .as_ref()
                .map(|(_, name, _)| name.as_str()),
            Some("Phone")
        );
    }

    #[test]
    fn each_frame_handed_over_wakes_the_window_for_one_update_to_apply()
     {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let url = hamlet_testing::realm::serve(
            runtime.handle(),
            vec![protocol::ServerMessage::State(
                hamlet_testing::realm::state(),
            )],
        );
        let (woke, wakes) = std::sync::mpsc::channel();
        let mut app = App::new();
        app.add_plugins(ClientPlugin {
            server: Some(ServerAddress {
                url: url.clone(),
                token: "wake-token".into(),
            }),
        })
        .insert_resource(Tokio(runtime.handle().clone()))
        .insert_resource(Wake::new(move || {
            let _ = woke.send(());
        }));
        app.update();
        // One wake for the connection, one for the state.
        for _ in 0..2 {
            wakes.recv_timeout(Duration::from_secs(5)).unwrap();
        }
        app.update();
        assert_eq!(
            app.world().resource::<Connection>().words,
            format!(
                "Connected to {url}, which speaks protocol version \
                 {}.",
                protocol::VERSION
            )
        );
    }
}
