//! The chief's terminal requests.

use bevy_ecs::error::Result;
use bevy_ecs::message::Messages;
use bevy_ecs::system::ResMut;
use hamlet_os::process::pty::Size;
use hamlet_protocol::client::{
    Reply, ReplyKind, RequestId, ServerMessage,
    Terminal as TerminalRequest,
};

use super::screen::lock;
use super::shell::{Key, open};
use crate::calls::tool_runs::Cancelled;
use crate::clients::handlers::FromClient;
use crate::core::Core;

/// Answers the chief's terminal requests from the clients.
pub(super) fn answer_requests(
    mut received: ResMut<Messages<FromClient<TerminalRequest>>>,
    mut core: Core,
) -> Result {
    received
        .drain()
        .try_for_each(|FromClient { client, request }| {
            answer_request(&mut core, client, request)
        })
}

/// Answers the chief's terminal request from `client`.
fn answer_request(
    core: &mut Core<'_, '_>,
    client: u64,
    request: TerminalRequest,
) -> Result {
    let answers = match request {
        TerminalRequest::Open { cols, id, rows } => {
            let terminal = open(core, Size { rows, cols });
            let answer =
                core.terminals.watch(client, &terminal, Some(&id));
            core.publish();
            answer.into_iter().collect()
        }
        TerminalRequest::Input { data, terminal } => {
            core.terminals.type_in(&terminal, data.into_bytes());
            Vec::new()
        }
        TerminalRequest::Resize {
            cols,
            rows,
            terminal,
        } => {
            let size = Size { rows, cols };
            if let Some(open) = core.terminals.open.get_mut(&terminal)
            {
                open.view.rows = size.rows;
                open.view.cols = size.cols;
                lock(&open.screen).resize(size);
                if let Some(keys) = &open.keys {
                    let _ = keys.send(Key::Resize(size));
                }
            }
            Vec::new()
        }
        TerminalRequest::Watch { id, terminal } => {
            match core.terminals.watch(client, &terminal, Some(&id)) {
                Some(output) => vec![output],
                None => vec![said(&id, Err(gone(&terminal)))],
            }
        }
        TerminalRequest::Unwatch { terminal } => {
            if let Some(open) = core.terminals.open.get_mut(&terminal)
            {
                open.watchers.remove(&client);
            }
            Vec::new()
        }
        TerminalRequest::Close { id, terminal } => {
            let result = if core.terminals.close(&terminal) {
                Ok("Closed.".into())
            } else {
                Err(gone(&terminal))
            };
            core.publish();
            vec![said(&id, result)]
        }
        TerminalRequest::Cancel { call, id, terminal } => {
            let result = cancel_call(core, &terminal, &call);
            core.publish();
            vec![said(&id, result)]
        }
        TerminalRequest::Rename { id, name, terminal } => {
            let name = name.trim();
            let result = if name.is_empty() {
                Err("A terminal needs a name.".into())
            } else if core.terminals.rename(&terminal, name) {
                Ok("Renamed.".into())
            } else {
                Err(gone(&terminal))
            };
            core.publish();
            vec![said(&id, result)]
        }
    };
    for answer in answers {
        core.answer(client, answer)?;
    }
    Ok(())
}

/// Cancels shell call `call` of the commands terminal `terminal`
/// (C25b).
fn cancel_call(
    core: &mut Core<'_, '_>,
    terminal: &str,
    call: &str,
) -> Result<String, String> {
    let Some(open) = core.terminals.open.get(terminal) else {
        return Err(gone(terminal));
    };
    let Some(agent) = open.view.agent else {
        return Err(
            "Only an agent's commands can be cancelled.".into()
        );
    };
    if !lock(&open.screen).calls.iter().any(|kept| kept == call) {
        return Err("That command has already ended.".into());
    }
    let agent = hamlet_store::ids::AgentId(
        i64::try_from(agent.0).map_err(|e| e.to_string())?,
    );
    match core.cancel_run(agent, call) {
        Ok(Cancelled::Done) => Ok("Cancelled.".into()),
        Ok(Cancelled::Over) => Err("That command has finished and \
                                    is being wrapped up."
            .into()),
        Ok(Cancelled::Unknown) => {
            // A call no run holds is not running: clear it.
            if let Some(feed) =
                core.terminals.feed(terminal, &core.inputs)
            {
                feed.ended_run(call, None);
            }
            Err("That command has already ended.".into())
        }
        Err(error) => Err(format!("{error:#}")),
    }
}

/// The reply to request `id`: a notice, or an error in words.
fn said(
    id: &RequestId,
    result: Result<String, String>,
) -> ServerMessage {
    let (kind, text) = match result {
        Ok(text) => (ReplyKind::Notice, text),
        Err(text) => (ReplyKind::Error, text),
    };
    ServerMessage::Reply(Reply {
        file: None,
        files: Vec::new(),
        image: None,
        images: Vec::new(),
        to: id.clone(),
        kind,
        text,
        upload: None,
    })
}

fn gone(terminal: &str) -> String {
    format!("There is no terminal `{terminal}`.")
}
