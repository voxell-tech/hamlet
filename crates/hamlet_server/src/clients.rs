//! The chiefs' clients: their connections, the state each was sent
//! and the changes after it, the conversations each watches, and the
//! replies owed to them.

pub(crate) mod check;
pub(crate) mod commands;
pub(crate) mod connection;
mod devices;
pub(crate) mod documents;
pub(crate) mod fold;
pub(crate) mod handlers;
mod history;
pub(crate) mod levels;
pub(crate) mod pairing;
pub(crate) mod requests;
pub(crate) mod state;

use std::net::SocketAddr;
use std::time::Instant;

use anyhow::Result;
use bevy_ecs::change_detection::Mut;
use bevy_ecs::component::Component;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::{Message, Messages};
use bevy_ecs::resource::Resource;
use bevy_ecs::system::{Commands, Query, ResMut, SystemParam};
use bevy_log::warn;
use hamlet_protocol::client::{
    self as protocol, ChatRef, RequestId, ServerMessage, Update,
};
use hamlet_store::ids::ConversationId;
use tokio::net::TcpListener;
use tokio::runtime::{Handle, Runtime};
use tokio::sync::watch;
use tokio::task::{AbortHandle, JoinSet};

use self::check::Protocol;
use self::connection::{Connection, Incoming};
use self::handlers::ClientConnected;
use crate::app::input::InputSender;
use crate::realm::credentials::Credentials;
use crate::society::spend::Ledger;

pub(crate) fn plugin(app: &mut bevy_app::App) {
    app.add_message::<OutgoingClientMessage>()
        .init_resource::<Greeting>()
        .add_observer(requests::left)
        .add_plugins((handlers::plugin, commands::plugin));
}

/// A conversation a client watches, as one of its chats: an entity
/// of its own, which goes with the client's connection.
#[derive(Component)]
pub(crate) struct ConversationWatch {
    pub chat: ChatRef,
    pub conversation: ConversationId,
}

/// The connection whose client watches.
#[derive(Component)]
#[relationship(relationship_target = ConversationWatches)]
pub(crate) struct WatchedBy(pub Entity);

/// The conversations a connection's client watches.
#[derive(Component)]
#[relationship_target(relationship = WatchedBy, linked_spawn)]
pub(crate) struct ConversationWatches(Vec<Entity>);

/// A reply owed to a client once an input of a conversation ends: an
/// entity of its own, which goes with the client's connection.
#[derive(Component)]
pub(crate) struct OwedReply {
    pub id: RequestId,
    pub conversation: ConversationId,
    pub request: String,
}

/// The connection a reply is owed to.
#[derive(Component)]
#[relationship(relationship_target = OwedReplies)]
pub(crate) struct OwedReplyTo(pub Entity);

/// The replies owed to a connection's client.
#[derive(Component)]
#[relationship_target(relationship = OwedReplyTo, linked_spawn)]
pub(crate) struct OwedReplies(Vec<Entity>);

/// A client watching a conversation, and the chat it watches it as.
pub(crate) struct ConversationWatcher {
    pub watch: Entity,
    pub client: u64,
    pub chat: ChatRef,
}

/// Something for a client, sent once the input that made it has
/// published the state it leaves.
#[derive(Message)]
pub(crate) enum OutgoingClientMessage {
    Message(u64, Box<ServerMessage>),
    /// A refusal's words and its closing code.
    Refusal(u64, String, u16),
}

/// The connections as the handlers reach them, with what each client
/// watches, the replies owed to it and the messages for it.
#[derive(SystemParam)]
pub(crate) struct Connections<'w, 's> {
    connection_entities:
        Query<'w, 's, (Entity, &'static mut Connection)>,
    watches: Query<
        'w,
        's,
        (Entity, &'static WatchedBy, &'static mut ConversationWatch),
    >,
    owed_replies: Query<
        'w,
        's,
        (Entity, &'static OwedReplyTo, &'static OwedReply),
    >,
    outgoing_messages: ResMut<'w, Messages<OutgoingClientMessage>>,
    /// The clients whose welcome and first state are still queued.
    pub greeting: ResMut<'w, Greeting>,
    commands: Commands<'w, 's>,
}

/// The clients whose welcome and first state are queued, not yet
/// sent: what is broadcast to them waits until those go.
#[derive(Resource, Default)]
pub(crate) struct Greeting(std::collections::BTreeSet<u64>);

impl Greeting {
    pub fn has(&self, client: u64) -> bool {
        self.0.contains(&client)
    }
}

impl Connections<'_, '_> {
    /// The entity of `client`'s connection, while it is there.
    pub fn entity(&self, client: u64) -> Option<Entity> {
        self.connection_entities
            .iter()
            .find(|(_, found)| found.id == client)
            .map(|(entity, _)| entity)
    }

    /// The connection of `client`, while it is there.
    pub fn get_mut(
        &mut self,
        client: u64,
    ) -> Option<Mut<'_, Connection>> {
        self.connection_entities
            .iter_mut()
            .find(|(_, found)| found.id == client)
            .map(|(_, found)| found)
    }

    /// The messages `client`'s queue has room for; none once it is
    /// gone.
    pub fn room(&self, client: u64) -> usize {
        self.connection_entities
            .iter()
            .find(|(_, found)| found.id == client)
            .map_or(0, |(_, found)| found.send.capacity())
    }

    /// The client whose connection is `entity`.
    pub fn client(&self, entity: Entity) -> Option<u64> {
        self.connection_entities
            .get(entity)
            .ok()
            .map(|(_, found)| found.id)
    }

    /// The presence of a client that said hello.
    pub fn is_any_welcomed(&self) -> bool {
        self.connection_entities
            .iter()
            .any(|(_, found)| found.welcomed)
    }

    /// Queues `message` for `client`.
    pub fn send(&mut self, client: u64, message: ServerMessage) {
        self.outgoing_messages.write(OutgoingClientMessage::Message(
            client,
            Box::new(message),
        ));
    }

    /// The devices that have a connection now.
    pub fn online_devices(
        &self,
    ) -> std::collections::BTreeSet<hamlet_store::ids::DeviceId> {
        self.connection_entities
            .iter()
            .filter(|(_, found)| found.welcomed && !found.refused)
            .filter_map(|(_, found)| found.device)
            .collect()
    }

    /// Closes every connection of `device` with `code`.
    pub fn close_device(
        &mut self,
        device: hamlet_store::ids::DeviceId,
        text: &str,
        code: u16,
    ) {
        let clients = self
            .connection_entities
            .iter()
            .filter(|(_, found)| found.device == Some(device))
            .map(|(_, found)| found.id)
            .collect::<Vec<_>>();
        for client in clients {
            self.refuse(client, text, code);
        }
    }

    /// Queues a refusal of `client` in `text`, closing it with
    /// `code`.
    pub fn refuse(&mut self, client: u64, text: &str, code: u16) {
        self.outgoing_messages.write(OutgoingClientMessage::Refusal(
            client,
            text.into(),
            code,
        ));
    }

    /// Drops the messages of an input that failed, whose changes they
    /// told of; its refusals of a client still go.
    pub fn discard(&mut self) {
        let refusals = self
            .outgoing_messages
            .drain()
            .filter(|message| {
                matches!(message, OutgoingClientMessage::Refusal(..))
            })
            .collect::<Vec<_>>();
        self.outgoing_messages.write_batch(refusals);
    }

    /// Notes that `client` is being greeted: its welcome and first
    /// state are queued, and what is broadcast waits until they go,
    /// so a state does not pass them.
    pub fn greet(&mut self, client: u64) {
        self.greeting.0.insert(client);
    }

    /// Sends `message` to every welcomed client now, but for one
    /// that is being greeted: it is queued after its welcome and
    /// first state, so a state published meanwhile does not pass
    /// them.
    pub fn broadcast(
        &mut self,
        credentials: &Credentials,
        message: &ServerMessage,
    ) -> Result<()> {
        let mut held = Vec::new();
        for (_, mut found) in &mut self.connection_entities {
            if !found.welcomed {
                continue;
            }
            if self.greeting.has(found.id) {
                held.push(found.id);
            } else {
                connection::send(
                    &mut found,
                    credentials,
                    message.clone(),
                )?;
            }
        }
        for client in held {
            self.send(client, message.clone());
        }
        Ok(())
    }

    /// Sends what is queued, in order, with every credential taken
    /// out. A message that cannot be sent is logged and dropped.
    pub fn deliver(&mut self, credentials: &Credentials) {
        self.greeting.0.clear();
        let queued =
            self.outgoing_messages.drain().collect::<Vec<_>>();
        for outgoing in queued {
            let (client, sent) = match outgoing {
                OutgoingClientMessage::Message(client, message) => (
                    client,
                    self.get_mut(client).map_or(
                        Ok(()),
                        |mut found| {
                            connection::send(
                                &mut found,
                                credentials,
                                *message,
                            )
                        },
                    ),
                ),
                OutgoingClientMessage::Refusal(
                    client,
                    text,
                    code,
                ) => (
                    client,
                    self.get_mut(client).map_or(
                        Ok(()),
                        |mut found| {
                            connection::refuse(
                                &mut found, &text, code,
                            )
                        },
                    ),
                ),
            };
            if let Err(error) = sent {
                let words =
                    credentials.scrub_text(&format!("{error:#}"));
                warn!("a message to client {client} failed: {words}");
            }
        }
    }

    /// Watches `conversation` as `chat` for `client`, in place of
    /// what it watched as that chat.
    pub fn watch(
        &mut self,
        client: u64,
        chat: ChatRef,
        conversation: ConversationId,
    ) {
        let Some(connection) = self.entity(client) else {
            return;
        };
        if let Some((.., mut kept)) =
            self.watches.iter_mut().find(|(_, of, kept)| {
                of.0 == connection && kept.chat == chat
            })
        {
            kept.conversation = conversation;
            return;
        }
        self.commands.spawn((
            WatchedBy(connection),
            ConversationWatch { chat, conversation },
        ));
    }

    /// Stops `client` watching `chat`.
    pub fn unwatch(&mut self, client: u64, chat: &ChatRef) {
        let Some(connection) = self.entity(client) else {
            return;
        };
        for (watch, of, kept) in &self.watches {
            if of.0 == connection && kept.chat == *chat {
                self.commands.entity(watch).despawn();
            }
        }
    }

    /// The clients watching `conversation`.
    pub fn watching(
        &self,
        conversation: ConversationId,
    ) -> Vec<ConversationWatcher> {
        self.watchers(|watch| watch.conversation == conversation)
    }

    /// The clients whose watch `keep` keeps.
    pub fn watchers(
        &self,
        keep: impl Fn(&ConversationWatch) -> bool,
    ) -> Vec<ConversationWatcher> {
        self.watches
            .iter()
            .filter(|(.., kept)| keep(kept))
            .filter_map(|(watch, of, kept)| {
                Some(ConversationWatcher {
                    watch,
                    client: self.client(of.0)?,
                    chat: kept.chat.clone(),
                })
            })
            .collect()
    }

    /// Points `watch` at `conversation`.
    pub fn rewatch(
        &mut self,
        watch: Entity,
        conversation: ConversationId,
    ) {
        if let Ok((.., mut kept)) = self.watches.get_mut(watch) {
            kept.conversation = conversation;
        }
    }

    /// Owes `client` the reply `owed`.
    pub fn owe(&mut self, client: u64, owed: OwedReply) {
        if let Some(connection) = self.entity(client) {
            self.commands.spawn((OwedReplyTo(connection), owed));
        }
    }

    /// Takes the replies owed once `request` of `conversation` ended,
    /// with the clients they are owed to.
    pub fn settle(
        &mut self,
        conversation: ConversationId,
        request: &str,
    ) -> Vec<(u64, RequestId)> {
        let mut settled = Vec::new();
        for (entity, to, owed) in &self.owed_replies {
            if owed.conversation == conversation
                && owed.request == request
            {
                self.commands.entity(entity).despawn();
                if let Some(client) = self.client(to.0) {
                    settled.push((client, owed.id.clone()));
                }
            }
        }
        settled
    }
}

/// What the clients share: the protocol's check, the tasks carrying
/// their connections and the state they were sent last.
#[derive(Resource)]
pub(crate) struct Clients {
    pub protocol_schema: Protocol,
    next_client_id: u64,
    /// Where each connection's events go, as inputs.
    inputs: InputSender,
    /// Tells every connection to close, once the server closes.
    closing_signal: watch::Sender<bool>,
    pub connection_tasks: JoinSet<()>,
    pub sockets: Sockets,
    /// The state the clients were sent last.
    pub last_sent_state: Option<protocol::State>,
    /// When [`Self::last_sent_state`] was last composed whole.
    pub composed_at: Option<Instant>,
    pub state_epoch: i64,
    pub state_revision: i64,
    /// The invitations waiting to be used.
    pub pairings: pairing::Pairings,
    pub repositories: state::RepositoryViews,
    pub ledger: Ledger,
    /// The windows that draw Web panels, for the agents' web tools.
    pub web: crate::web::Windows,
}

impl Clients {
    pub fn new(inputs: InputSender, epoch: i64) -> Result<Self> {
        Ok(Self {
            protocol_schema: Protocol::new()?,
            next_client_id: 0,
            inputs,
            closing_signal: watch::Sender::new(false),
            connection_tasks: JoinSet::new(),
            sockets: Sockets::new()?,
            last_sent_state: None,
            composed_at: None,
            state_epoch: epoch,
            state_revision: 0,
            pairings: pairing::Pairings::default(),
            repositories: state::RepositoryViews::default(),
            ledger: Ledger::default(),
            web: crate::web::Windows::default(),
        })
    }

    /// Stores `state`, composed whole now, as the state the clients
    /// were sent last.
    pub fn sent_whole(&mut self, state: protocol::State) {
        self.last_sent_state = Some(state);
        self.composed_at = Some(Instant::now());
    }

    /// Starts carrying `stream`; returns the connection to spawn.
    pub fn accept(&mut self, incoming: Incoming) -> Connection {
        self.next_client_id += 1;
        connection::accept(
            incoming,
            self.next_client_id,
            self.inputs.clone(),
            self.closing_signal.subscribe(),
            &mut self.connection_tasks,
            self.sockets.handle(),
        )
    }

    /// Tells every connection to close.
    pub fn close_connections(&self) {
        self.closing_signal.send_replace(true);
    }
}

/// The runtime that carries the clients' sockets on a thread of its
/// own, so an update that runs long holds back no ping, pong or
/// frame.
pub(crate) struct Sockets(Option<Runtime>);

impl Sockets {
    fn new() -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("hamlet-sockets")
            .enable_all()
            .build()?;
        Ok(Self(Some(runtime)))
    }

    pub fn handle(&self) -> &Handle {
        self.0.as_ref().expect("runs until dropped").handle()
    }
}

impl Drop for Sockets {
    fn drop(&mut self) {
        // The server drops it from inside its own runtime, where
        // waiting on threads is not allowed.
        if let Some(runtime) = self.0.take() {
            runtime.shutdown_background();
        }
    }
}

/// The tasks taking clients' connections: on this machine's
/// loopback address in plain, and, when the server is told where, on
/// a network address in TLS alone (S36). They stop taking them when
/// this goes.
#[derive(Resource)]
pub(crate) struct Listening {
    /// The loopback address of the plain WebSocket.
    pub address: SocketAddr,
    /// Where clients on the network reach the server.
    pub network: Option<Network>,
    accepting: Vec<AbortHandle>,
}

/// The listener for clients on the network.
#[derive(Clone, Debug)]
pub(crate) struct Network {
    pub address: SocketAddr,
    /// The `wss://` addresses an invitation gives for it.
    pub advertised: Vec<String>,
    /// The pin of the key it presents.
    pub pin: hamlet_tls::Pin,
}

impl Listening {
    /// Takes clients' connections from `listener` on `sockets`,
    /// sending each to `inputs`.
    pub fn start(
        listener: std::net::TcpListener,
        sockets: &Handle,
        inputs: InputSender,
    ) -> Result<Self> {
        let address = listener.local_addr()?;
        let accepting =
            accept_on(listener, None, None, sockets, inputs)?
                .abort_handle();
        Ok(Self {
            address,
            network: None,
            accepting: vec![accepting],
        })
    }

    /// Also takes clients' connections from `listener`, in TLS with
    /// `identity`'s certificate.
    pub fn and_network(
        mut self,
        listener: std::net::TcpListener,
        identity: &hamlet_tls::Identity,
        advertise: &[String],
        sockets: &Handle,
        inputs: InputSender,
    ) -> Result<Self> {
        let address = listener.local_addr()?;
        let tls = hamlet_tls::acceptor(identity)?;
        let pin = identity.pin()?;
        let accepting = accept_on(
            listener,
            Some(tls),
            Some(pin),
            sockets,
            inputs,
        )?;
        self.accepting.push(accepting.abort_handle());
        self.network = Some(Network {
            address,
            advertised: advertised(address, advertise),
            pin: identity.pin()?,
        });
        Ok(self)
    }

    /// What an invitation says of how to reach this server: the
    /// addresses, best first, and the pin the `wss://` ones must
    /// present (S37). With a network listener its addresses come
    /// first and the loopback one last, which a device on another
    /// machine cannot reach and so skips.
    pub fn invitation(&self) -> (Vec<String>, Option<String>) {
        let loopback = format!("ws://{}", self.address);
        match &self.network {
            Some(network) => {
                let mut addresses = network.advertised.clone();
                addresses.push(loopback);
                (addresses, Some(network.pin.to_string()))
            }
            None => (vec![loopback], None),
        }
    }
}

/// Takes the connections of `listener` as inputs, each into TLS first
/// when `tls` is given, with the `pin` of its key.
fn accept_on(
    listener: std::net::TcpListener,
    tls: Option<hamlet_tls::TlsAcceptor>,
    pin: Option<hamlet_tls::Pin>,
    sockets: &Handle,
    inputs: InputSender,
) -> Result<tokio::task::JoinHandle<()>> {
    listener.set_nonblocking(true)?;
    // Registered with the sockets' runtime, so its streams are
    // driven there.
    let listener = {
        let _entered = sockets.enter();
        TcpListener::from_std(listener)?
    };
    Ok(sockets.spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                // Such as no file descriptor left, which fails again
                // at once.
                tokio::time::sleep(std::time::Duration::from_millis(
                    100,
                ))
                .await;
                continue;
            };
            let incoming = Incoming {
                stream,
                tls: tls.clone(),
                pin,
            };
            if inputs.send(ClientConnected(incoming)).is_err() {
                return;
            }
        }
    }))
}

/// The `wss://` addresses clients reach a listener on `address` by:
/// `given`, else the address itself, else for one bound to every
/// address the one this machine reaches the network by.
fn advertised(address: SocketAddr, given: &[String]) -> Vec<String> {
    if !given.is_empty() {
        return given
            .iter()
            .map(|each| format!("wss://{each}"))
            .collect();
    }
    if !address.ip().is_unspecified() {
        return vec![format!("wss://{address}")];
    }
    primary_address()
        .map(|ip| SocketAddr::new(ip, address.port()))
        .map(|at| format!("wss://{at}"))
        .into_iter()
        .collect()
}

/// The address of the interface this machine's route to the network
/// leaves by, found by asking the system which it would use: nothing
/// is sent.
fn primary_address() -> Option<std::net::IpAddr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket
        .local_addr()
        .ok()
        .map(|at| at.ip())
        .filter(|ip| !ip.is_unspecified() && !ip.is_loopback())
}

impl Drop for Listening {
    fn drop(&mut self) {
        for each in &self.accepting {
            each.abort();
        }
    }
}

/// The changes that take a client from `old` to `new`, or `None` when
/// only a whole state does: a part changed that has no change of its
/// own.
pub(crate) fn changes(
    old: &protocol::State,
    new: &protocol::State,
) -> Option<Vec<Update>> {
    let whole = old.closed != new.closed
        || old.library != new.library
        || old.actions != new.actions
        || old.hand != new.hand
        || old.limits != new.limits
        || old.confinement != new.confinement
        || old.realm != new.realm
        || old.chief != new.chief
        || old.hamlets.len() > new.hamlets.len()
        || new
            .hamlets
            .iter()
            .zip(&old.hamlets)
            .any(|(n, o)| n.id != o.id);
    if whole {
        return None;
    }
    let mut out = Vec::new();
    for hamlet in &new.hamlets {
        if old.hamlets.iter().find(|h| h.id == hamlet.id)
            != Some(hamlet)
        {
            out.push(Update::Hamlet {
                hamlet: hamlet.clone(),
            });
        }
    }
    for agent in &new.agents {
        if old.agents.iter().find(|a| a.id == agent.id) != Some(agent)
        {
            out.push(Update::Agent {
                agent: agent.clone(),
            });
        }
    }
    for gone in &old.agents {
        if !new.agents.iter().any(|a| a.id == gone.id) {
            out.push(Update::AgentGone { id: gone.id });
        }
    }
    for profile in &new.profiles {
        if old.profiles.iter().find(|s| s.id == profile.id)
            != Some(profile)
        {
            out.push(Update::Profile {
                profile: profile.clone(),
            });
        }
    }
    for gone in &old.profiles {
        if !new.profiles.iter().any(|s| s.id == gone.id) {
            out.push(Update::ProfileGone { id: gone.id });
        }
    }
    for wait in &new.waits {
        if old.waits.iter().find(|w| w.id == wait.id) != Some(wait) {
            out.push(Update::Wait { wait: wait.clone() });
        }
    }
    for gone in &old.waits {
        if !new.waits.iter().any(|w| w.id == gone.id) {
            out.push(Update::WaitClosed {
                how: "settled".into(),
                id: gone.id.clone(),
            });
        }
    }
    for terminal in &new.terminals {
        if old.terminals.iter().find(|t| t.id == terminal.id)
            != Some(terminal)
        {
            out.push(Update::Terminal {
                terminal: terminal.clone(),
            });
        }
    }
    for gone in &old.terminals {
        if !new.terminals.iter().any(|t| t.id == gone.id) {
            out.push(Update::TerminalGone {
                id: gone.id.clone(),
            });
        }
    }
    for device in &new.devices {
        if old.devices.iter().find(|d| d.id == device.id)
            != Some(device)
        {
            out.push(Update::Device {
                device: device.clone(),
            });
        }
    }
    for gone in &old.devices {
        if !new.devices.iter().any(|d| d.id == gone.id) {
            out.push(Update::DeviceGone { id: gone.id });
        }
    }
    if old.grants != new.grants {
        out.push(Update::Grants {
            grants: new.grants.clone(),
        });
    }
    if old.settings != new.settings {
        out.push(Update::Settings {
            settings: new.settings.clone(),
        });
    }
    if old.providers != new.providers {
        out.push(Update::Providers {
            providers: new.providers.clone(),
        });
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn listening(network: Option<Network>) -> Listening {
        Listening {
            address: "127.0.0.1:7000".parse().unwrap(),
            network,
            accepting: Vec::new(),
        }
    }

    #[test]
    fn an_invitation_to_a_loopback_server_has_no_pin() {
        let (addresses, pin) = listening(None).invitation();
        assert_eq!(addresses, ["ws://127.0.0.1:7000"]);
        assert_eq!(pin, None);
    }

    #[test]
    fn an_invitation_gives_the_network_addresses_first_and_the_pin() {
        let identity = hamlet_tls::Identity::make().unwrap();
        let pin = identity.pin().unwrap();
        let network = Network {
            address: "0.0.0.0:7001".parse().unwrap(),
            advertised: vec!["wss://192.168.1.5:7001".to_owned()],
            pin,
        };
        let (addresses, given) =
            listening(Some(network)).invitation();
        assert_eq!(
            addresses,
            ["wss://192.168.1.5:7001", "ws://127.0.0.1:7000"]
        );
        assert_eq!(given, Some(pin.to_string()));
    }
}
