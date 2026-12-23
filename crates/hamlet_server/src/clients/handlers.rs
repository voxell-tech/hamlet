//! A client's requests, one system for each kind.

use anyhow::Result;
use bevy_app::{App, PreUpdate};
use bevy_ecs::message::{Message, Messages};
use bevy_ecs::schedule::IntoScheduleConfigs;
use bevy_ecs::schedule::common_conditions::on_message;
use bevy_ecs::system::{Commands, ResMut};
use bevy_log::{info, warn};
use hamlet_protocol::client::{
    self as protocol, ClientMessage, ReplyKind, RequestId,
    ServerMessage,
};
use hamlet_store::ids::AgentId;

use super::check::{failed, fault};
use super::commands::ChiefCommand;
use super::connection::{Event, Incoming};
use super::{Clients, Connections};
use crate::app::input::{AddHandler, InputOrigin, Sent};
use crate::core::Core;

pub(crate) fn plugin(app: &mut App) {
    app.add_message::<ClientEvent>()
        .add_message::<ClientConnected>()
        .add_systems(
            PreUpdate,
            (
                take_in_client_event
                    .run_if(on_message::<ClientEvent>),
                connect.run_if(on_message::<ClientConnected>),
            ),
        )
        .add_handler::<FromClient<protocol::Hello>, _>(
            welcomed_already::<protocol::Hello>,
        )
        .add_handler::<FromClient<protocol::Pair>, _>(
            welcomed_already::<protocol::Pair>,
        )
        .add_handler::<FromClient<protocol::Prove>, _>(prove_unasked)
        .add_handler::<FromClient<protocol::Close>, _>(close)
        .add_core_handler(open)
        .add_core_handler(compact)
        .add_core_handler(withdraw)
        .add_core_handler(steer_now)
        .add_core_handler(resume)
        .add_core_handler(retry)
        .add_core_handler(stop)
        .add_core_handler(answer)
        .add_core_handler(rewind)
        .add_core_handler(
            |core, client, project: protocol::ImportProject| {
                let words = core.import_project(&project)?;
                core.reply(client, &project.id, words)
            },
        )
        .add_core_handler(|core, client, edit: protocol::Edit| {
            core.edit(client, edit)
        })
        .add_core_handler(|core, client, put: protocol::PutImage| {
            let answer = core.put_image(client, put);
            core.answer(client, answer)
        })
        .add_core_handler(
            |core, client, part: protocol::PutImagePart| {
                let answer = core.put_image_part(client, part)?;
                core.answer(client, answer)
            },
        )
        .add_core_handler(|core, client, put: protocol::PutFile| {
            let answer = core.put_file(client, put)?;
            core.answer(client, answer)
        })
        .add_core_handler(
            |core, client, part: protocol::PutFilePart| {
                let answer = core.put_file_part(client, part)?;
                core.answer(client, answer)
            },
        )
        .add_core_handler(|core, client, say: protocol::Say| {
            core.say(client, say)
        })
        .add_core_handler(|core, client, read: ReadModels| {
            core.read_models(client, &read.id, read.refresh)
        })
        .add_core_handler(|core, client, read: protocol::Read| {
            core.read(client, read)
        })
        .add_core_handler(
            |core, client, moved: protocol::MoveWorktrees| {
                core.move_worktrees(client, &moved.id)
            },
        )
        .add_core_handler(|core, client, login: protocol::Login| {
            core.login(client, &login)
        })
        .add_core_handler(|core, client, check: protocol::Check| {
            core.check(client, &check)
        })
        .add_core_handler(
            |core, client, device: protocol::DeviceRequest| {
                core.device(client, device)
            },
        )
        .add_core_handler(|core, client, mcp: protocol::Mcp| {
            core.mcp(client, mcp)
        });
}

/// An event of a client's connection.
#[derive(Message)]
pub(crate) struct ClientEvent(pub Event);

/// A client connected.
#[derive(Message)]
pub(crate) struct ClientConnected(pub Incoming);

/// A request of the kind `M` from the client `from`.
pub(crate) type FromClient<M> = Sent<u64, M>;

/// A read of the model catalogue, fetched again when `refresh`.
pub(crate) struct ReadModels {
    id: RequestId,
    refresh: Option<bool>,
}

/// Reads what each connection did.
fn take_in_client_event(
    mut events: ResMut<Messages<ClientEvent>>,
    mut core: Core,
    mut origin: ResMut<InputOrigin>,
    mut commands: Commands,
) -> bevy_ecs::error::Result {
    events.drain().try_for_each(|ClientEvent(event)| {
        let (client, text) = match event {
            Event::Late(client) => {
                core.late(client);
                return Ok(());
            }
            Event::Gone(client) => {
                // Its device is no longer online.
                core.publish();
                // Its hooks and observers take what the client held,
                // and its uploads go with it.
                core.terminals.gone(client);
                core.clients.web.gone(client);
                if let Some(gone) = core.connections.entity(client) {
                    commands.entity(gone).despawn();
                }
                return Ok(());
            }
            // Its place among the connection's waiting messages frees
            // once its request is written.
            Event::Message(client, text, _place) => (client, text),
        };
        let Some(message) = core.checked(client, &text)? else {
            return Ok(());
        };
        *origin = InputOrigin::Client {
            client,
            request: message.id().cloned(),
        };
        crate::app::fault::panic_at("request");
        write(&mut commands, client, message);
        Ok(())
    })
}

/// A connection is an entity until it goes.
fn connect(
    mut connected: ResMut<Messages<ClientConnected>>,
    mut clients: ResMut<Clients>,
    mut commands: Commands,
) {
    for ClientConnected(incoming) in connected.drain() {
        commands.spawn(clients.accept(incoming));
    }
}

/// Writes `message` from `client` as a [`FromClient`] of its kind.
fn write(
    commands: &mut Commands,
    client: u64,
    message: ClientMessage,
) {
    fn to<M: Send + Sync + 'static>(
        commands: &mut Commands,
        client: u64,
        message: M,
    ) {
        commands.write_message(FromClient {
            from: client,
            message,
        });
    }
    match message {
        ClientMessage::Hello(m) => to(commands, client, m),
        ClientMessage::Say(say)
            if say.text.trim().starts_with('/') =>
        {
            to(commands, client, ChiefCommand(say));
        }
        ClientMessage::Open(m) => to(commands, client, m),
        ClientMessage::Close(m) => to(commands, client, m),
        ClientMessage::Compact(m) => to(commands, client, m),
        ClientMessage::Withdraw(m) => to(commands, client, m),
        ClientMessage::SteerNow(m) => to(commands, client, m),
        ClientMessage::Resume(m) => to(commands, client, m),
        ClientMessage::ImportProject(m) => to(commands, client, m),
        ClientMessage::Retry(m) => to(commands, client, m),
        ClientMessage::Stop(m) => to(commands, client, m),
        ClientMessage::Edit(m) => to(commands, client, m),
        ClientMessage::Answer(m) => to(commands, client, m),
        ClientMessage::PutImage(m) => to(commands, client, m),
        ClientMessage::PutImagePart(m) => to(commands, client, m),
        ClientMessage::PutFile(m) => to(commands, client, m),
        ClientMessage::PutFilePart(m) => to(commands, client, m),
        ClientMessage::Rewind(m) => to(commands, client, m),
        ClientMessage::Say(m) => to(commands, client, m),
        ClientMessage::Read(protocol::Read::Models {
            id,
            refresh,
        }) => {
            to(commands, client, ReadModels { id, refresh });
        }
        ClientMessage::Read(m) => to(commands, client, m),
        ClientMessage::MoveWorktrees(m) => to(commands, client, m),
        ClientMessage::Terminal(m) => to(commands, client, m),
        ClientMessage::Login(m) => to(commands, client, m),
        ClientMessage::Check(m) => to(commands, client, m),
        ClientMessage::Mcp(m) => to(commands, client, m),
        ClientMessage::WebWindow(m) => to(commands, client, m),
        ClientMessage::Web(m) => to(commands, client, m),
        ClientMessage::WebIde(m) => to(commands, client, m),
        ClientMessage::Pair(m) => to(commands, client, m),
        ClientMessage::Prove(m) => to(commands, client, m),
        ClientMessage::Device(m) => to(commands, client, m),
    }
}

/// A connection that said hello and says it, or pairs, again.
fn welcomed_already<M: Send + Sync + 'static>(
    mut received: ResMut<Messages<FromClient<M>>>,
    mut connections: Connections,
) {
    for FromClient { from, .. } in received.drain() {
        connections.send(
            from,
            fault(None, "This connection said hello already."),
        );
    }
}

/// A proof when no challenge waits for one: the connection was
/// welcomed already, or no hello asked for it.
fn prove_unasked(
    mut received: ResMut<Messages<FromClient<protocol::Prove>>>,
    mut connections: Connections,
) {
    for FromClient { from, .. } in received.drain() {
        connections.send(
            from,
            fault(None, "There is no challenge to answer."),
        );
    }
}

/// A chat watched from now on, with its last page.
fn open(
    core: &mut Core,
    client: u64,
    open: protocol::Open,
) -> Result<()> {
    let conversation = match core.watch_target(&open.chat)? {
        Ok(conversation) => conversation,
        Err(rejection) => {
            return core.reply(client, &open.id, Err(rejection));
        }
    };
    let transcript = core.transcript(
        conversation,
        &open.chat,
        open.before.as_deref(),
        Some(&open.id),
    )?;
    core.connections.watch(client, open.chat, conversation);
    core.answer(client, transcript)
}

fn close(
    mut received: ResMut<Messages<FromClient<protocol::Close>>>,
    mut connections: Connections,
) {
    for FromClient { from, message } in received.drain() {
        connections.unwatch(from, &message.chat);
    }
}

/// An agent's conversation summarized now, as when its context fills.
fn compact(
    core: &mut Core,
    client: u64,
    compact: protocol::Compact,
) -> Result<()> {
    let Some(agent) =
        core.reached(client, &compact.id, compact.to.0)?
    else {
        return Ok(());
    };
    let words = core.compact_chat(agent)?;
    core.reply(client, &compact.id, Ok(words))
}

/// The chief's own queued line taken back before its turn.
fn withdraw(
    core: &mut Core,
    client: u64,
    withdraw: protocol::Withdraw,
) -> Result<()> {
    let protocol::Withdraw { id, item, chat } = withdraw;
    let Some(agent) = core.reached(client, &id, chat.with.0)? else {
        return Ok(());
    };
    match core.withdraw_line(client, &id, agent, &item) {
        Ok(Some(words)) => {
            if let Err(refused) = &words {
                info!("withdraw of {item} refused: {refused}");
            }
            core.reply(client, &id, words)
        }
        Ok(None) => Ok(()),
        // A failure is told to the chief, not left unsaid.
        Err(error) => {
            warn!("withdraw of {item} failed: {error:#}");
            core.answer(
                client,
                fault(Some(&id), failed(format!("{error:#}"))),
            )
        }
    }
}

/// The chief's own queued line sent into the running turn now.
fn steer_now(
    core: &mut Core,
    client: u64,
    steer: protocol::SteerNow,
) -> Result<()> {
    let Some(agent) =
        core.reached(client, &steer.id, steer.chat.with.0)?
    else {
        return Ok(());
    };
    let words = core.steer_line(agent, &steer.item)?;
    core.reply(client, &steer.id, words)
}

/// The agent `asked` names, or every agent the chief reaches; none
/// when the request was answered with why not.
fn targets(
    core: &mut Core,
    client: u64,
    id: &RequestId,
    asked: Option<protocol::AgentId>,
) -> Result<Option<Vec<AgentId>>> {
    match asked {
        Some(agent) => Ok(core
            .reached(client, id, agent.0)?
            .map(|agent| vec![agent])),
        None => core.reachable().map(Some),
    }
}

/// The hold a stop put on an agent, or on every agent, ended.
fn resume(
    core: &mut Core,
    client: u64,
    resume: protocol::Resume,
) -> Result<()> {
    let Some(targets) =
        targets(core, client, &resume.id, resume.agent)?
    else {
        return Ok(());
    };
    let words = core.resume_agents(&targets)?;
    core.reply(client, &resume.id, Ok(words))
}

fn retry(
    core: &mut Core,
    client: u64,
    retry: protocol::Retry,
) -> Result<()> {
    let Some(agent) = core.reached(client, &retry.id, retry.to.0)?
    else {
        return Ok(());
    };
    let words = core.retry_turn(agent)?;
    core.reply(client, &retry.id, words)
}

fn stop(
    core: &mut Core,
    client: u64,
    stop: protocol::Stop,
) -> Result<()> {
    let Some(targets) = targets(core, client, &stop.id, stop.agent)?
    else {
        return Ok(());
    };
    let words = core.stop_turns(&targets)?;
    core.reply(client, &stop.id, Ok(words))
}

/// A chief's answer to what waits.
fn answer(
    core: &mut Core,
    client: u64,
    answer: protocol::Answer,
) -> Result<()> {
    let words = core.answer_wait(
        &answer.wait,
        &answer.choice,
        answer.text.as_deref(),
        answer.picks.as_deref(),
    )?;
    core.reply(client, &answer.id, words)
}

/// The chief's chat taken back to before one of its lines.
fn rewind(
    core: &mut Core,
    client: u64,
    rewind: protocol::Rewind,
) -> Result<()> {
    let Some(agent) =
        core.reached(client, &rewind.id, rewind.chat.with.0)?
    else {
        return Ok(());
    };
    match core.rewind_chat(agent, &rewind.item)? {
        Ok((text, images, files)) => {
            core.keep_images(&images);
            core.keep_files(&files);
            let reply = protocol::Reply {
                files,
                images,
                ..protocol::Reply::new(
                    rewind.id,
                    ReplyKind::Rewound,
                    text,
                )
            };
            core.answer(client, ServerMessage::Reply(reply))
        }
        Err(rejection) => {
            core.reply(client, &rewind.id, Err(rejection))
        }
    }
}
