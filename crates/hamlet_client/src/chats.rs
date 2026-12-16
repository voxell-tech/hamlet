//! Watched conversations, filled from transcripts and turn
//! operations.

use std::collections::HashMap;

use bevy_app::App;
use bevy_ecs::prelude::*;
use hamlet_protocol::client::{self as protocol, transcript};

use crate::index::{Index, Refiled};
use crate::messages::{
    ChatOutput, JobFinished, Reconnected, Response,
};
use crate::names::Names;
use crate::outbox::Outbox;
use crate::realm::Chief;

/// Watched chats and their incoming operations.
pub fn plugin(app: &mut App) {
    let world = app.world_mut();
    world.register_component::<Chat>();
    world.register_component::<TalksTo>();
    world.register_component::<Conversations>();
    world.register_component::<Transcript>();
    world.register_component::<Status>();
    world.register_component::<Usage>();
    app.init_resource::<Watches>()
        .add_observer(watch)
        .add_observer(unwatch)
        .add_observer(
            |gone: On<Remove<Chat>>, mut commands: Commands| {
                commands.entity(gone.entity).try_remove::<TalksTo>();
            },
        )
        .add_observer(follow)
        .add_observer(reopen)
        .add_observer(
            |response: On<Response>, mut watches: ResMut<Watches>| {
                if matches!(
                    response.message,
                    protocol::ServerMessage::Reply(_)
                        | protocol::ServerMessage::Fault(_)
                ) {
                    watches
                        .pages
                        .retain(|_, page| page.id != response.to);
                }
            },
        );
}

/// The earlier page each chat waits for.
#[derive(Resource, Default)]
struct Watches {
    pages: HashMap<Entity, Page>,
}

struct Page {
    id: protocol::RequestId,
    stale: bool,
}

fn open(outbox: &mut Outbox, chat: protocol::ChatRef) {
    outbox.send(|id| {
        protocol::ClientMessage::Open(protocol::Open {
            id,
            chat,
            before: None,
        })
    });
}

/// Points `chat` at `agent`, writing only on a difference.
fn talk(
    commands: &mut Commands,
    chat: Entity,
    talks: Option<&TalksTo>,
    agent: Option<Entity>,
) {
    if talks.map(|talks| talks.0) == agent {
        return;
    }
    let mut chat = commands.entity(chat);
    match agent {
        Some(agent) => chat.try_insert(TalksTo(agent)),
        None => chat.try_remove::<TalksTo>(),
    };
}

/// Opens a chat as it is watched, or watches something new.
fn watch(
    watched: On<Insert<Chat>>,
    chats: Query<(&Chat, Option<&TalksTo>)>,
    index: Res<Index>,
    mut outbox: ResMut<Outbox>,
    mut watches: ResMut<Watches>,
    mut commands: Commands,
) {
    let Ok((chat, talks)) = chats.get(watched.entity) else {
        return;
    };
    let agent = index.living(chat.0.with);
    talk(&mut commands, watched.entity, talks, agent);
    watches.pages.remove(&watched.entity);
    open(&mut outbox, chat.0.clone());
}

/// Closes what a chat watched, removed or replaced.
fn unwatch(
    unwatched: On<Discard<Chat>>,
    chats: Query<&Chat>,
    mut outbox: ResMut<Outbox>,
    mut watches: ResMut<Watches>,
) {
    let Ok(chat) = chats.get(unwatched.entity) else {
        return;
    };
    watches.pages.remove(&unwatched.entity);
    outbox.send(|_| {
        protocol::ClientMessage::Close(protocol::Close {
            chat: chat.0.clone(),
        })
    });
}

/// Points every chat at the agent its address finds now.
fn follow(
    _: On<Refiled>,
    talks: Query<&TalksTo>,
    index: Res<Index>,
    mut commands: Commands,
) {
    for (chat, reference) in index.chats() {
        let agent = index.living(reference.with);
        talk(&mut commands, chat, talks.get(chat).ok(), agent);
    }
}

/// Opens every chat again on a new connection.
fn reopen(
    _: On<Reconnected>,
    index: Res<Index>,
    mut outbox: ResMut<Outbox>,
    mut watches: ResMut<Watches>,
) {
    for (chat, reference) in index.chats() {
        watches.pages.remove(&chat);
        open(&mut outbox, reference.clone());
    }
}

/// The chat watching `reference`.
pub fn find(
    world: &World,
    reference: &protocol::ChatRef,
) -> Option<Entity> {
    world.get_resource::<Index>()?.chats_at(reference).next()
}

/// The received transcript or turn for watched chat entities.
pub fn receive(world: &mut World, message: protocol::ServerMessage) {
    let reference = match &message {
        protocol::ServerMessage::Transcript(page) => &page.chat,
        protocol::ServerMessage::Turn(turn) => &turn.chat,
        _ => return,
    };
    let chats = world
        .resource::<Index>()
        .chats_at(reference)
        .collect::<Vec<_>>();
    let chief = world.resource::<Chief>().0.clone();
    let names = Names::of(world);
    for chat in chats {
        match &message {
            protocol::ServerMessage::Transcript(page) => {
                let mut watches = world.resource_mut::<Watches>();
                let prepend =
                    watches.pages.get(&chat).is_some_and(|pending| {
                        page.to.as_ref() == Some(&pending.id)
                    });
                if prepend {
                    if watches.pages.remove(&chat).unwrap().stale {
                        continue;
                    }
                } else if let Some(pending) =
                    watches.pages.get_mut(&chat)
                {
                    pending.stale = true;
                }
                let mut items = page
                    .items
                    .iter()
                    .cloned()
                    .map(|item| received_item(item, &chief, &names))
                    .collect::<Vec<_>>();
                let mut said =
                    world.get_mut::<Transcript>(chat).unwrap();
                if prepend {
                    items.append(&mut said.items);
                } else {
                    said.began_after = None;
                }
                said.items = items;
                said.earlier = page.earlier.clone();
                said.shape += 1;
                status(
                    world,
                    chat,
                    page.working,
                    Status {
                        pending: page.pending,
                        held: page.held,
                        compacting: page.compacting,
                        context: page.context,
                        last: page
                            .last
                            .as_ref()
                            .map(|last| (last.at, last.what.clone())),
                    },
                );
                world
                    .entity_mut(chat)
                    .insert(Usage(page.usage.clone()));
            }
            protocol::ServerMessage::Turn(turn) => {
                for operation in &turn.operations {
                    if matches!(
                        operation,
                        protocol::TranscriptOperation::Reset {}
                    ) && let Some(page) = world
                        .resource_mut::<Watches>()
                        .pages
                        .get_mut(&chat)
                    {
                        page.stale = true;
                    }
                    match operation {
                        protocol::TranscriptOperation::Status {
                            compacting,
                            context,
                            held,
                            working,
                            pending,
                            last,
                        } => {
                            let mut said = world
                                .get_mut::<Transcript>(chat)
                                .unwrap();
                            if *working && !said.answering {
                                said.began_after = said
                                    .items
                                    .iter()
                                    .rfind(|item| !item.queued)
                                    .map(|item| item.id.clone());
                            }
                            status(
                                world,
                                chat,
                                *working,
                                Status {
                                    pending: *pending,
                                    held: *held,
                                    compacting: *compacting,
                                    context: *context,
                                    last: last.as_ref().map(|last| {
                                        (last.at, last.what.clone())
                                    }),
                                },
                            );
                        }
                        protocol::TranscriptOperation::Usage {
                            usage,
                        } => {
                            world
                                .entity_mut(chat)
                                .insert(Usage(usage.clone()));
                        }
                        operation => world
                            .get_mut::<Transcript>(chat)
                            .unwrap()
                            .apply(operation, &chief, &names),
                    }
                    world.trigger(ChatOutput {
                        chat,
                        operation: operation.clone(),
                    });
                }
            }
            _ => unreachable!(),
        }
    }
}

/// Takes in `chat`'s status; `sent.pending` counts the queued alone.
fn status(
    world: &mut World,
    chat: Entity,
    working: bool,
    sent: Status,
) {
    let mut said = world.get_mut::<Transcript>(chat).unwrap();
    let finished = said.answering && !working;
    said.answering = working;
    let mut status = world.get_mut::<Status>(chat).unwrap();
    *status = Status {
        pending: sent.pending + u64::from(working),
        ..sent
    };
    if finished {
        world.trigger(JobFinished { chat });
    }
}

/// `item` as the window keeps it. Notices, errors and the calls'
/// summaries name agents by their names.
fn received_item(
    item: protocol::Item,
    chief: &str,
    names: &Names,
) -> Item {
    let entry = match item.kind {
        protocol::ItemKind::User if item.author.is_some() => {
            Entry::Agent {
                name: item.author.unwrap(),
                from: item.from,
                message: item.message,
                text: item.text,
            }
        }
        protocol::ItemKind::User => Entry::Chief {
            name: item.chief.unwrap_or_else(|| chief.into()),
            text: item.text,
            images: item.images,
            files: item.files,
        },
        protocol::ItemKind::Assistant => Entry::Assistant(item.text),
        protocol::ItemKind::Reasoning => Entry::Reasoning(item.text),
        protocol::ItemKind::Notice => {
            Entry::Notice(names.say(&item.text))
        }
        protocol::ItemKind::Error => {
            Entry::Error(names.say(&item.text))
        }
        protocol::ItemKind::Answered => Entry::Answered(item.text),
        protocol::ItemKind::Summary => Entry::Summary(item.text),
        protocol::ItemKind::Merged => Entry::Merged {
            from: item.from,
            name: item.text,
        },
        protocol::ItemKind::Event => match item.event {
            Some(event) => Entry::Event(event),
            None => Entry::Notice(names.say(&item.text)),
        },
        protocol::ItemKind::Tool => {
            let tool = item.tool.unwrap_or(protocol::ItemTool {
                agent: None,
                call: protocol::ToolCall::Other,
                name: String::new(),
                summary: String::new(),
                exit: None,
                ms: None,
                failure: None,
                change: None,
            });
            // A command and a message are shown as written.
            let summary = match tool.call {
                protocol::ToolCall::Command { .. }
                | protocol::ToolCall::Notification { .. }
                | protocol::ToolCall::Request { .. } => tool.summary,
                _ => names.say(&tool.summary),
            };
            Entry::Tool {
                name: tool.name,
                call: tool.call,
                summary,
                exit: tool.exit,
                ms: tool.ms,
                failure: tool.failure,
                change: tool.change,
                agent: tool.agent,
            }
        }
    };
    Item {
        id: item.id,
        at: item.at,
        queued: item.queued,
        steering: item.steering,
        entry,
    }
}

/// An earlier-page request for a chat with a cursor and no page
/// outstanding, by the id it was sent with.
pub fn earlier(
    world: &mut World,
    chat: Entity,
) -> Option<protocol::RequestId> {
    if world.resource::<Watches>().pages.contains_key(&chat) {
        return None;
    }
    let reference = world.get::<Chat>(chat)?.0.clone();
    let said = world.get::<Transcript>(chat)?;
    said.earlier.as_ref()?;
    let before = said.items.first()?.id.clone();
    let id = world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Open(protocol::Open {
            id,
            chat: reference,
            before: Some(before),
        })
    });
    world.resource_mut::<Watches>().pages.insert(
        chat,
        Page {
            id: id.clone(),
            stale: false,
        },
    );
    Some(id)
}

/// A watched conversation identified by the server.
#[derive(Component, Clone, Debug, PartialEq)]
#[component(
    immutable,
    on_insert = crate::index::file_chat,
    on_discard = crate::index::unfile_chat
)]
#[require(Transcript, Status)]
pub struct Chat(pub protocol::ChatRef);

/// The agent addressed by a chat.
#[derive(Component, Clone, Copy, Debug, PartialEq, Eq)]
#[relationship(relationship_target = Conversations)]
pub struct TalksTo(pub Entity);

/// The chats addressing an agent.
#[derive(Component, Debug, Default)]
#[relationship_target(relationship = TalksTo)]
pub struct Conversations(Vec<Entity>);

impl Conversations {
    /// The chat entities addressing this agent.
    pub fn iter(&self) -> impl Iterator<Item = Entity> + '_ {
        self.0.iter().copied()
    }
}

/// A displayed chief input, agent output or tool result.
#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Chief {
        name: String,
        text: String,
        /// The images the line carries, at their places in `text`
        /// (C33).
        images: Vec<protocol::AttachedImage>,
        /// The files the line carries, at their places in `text`
        /// (C33).
        files: Vec<protocol::AttachedFile>,
    },
    Assistant(String),
    Reasoning(String),
    Tool {
        name: String,
        call: protocol::ToolCall,
        summary: String,
        exit: Option<i64>,
        ms: Option<u64>,
        failure: Option<String>,
        change: Option<protocol::Change>,
        /// The agent a society call reached.
        agent: Option<protocol::AgentId>,
    },
    Error(String),
    Notice(String),
    /// The chief's answers, with each question quoted above them.
    Answered(String),
    /// A message from another agent, by its address.
    Agent {
        name: String,
        from: Option<protocol::AgentId>,
        message: Option<protocol::ItemMessage>,
        text: String,
    },
    /// The summary of the conversation's earlier part.
    Summary(String),
    /// Another agent's conversation merged into this one.
    Merged {
        from: Option<protocol::AgentId>,
        name: String,
    },
    /// A change to the agent between its turns.
    Event(protocol::ItemEvent),
}

/// A transcript entry with its server id and time.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub entry: Entry,
    /// Milliseconds since 1970.
    pub at: u64,
    /// A line its turn has not taken up yet.
    pub queued: bool,
    /// A queued line that is sent into the running turn, and waits
    /// only for the runtime to place it. A queued line that is not
    /// steering may be sent now (`SteerNow`).
    pub steering: bool,
}

impl transcript::Kept for Item {
    fn id(&self) -> &str {
        &self.id
    }

    fn append(&mut self, text: &str) {
        match &mut self.entry {
            Entry::Chief { text: shown, .. }
            | Entry::Agent { text: shown, .. }
            | Entry::Assistant(shown)
            | Entry::Reasoning(shown)
            | Entry::Notice(shown)
            | Entry::Answered(shown)
            | Entry::Summary(shown)
            | Entry::Error(shown) => shown.push_str(text),
            Entry::Tool { .. }
            | Entry::Merged { .. }
            | Entry::Event(_) => {}
        }
    }

    fn close(&mut self, closed: transcript::Closed<'_>) -> bool {
        let Entry::Tool {
            exit,
            ms,
            failure,
            change,
            agent,
            ..
        } = &mut self.entry
        else {
            return false;
        };
        *exit = Some(closed.exit);
        *ms = closed.ms;
        *failure = closed.failure.map(str::to_owned);
        if let Some(closed) = closed.change {
            *change = closed.cloned();
        }
        if closed.agent.is_some() {
            *agent = closed.agent;
        }
        true
    }

    fn is_queued(&self) -> bool {
        self.queued
    }
}

/// The received items and paging state of a watched chat.
#[derive(Component, Default, Clone, Debug)]
pub struct Transcript {
    pub(crate) items: Vec<Item>,
    pub(crate) shape: u64,
    pub(crate) answering: bool,
    pub(crate) began_after: Option<String>,
    pub(crate) earlier: Option<String>,
}

impl Transcript {
    fn apply(
        &mut self,
        operation: &protocol::TranscriptOperation,
        chief: &str,
        names: &Names,
    ) {
        // An operation on an item this window does not hold changes
        // nothing.
        let _ =
            transcript::apply(&mut self.items, operation, |item| {
                received_item(item.clone(), chief, names)
            });
        match operation {
            protocol::TranscriptOperation::Reset {} => {
                self.earlier = None;
                self.shape += 1;
            }
            protocol::TranscriptOperation::Add { .. }
            | protocol::TranscriptOperation::Close { .. }
            | protocol::TranscriptOperation::Remove { .. } => {
                self.shape += 1;
            }
            _ => {}
        }
    }

    /// A transcript built from received items.
    pub fn from_items(items: Vec<Item>) -> Self {
        Self {
            shape: items.len() as u64,
            items,
            ..Self::default()
        }
    }

    /// A transcript with an earlier-page cursor.
    pub fn with_earlier(mut self, earlier: Option<String>) -> Self {
        self.earlier = earlier;
        self
    }

    /// A transcript with its answering state set.
    pub fn with_answering(mut self, answering: bool) -> Self {
        self.answering = answering;
        self
    }

    /// The transcript's items in display order.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// The transcript item with a server id.
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|item| item.id == id)
    }

    /// A count of structural changes, unchanged while text grows.
    pub fn shape(&self) -> u64 {
        self.shape
    }

    /// The presence of an unfinished answer in the transcript.
    pub fn is_answering(&self) -> bool {
        self.answering
    }

    /// The last unqueued item when the answer under way was seen to
    /// begin, if it was.
    pub fn began_after(&self) -> Option<&str> {
        self.began_after.as_deref()
    }

    /// The cursor for a page before the displayed items.
    pub fn earlier(&self) -> Option<&str> {
        self.earlier.as_deref()
    }
}

/// A chat's pending work and latest status words.
#[derive(Component, Default, Clone, Debug)]
pub struct Status {
    /// Messages queued or running.
    pub pending: u64,
    /// Whether a chief's stop holds the queued turns.
    pub held: bool,
    /// Whether the earlier part of the conversation is being
    /// summarized.
    pub compacting: bool,
    /// The tokens the model's context holds, as last measured.
    pub context: Option<u64>,
    pub last: Option<(u64, String)>,
}

impl Status {
    /// The presence of running or queued work.
    pub fn is_working(&self) -> bool {
        self.pending > 0
    }
}

/// The server's received usage view.
#[derive(Component, Clone, Debug, PartialEq)]
pub struct Usage(pub protocol::UsageView);

impl Usage {
    /// The server's ready-made usage words.
    pub fn summary(&self) -> String {
        self.0.summary.clone()
    }

    /// The input and output tokens reported by the server.
    pub fn tokens(&self) -> u64 {
        self.0.input + self.0.output
    }
}

#[cfg(test)]
mod tests {
    use bevy_app::App;
    use hamlet_protocol::client as protocol;
    use hamlet_testing::realm::{agent, state};

    use super::{Chat, Entry, TalksTo, received_item};
    use crate::names::Names;
    use crate::outbox::Outbox;
    use crate::realm::{self, Left};
    use crate::{ClientPlugin, receive};

    fn app() -> App {
        let mut app = App::new();
        app.add_plugins(ClientPlugin { server: None });
        app
    }

    fn with(id: u64) -> protocol::ChatRef {
        protocol::ChatRef {
            with: protocol::AgentId(id),
        }
    }

    #[test]
    fn a_chat_added_and_removed_in_one_update_opens_and_closes_once()
    {
        let mut app = app();
        let chat = app.world_mut().spawn(Chat(with(2))).id();
        app.world_mut().despawn(chat);
        app.update();
        let sent = app
            .world_mut()
            .resource_mut::<Outbox>()
            .drain()
            .collect::<Vec<_>>();
        assert!(
            matches!(&sent[..], [protocol::ClientMessage::Open(open), protocol::ClientMessage::Close(close)] if open.chat == with(2) && close.chat == with(2)),
            "{sent:?}"
        );
    }

    #[test]
    fn notices_and_calls_name_the_agents_they_quote() {
        let names = Names::from_pairs(
            [("agent#59".to_string(), "Mira".to_string())],
            [],
        );
        let item = |kind: &str, text: &str, tool: Option<_>| {
            let mut item = serde_json::json!({
                "id": "i", "at": 0, "kind": kind, "text": text,
            });
            if let Some(tool) = tool {
                item["tool"] = tool;
            }
            serde_json::from_value::<protocol::Item>(item).unwrap()
        };
        let notice = received_item(
            item("notice", "agent#59 was erased.", None),
            "chief",
            &names,
        );
        assert!(matches!(
            notice.entry,
            Entry::Notice(text) if text == "Mira was erased."
        ));
        let call = |call: serde_json::Value| {
            let tool = serde_json::json!({
                "name": "x", "call": call, "summary": "end agent#59",
                "change": null, "exit": null, "failure": null,
                "ms": null,
            });
            match received_item(
                item("tool", "", Some(tool)),
                "chief",
                &names,
            )
            .entry
            {
                Entry::Tool { summary, .. } => summary,
                _ => unreachable!(),
            }
        };
        assert_eq!(
            call(serde_json::json!({"kind": "other"})),
            "end Mira"
        );
        // A command is shown as it was run.
        assert_eq!(
            call(
                serde_json::json!({"kind": "command", "command": "x"})
            ),
            "end agent#59"
        );
    }

    #[test]
    fn a_chat_watched_before_its_agent_arrives_talks_to_it_when_it_comes()
     {
        let mut app = app();
        let chat = app.world_mut().spawn(Chat(with(3))).id();
        let mut realm = state();
        receive(
            app.world_mut(),
            protocol::ServerMessage::State(realm.clone()),
        );
        assert!(app.world().get::<TalksTo>(chat).is_none());
        realm.agents.push(agent(3, "home", false));
        realm.revision += 1;
        receive(
            app.world_mut(),
            protocol::ServerMessage::State(realm),
        );
        let scout = realm::named(app.world(), "agent#3").unwrap();
        assert_eq!(
            app.world().get::<TalksTo>(chat),
            Some(&TalksTo(scout))
        );
        app.world_mut().entity_mut(scout).insert(Left);
        assert!(app.world().get::<TalksTo>(chat).is_none());
    }
}
