//! A chief's connection that keeps every message the server sends.

use std::collections::HashSet;
use std::time::{Duration, Instant};

use base64::Engine as _;
use base64::prelude::{BASE64_STANDARD, BASE64_URL_SAFE_NO_PAD};
use futures::{SinkExt, StreamExt};
use hamlet_protocol::client::*;
use hamlet_testing::Server;
use serde_json::Value;
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::{
    MaybeTlsStream, WebSocketStream, connect_async,
};

use crate::{fold, realm};

/// The longest a scenario waits for one thing to happen.
pub const PATIENCE: Duration = Duration::from_secs(20);

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// The conversation of `with`.
pub fn chat(with: AgentId) -> ChatRef {
    ChatRef { with }
}

/// An authenticated connection and everything it received.
pub struct Client {
    wire: Wire,
    log: Vec<ServerMessage>,
    pages: HashSet<RequestId>,
}

impl Client {
    /// Connects, sends hello with the server's token and reads the
    /// welcome and then the first state.
    pub async fn join(server: &Server) -> Self {
        let mut wire = Wire::open(&server.url).await;
        wire.send_json(&ClientMessage::Hello(Hello {
            token: Some(server.token.clone()),
            device: None,
            v: VERSION,
        }))
        .await;
        let welcome = wire.message().await;
        assert!(
            matches!(welcome, Some(ServerMessage::Welcome(_))),
            "a hello gets a welcome first, not {welcome:?}"
        );
        let first = wire.message().await;
        assert!(
            matches!(first, Some(ServerMessage::State(_))),
            "a welcome is followed by a state, not {first:?}"
        );
        Self {
            wire,
            log: welcome.into_iter().chain(first).collect(),
            pages: HashSet::new(),
        }
    }

    /// Pairs a new device named `name` with `code` and `key`, over a
    /// plain loopback link, and reads the welcome and the state: the
    /// client, and the device's id.
    pub async fn pair(
        server: &Server,
        code: &str,
        name: &str,
        key: &hamlet_tls::DeviceKey,
    ) -> (Self, DeviceId) {
        let mut wire = Wire::open(&server.url).await;
        wire.send_json(&ClientMessage::Pair(Pair {
            code: code.into(),
            name: name.into(),
            key: key.public().to_string(),
            v: VERSION,
        }))
        .await;
        let paired = wire.message().await;
        let Some(ServerMessage::Paired(paired)) = paired else {
            panic!("a pair gets paired first, not {paired:?}");
        };
        let mut client = Self::welcomed(wire).await;
        client.log.insert(0, ServerMessage::Paired(paired.clone()));
        (client, paired.device)
    }

    /// Logs in as `device` with `key`, over a plain loopback link:
    /// says hello, signs the challenge, and reads the welcome and the
    /// state.
    pub async fn login(
        server: &Server,
        device: DeviceId,
        key: &hamlet_tls::DeviceKey,
    ) -> Self {
        let mut wire = Wire::open(&server.url).await;
        wire.send_json(&ClientMessage::Hello(Hello {
            token: None,
            device: Some(device),
            v: VERSION,
        }))
        .await;
        let challenge = wire.message().await;
        let Some(ServerMessage::Challenge(challenge)) = challenge
        else {
            panic!(
                "a device hello gets a challenge, not {challenge:?}"
            );
        };
        let signature = key.prove(
            &decode_challenge(&challenge.challenge),
            device.0,
            None,
        );
        wire.send_json(&ClientMessage::Prove(Prove {
            signature: signature.to_string(),
        }))
        .await;
        Self::welcomed(wire).await
    }

    /// Reads the welcome and the state a wire is owed.
    async fn welcomed(mut wire: Wire) -> Self {
        let welcome = wire.message().await;
        assert!(
            matches!(welcome, Some(ServerMessage::Welcome(_))),
            "a welcome comes first, not {welcome:?}"
        );
        let first = wire.message().await;
        assert!(
            matches!(first, Some(ServerMessage::State(_))),
            "a welcome is followed by a state, not {first:?}"
        );
        Self {
            wire,
            log: welcome.into_iter().chain(first).collect(),
            pages: HashSet::new(),
        }
    }

    /// Every message received, oldest first.
    pub fn messages(&self) -> &[ServerMessage] {
        &self.log
    }

    /// The realm as the received states and changes leave it.
    pub fn realm(&self) -> State {
        realm::fold(&self.log)
    }

    /// The Hand's id.
    pub fn hand(&self) -> AgentId {
        self.realm().hand
    }

    /// The agent at `address` as the realm stands (`hand`, `docs#0`,
    /// `docs#2`, `worker#7`); the living one when it was used twice.
    pub fn agent(&self, address: &str) -> Option<Agent> {
        let mut found = self
            .realm()
            .agents
            .into_iter()
            .filter(|a| a.address == address)
            .collect::<Vec<_>>();
        found.sort_by_key(|a| a.left.is_none());
        found.pop()
    }

    /// The id of the agent named `name`.
    pub fn id(&self, name: &str) -> AgentId {
        self.agent(name)
            .unwrap_or_else(|| panic!("no agent named {name}"))
            .id
    }

    /// The profile named `name`, living or archived.
    pub fn profile(&self, name: &str) -> Option<Profile> {
        let mut found = self
            .realm()
            .profiles
            .into_iter()
            .filter(|s| s.name == name)
            .collect::<Vec<_>>();
        found.sort_by_key(|s| s.left.is_none());
        found.pop()
    }

    /// The living hamlet named `name`.
    pub fn hamlet(&self, name: &str) -> Option<Hamlet> {
        self.realm().hamlets.into_iter().find(|h| h.name == name)
    }

    /// The id of the living hamlet named `name`.
    pub fn hamlet_id(&self, name: &str) -> String {
        self.hamlet(name)
            .unwrap_or_else(|| panic!("no hamlet named {name}"))
            .id
    }

    /// The items of a watched chat, folded from its pages and turns.
    pub fn items(&self, chat: &ChatRef) -> Vec<Item> {
        fold::items(&self.log, chat, &self.pages)
    }

    /// The texts of a watched chat's items.
    pub fn texts(&self, chat: &ChatRef) -> Vec<String> {
        self.items(chat).into_iter().map(|i| i.text).collect()
    }

    /// Whether a watched chat is working, from its last status.
    pub fn is_working(&self, chat: &ChatRef) -> bool {
        fold::is_working(&self.log, chat)
    }

    /// Every realm update received.
    pub fn changes(&self) -> Vec<Update> {
        self.log
            .iter()
            .filter_map(|m| match m {
                ServerMessage::Change(c) => Some(c.changes.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// Every transcript operation received for `chat`.
    pub fn operations(
        &self,
        chat: &ChatRef,
    ) -> Vec<TranscriptOperation> {
        self.log
            .iter()
            .filter_map(|m| match m {
                ServerMessage::Turn(t) if &t.chat == chat => {
                    Some(t.operations.clone())
                }
                _ => None,
            })
            .flatten()
            .collect()
    }

    /// Sends a message without waiting for anything.
    pub async fn send(&mut self, message: ClientMessage) {
        self.wire.send_json(&message).await;
    }

    /// Sends any text frame, as a broken client might.
    pub async fn send_raw(&mut self, text: &str) {
        self.wire.send_text(text).await;
    }

    /// Sends the request `make` builds from a fresh ID, and waits for
    /// the message that answers it.
    pub async fn ask(
        &mut self,
        make: impl FnOnce(RequestId) -> ClientMessage,
    ) -> ServerMessage {
        let id = RequestId::new();
        self.send(make(id.clone())).await;
        self.answer(&id).await
    }

    /// Waits for the message answering the request `id`.
    pub async fn answer(&mut self, id: &RequestId) -> ServerMessage {
        let found = |log: &[ServerMessage]| {
            log.iter().find(|m| m.to() == Some(id)).cloned()
        };
        self.until(&format!("an answer to {id}"), |c| {
            found(&c.log).is_some()
        })
        .await;
        found(&self.log).unwrap()
    }

    /// Sends a chief's line or typed command and waits for its reply.
    pub async fn say(&mut self, to: AgentId, text: &str) -> Reply {
        let id = self.tell(to, text).await;
        self.reply(&id).await
    }

    /// Sends a chief's line without waiting, giving its request ID.
    pub async fn tell(
        &mut self,
        to: AgentId,
        text: &str,
    ) -> RequestId {
        let id = RequestId::new();
        self.send(ClientMessage::Say(Say {
            defer_compaction: false,
            files: Vec::new(),
            id: id.clone(),
            images: Vec::new(),
            queue: false,
            to,
            text: text.into(),
        }))
        .await;
        id
    }

    /// Waits for the reply to the request `id`.
    pub async fn reply(&mut self, id: &RequestId) -> Reply {
        match self.answer(id).await {
            ServerMessage::Reply(reply) => reply,
            other => panic!("{id} got {other:?}, not a reply"),
        }
    }

    /// Sends a request that answers with a reply.
    pub async fn request(
        &mut self,
        make: impl FnOnce(RequestId) -> ClientMessage,
    ) -> Reply {
        match self.ask(make).await {
            ServerMessage::Reply(reply) => reply,
            other => panic!("a request got {other:?}, not a reply"),
        }
    }

    /// Uploads an image in parts of `part` bytes. Returns the first
    /// rejection, else the reply that names the kept image.
    pub async fn put_image(
        &mut self,
        bytes: &[u8],
        part: usize,
    ) -> Reply {
        let size = bytes.len() as u64;
        let mut reply = self
            .request(|id| {
                ClientMessage::PutImage(PutImage { id, size })
            })
            .await;
        let Some(upload) = reply.upload.clone() else {
            return reply;
        };
        for (n, bytes) in bytes.chunks(part).enumerate() {
            let data = BASE64_STANDARD.encode(bytes);
            let offset = (n * part) as u64;
            reply = self
                .request(|id| {
                    ClientMessage::PutImagePart(PutImagePart {
                        data,
                        id,
                        offset,
                        upload: upload.clone(),
                    })
                })
                .await;
            if reply.kind == ReplyKind::Error {
                return reply;
            }
        }
        reply
    }

    /// Sends a chief's line with `images` and waits for its reply.
    pub async fn say_with(
        &mut self,
        to: AgentId,
        text: &str,
        images: Vec<AttachedImage>,
    ) -> Reply {
        let text = text.to_owned();
        self.request(|id| {
            ClientMessage::Say(Say {
                defer_compaction: false,
                files: Vec::new(),
                id,
                images,
                queue: false,
                to,
                text,
            })
        })
        .await
    }

    /// Sends a chief's line with `files` and waits for its reply.
    pub async fn say_files(
        &mut self,
        to: AgentId,
        text: &str,
        files: Vec<AttachedFile>,
    ) -> Reply {
        let text = text.to_owned();
        self.request(|id| {
            ClientMessage::Say(Say {
                defer_compaction: false,
                files,
                id,
                images: Vec::new(),
                queue: false,
                to,
                text,
            })
        })
        .await
    }

    /// Uploads a file in parts of `part` bytes. Returns the first
    /// rejection, else the reply that names the kept file.
    pub async fn put_file(
        &mut self,
        bytes: &[u8],
        part: usize,
    ) -> Reply {
        let size = bytes.len() as u64;
        let begun = self
            .request(|id| {
                ClientMessage::PutFile(PutFile { id, size })
            })
            .await;
        let Some(upload) = begun.upload.clone() else {
            return begun;
        };
        let mut answer = begun;
        for (n, bytes) in bytes.chunks(part).enumerate() {
            let data = BASE64_STANDARD.encode(bytes);
            let upload = upload.clone();
            answer = self
                .request(|id| {
                    ClientMessage::PutFilePart(PutFilePart {
                        data,
                        id,
                        offset: (n * part) as u64,
                        upload,
                    })
                })
                .await;
            if answer.kind == ReplyKind::Error {
                return answer;
            }
        }
        answer
    }

    /// Takes `chat` back to before its input `item`.
    pub async fn rewind(
        &mut self,
        chat: &ChatRef,
        item: &str,
    ) -> Reply {
        let chat = chat.clone();
        self.request(|id| {
            ClientMessage::Rewind(Rewind {
                chat,
                id,
                item: item.into(),
            })
        })
        .await
    }

    /// Watches `chat` and returns its newest page.
    pub async fn open(&mut self, chat: &ChatRef) -> Transcript {
        let chat = chat.clone();
        match self
            .ask(|id| {
                ClientMessage::Open(Open {
                    id,
                    chat,
                    before: None,
                })
            })
            .await
        {
            ServerMessage::Transcript(t) => t,
            other => panic!("open got {other:?}, not a transcript"),
        }
    }

    /// The page of `chat` before the item `before`, or the fault.
    pub async fn page(
        &mut self,
        chat: &ChatRef,
        before: &str,
    ) -> ServerMessage {
        let id = RequestId::new();
        self.pages.insert(id.clone());
        self.send(ClientMessage::Open(Open {
            id: id.clone(),
            chat: chat.clone(),
            before: Some(before.into()),
        }))
        .await;
        self.answer(&id).await
    }

    /// Reads `what`, built from a fresh ID.
    pub async fn read(
        &mut self,
        make: impl FnOnce(RequestId) -> Read,
    ) -> ServerMessage {
        self.ask(|id| ClientMessage::Read(make(id))).await
    }

    /// Reads an agent's composed prompt, its sections joined.
    pub async fn prompt(&mut self, agent: AgentId) -> String {
        match self.read(|id| Read::Prompt { agent, id }).await {
            ServerMessage::Read(ReadResult::Prompt {
                prompt,
                ..
            }) => prompt
                .into_iter()
                .map(|section| section.text)
                .collect::<Vec<_>>()
                .join("\n\n"),
            other => panic!("a prompt read got {other:?}"),
        }
    }

    /// Reads the character, memory and skills of `of`.
    pub async fn papers(&mut self, of: Keeper) -> Papers {
        match self
            .read(|id| Read::Papers { of, full: None, id })
            .await
        {
            ServerMessage::Read(ReadResult::Papers {
                papers,
                ..
            }) => papers,
            other => panic!("a papers read got {other:?}"),
        }
    }

    /// Answers the wait `wait` with `choice`.
    pub async fn choose(
        &mut self,
        wait: &str,
        choice: Choice,
        text: Option<&str>,
    ) -> Reply {
        let wait = wait.to_string();
        let text = text.map(String::from);
        self.request(|id| {
            ClientMessage::Answer(Answer {
                choice,
                id,
                text,
                wait,
                picks: None,
            })
        })
        .await
    }

    /// Changes one limit of the hamlet named `hamlet`, or the
    /// realm's. A name no hamlet has goes as the id, for the server
    /// to reject.
    pub async fn limit(
        &mut self,
        hamlet: Option<&str>,
        section: &str,
        key: &str,
        value: Value,
    ) -> Reply {
        let set = LimitsEdit {
            section: section.into(),
            key: key.into(),
            value,
        };
        let hamlet = hamlet.map(|name| {
            self.hamlet(name)
                .map_or_else(|| name.to_owned(), |h| h.id)
        });
        self.request(|id| {
            ClientMessage::Edit(Edit::Limits(EditLimits::Set {
                hamlet,
                id,
                reason: None,
                set,
            }))
        })
        .await
    }

    /// The open waits as the realm stands.
    pub fn waits(&self) -> Vec<Wait> {
        self.realm().waits
    }

    /// Waits until a wait is open for which `matches` holds, and
    /// returns it.
    pub async fn wait_for(
        &mut self,
        what: &str,
        matches: impl Fn(&Wait) -> bool,
    ) -> Wait {
        self.until(what, |c| c.waits().iter().any(&matches)).await;
        self.waits().into_iter().find(|w| matches(w)).unwrap()
    }

    /// Reads messages until `done` holds, failing after
    /// [`PATIENCE`].
    pub async fn until(
        &mut self,
        what: &str,
        mut done: impl FnMut(&Self) -> bool,
    ) {
        let began = Instant::now();
        while !done(self) {
            assert!(
                began.elapsed() < PATIENCE,
                "waited {PATIENCE:?} for {what}; last messages:\n{}",
                self.recent()
            );
            // Wakes now and then: `done` may look at files as well.
            let tick = Duration::from_millis(100);
            match tokio::time::timeout(tick, self.wire.message())
                .await
            {
                Ok(Some(message)) => self.log.push(message),
                Ok(None) => panic!(
                    "the server closed the connection while waiting \
                     for {what}; last messages:\n{}",
                    self.recent()
                ),
                Err(_) => {}
            }
        }
    }

    /// Reads whatever arrives within `time`, for checking that
    /// nothing more happens.
    pub async fn settle(&mut self, time: Duration) {
        let deadline = tokio::time::Instant::now() + time;
        while let Ok(Some(message)) =
            tokio::time::timeout_at(deadline, self.wire.message())
                .await
        {
            self.log.push(message);
        }
    }

    /// Waits until the agent `name` is not busy.
    pub async fn idle(&mut self, name: &str) {
        self.until(&format!("{name} to rest"), |c| {
            c.agent(name).is_some_and(|a| !a.busy)
        })
        .await;
    }

    /// Sends a typed command and returns the notice that answers it,
    /// failing on a rejection.
    pub async fn command(
        &mut self,
        to: AgentId,
        text: &str,
    ) -> String {
        let reply = self.say(to, text).await;
        assert_eq!(
            reply.kind,
            ReplyKind::Notice,
            "{text} was rejected: {}",
            reply.text
        );
        reply.text
    }

    /// Sends a typed command and returns the rejection that answers
    /// it.
    pub async fn rejected(
        &mut self,
        to: AgentId,
        text: &str,
    ) -> String {
        let reply = self.say(to, text).await;
        assert_eq!(
            reply.kind,
            ReplyKind::Error,
            "{text} was not rejected: {}",
            reply.text
        );
        reply.text
    }

    /// Waits until a watched chat holds an item with `text`.
    pub async fn shows(&mut self, chat: &ChatRef, text: &str) {
        self.until(&format!("{text:?} in the chat"), |c| {
            c.texts(chat).iter().any(|t| t == text)
        })
        .await;
    }

    /// Closes the connection.
    pub async fn close(mut self) {
        self.wire.close().await;
    }

    /// The connection itself, for reading how it ends.
    pub fn into_wire(self) -> Wire {
        self.wire
    }

    fn recent(&self) -> String {
        self.log[self.log.len().saturating_sub(8)..]
            .iter()
            .map(|m| {
                let text = serde_json::to_string(m).unwrap();
                text.chars().take(600).collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// How a raw connection ended.
#[derive(Debug, PartialEq)]
pub enum Ending {
    /// Closed with this WebSocket close code.
    Closed(u16),
    /// Ended without a close frame.
    Dropped,
}

/// A WebSocket to a server, before or without a hello.
pub struct Wire {
    socket: Socket,
    ended: Option<Ending>,
}

impl Wire {
    /// Opens a WebSocket to `url`.
    pub async fn open(url: &str) -> Self {
        let (socket, _) =
            connect_async(url).await.unwrap_or_else(|e| {
                panic!("cannot connect to {url}: {e}")
            });
        Self {
            socket,
            ended: None,
        }
    }

    /// Sends a protocol message.
    pub async fn send_json(&mut self, message: &ClientMessage) {
        self.send_text(&serde_json::to_string(message).unwrap())
            .await;
    }

    /// Sends any text frame.
    pub async fn send_text(&mut self, text: &str) {
        self.socket
            .send(Message::Text(text.into()))
            .await
            .expect("the connection takes a message");
    }

    /// The next server message, checked against the client protocol,
    /// or `None` once the connection ends.
    pub async fn message(&mut self) -> Option<ServerMessage> {
        while self.ended.is_none() {
            match self.socket.next().await {
                Some(Ok(Message::Text(text))) => {
                    return Some(parse(&text));
                }
                Some(Ok(Message::Close(frame))) => {
                    self.ended = Some(Ending::Closed(
                        frame.map_or(1005, |f: CloseFrame| {
                            f.code.into()
                        }),
                    ));
                }
                Some(Ok(_)) => {}
                Some(Err(_)) | None => {
                    self.ended = Some(Ending::Dropped);
                }
            }
        }
        None
    }

    /// Reads to the end of the connection, giving what arrived and
    /// how it ended.
    pub async fn rest(&mut self) -> (Vec<ServerMessage>, Ending) {
        let mut got = Vec::new();
        loop {
            match tokio::time::timeout(PATIENCE, self.message()).await
            {
                Ok(Some(message)) => got.push(message),
                Ok(None) => break,
                Err(_) => {
                    panic!("the connection stayed open: {got:?}")
                }
            }
        }
        (got, self.ended.take().unwrap())
    }

    /// Closes the connection.
    pub async fn close(&mut self) {
        let _ = self.socket.close(None).await;
    }
}

/// Parses a server message, failing on any field the client protocol
/// does not define.
fn parse(text: &str) -> ServerMessage {
    let raw =
        serde_json::from_str::<Value>(text).unwrap_or_else(|e| {
            panic!("the server sent bad JSON {text}: {e}")
        });
    let message =
        serde_json::from_value::<ServerMessage>(raw.clone())
            .unwrap_or_else(|e| {
                panic!(
                    "the server sent a message outside the client \
                     protocol: {e}\n{text}"
                )
            });
    let again = serde_json::to_value(&message).unwrap();
    assert!(
        is_same(&raw, &again),
        "the server sent fields outside the client protocol:\nsent: \
         {raw}\nread: {again}"
    );
    message
}

/// Whether two JSON values are equal, numbers compared by value.
fn is_same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => {
            x.as_f64() == y.as_f64()
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len()
                && x.iter().zip(y).all(|(x, y)| is_same(x, y))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter().all(|(k, v)| {
                    y.get(k).is_some_and(|w| is_same(v, w))
                })
        }
        _ => a == b,
    }
}

/// The 32 bytes of a challenge's text.
pub fn decode_challenge(text: &str) -> [u8; 32] {
    let bytes = BASE64_URL_SAFE_NO_PAD
        .decode(text)
        .expect("a challenge is base64");
    <[u8; 32]>::try_from(bytes.as_slice())
        .expect("a challenge is 32 bytes")
}
