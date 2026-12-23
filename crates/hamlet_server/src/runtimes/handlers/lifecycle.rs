//! The messages of a runtime's and its conversations' lifecycle.

use std::collections::BTreeMap;

use anyhow::Result;
use bevy_app::App;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::system::ResMut;
use bevy_log::warn;
use hamlet_protocol::runtime::{
    self, AdmittedStatus, ServerMessage, SettledStatus,
};

use super::FromRuntime;
use crate::app::input::AddHandler;
use crate::conversations::inputs::{self, Resend, Status};
use crate::conversations::{self, compaction, imports, items};
use crate::core::Core;
use crate::runtimes::Pending;
use crate::society::rejection::Rejection;

pub(crate) fn plugin(app: &mut App) {
    app.add_core_handler(hello)
        .add_core_handler(created)
        .add_core_handler(admitted)
        .add_core_handler(settled)
        .add_core_handler(kept)
        .add_handler::<FromRuntime<runtime::Live>, _>(live)
        .add_core_handler(cancelled)
        .add_core_handler(withdrawn)
        .add_core_handler(configured);
}

/// A runtime started: taken on and sent what it is owed, or rejected
/// for good (S24).
fn hello(
    core: &mut Core,
    from: Entity,
    hello: runtime::Hello,
) -> Result<()> {
    let rejection = core.runtimes.hello(
        core.realm.store().connection(),
        from,
        &hello,
    )?;
    let re = hello.id;
    match rejection {
        Some(words) => {
            warn!("{words}");
            core.runtimes.send(from, |v, id| {
                ServerMessage::Rejected(runtime::Rejected {
                    id,
                    re,
                    v,
                    words,
                })
            });
        }
        None => {
            let tools = core.tools.catalogue.0.clone();
            core.runtimes.send(from, |v, id| {
                ServerMessage::Welcome(runtime::Welcome {
                    id,
                    re,
                    tools,
                    v,
                    windows: BTreeMap::new(),
                })
            });
            core.flush_one(from, Resend::Unended)?;
            core.describe_providers()?;
            core.send_providers()?;
        }
    }
    Ok(())
}

/// A conversation was made or forked: its handle is kept.
fn created(
    core: &mut Core,
    from: Entity,
    created: runtime::Created,
) -> Result<()> {
    core.changed.runtime_answered = true;
    if let Some((_, Pending::Create(conversation))) =
        core.runtimes.reply(&created.re)
    {
        let db = core.realm.store().connection();
        let (adapter, version) = core.runtimes.versions(db, from)?;
        conversations::bound(
            db,
            conversation,
            &created.conversation,
            &adapter,
            &version,
        )?;
        // Its watchers held the entries it began with, which
        // the runtime keeps under its own ids now.
        if imports::made(db, conversation)? {
            core.live.remove(&conversation);
            core.retell(conversation)?;
        }
    }
    Ok(())
}

/// An input was admitted, and may have ended there.
fn admitted(
    core: &mut Core,
    _: Entity,
    admitted: runtime::Admitted,
) -> Result<()> {
    core.changed.runtime_answered = true;
    let Some((_, Pending::Submit(conversation, request))) =
        core.runtimes.reply(&admitted.re)
    else {
        return Ok(());
    };
    let status = match admitted.status {
        AdmittedStatus::Queued => Status::Queued,
        AdmittedStatus::Placed => Status::Placed,
        AdmittedStatus::Done => Status::Done,
        AdmittedStatus::Unanswered => Status::Unanswered,
    };
    let detail = admitted.detail.map(|d| d.to_string());
    let ended = inputs::admitted(
        core.realm.store().connection(),
        conversation,
        &request,
        &admitted.submission,
        status,
        admitted.reason.as_deref(),
        detail.as_deref(),
    )?;
    core.changed.queues.insert(conversation);
    if ended {
        core.input_ended(conversation, &request);
    }
    Ok(())
}

/// An input admitted before ended.
fn settled(
    core: &mut Core,
    from: Entity,
    settled: runtime::Settled,
) -> Result<()> {
    let conversation =
        core.conversation_of(from, &settled.conversation)?;
    let db = core.realm.store().connection();
    let status = match settled.status {
        SettledStatus::Done => Status::Done,
        SettledStatus::Unanswered => Status::Unanswered,
    };
    let detail = settled.detail.map(|d| d.to_string());
    if inputs::settled(
        db,
        conversation.id,
        &settled.request,
        status,
        settled.reason.as_deref(),
        detail.as_deref(),
    )? {
        core.changed.queues.insert(conversation.id);
        core.input_ended(conversation.id, &settled.request);
    }
    Ok(())
}

/// An item of a transcript was kept, once, and its watchers see it.
fn kept(
    core: &mut Core,
    from: Entity,
    kept: runtime::Kept,
) -> Result<()> {
    let conversation =
        core.conversation_of(from, &kept.conversation)?;
    let db = core.realm.store().connection();
    if !items::keep(db, conversation.id, &kept.item)? {
        return Ok(());
    }
    // A line the runtime held queued, steering the turn or
    // behind it, waited until now.
    if let Some(request) = &kept.item.request
        && inputs::placed(db, conversation.id, request)?
    {
        core.changed.queues.insert(conversation.id);
    }
    let loaded = core.live.contains_key(&conversation.id);
    let live = core.live(conversation.id)?;
    // A fold read now already holds the entry.
    if loaded {
        live.fold.entry(&kept.item)?;
        live.activity.kept(&kept.item);
    }
    if !core.connections.watching(conversation.id).is_empty() {
        core.stream(conversation.id)?;
    }
    core.publish_activity(conversation.agent);
    Ok(())
}

/// A turn's current doing, for its watchers and the realm's state.
fn live(
    mut heard: ResMut<Messages<FromRuntime<runtime::Live>>>,
    mut core: Core,
    mut compactions: ResMut<compaction::Compactions>,
) -> bevy_ecs::error::Result {
    heard.drain().try_for_each(
        |FromRuntime {
             from,
             message: running,
         }| {
            let conversation =
                core.conversation_of(from, &running.conversation)?;
            core.follow_context(
                &mut compactions,
                &conversation,
                &running,
            )?;
            // The size of a conversation at rest that is not in
            // memory waits beside it, so no transcript is read for
            // it.
            let resting = !running.running
                && running.pending == 0
                && running.partial.is_none()
                && !running.compacting;
            if resting && !core.live.contains_key(&conversation.id) {
                if let Some(context) = running.context {
                    core.measured.insert(conversation.id, context);
                }
                return Ok(());
            }
            let secrets = core.credentials.secrets();
            let live = core.live(conversation.id)?;
            live.fold.live(&running, &secrets);
            live.activity.live(
                running.running,
                running.pending,
                running.partial.as_ref(),
            );
            core.stream(conversation.id)?;
            core.publish_activity(conversation.agent);
            Ok(())
        },
    )
}

/// A cancel was acknowledged: later inputs may go to the runtime.
fn cancelled(
    core: &mut Core,
    _: Entity,
    cancelled: runtime::Cancelled,
) -> Result<()> {
    core.changed.runtime_answered = true;
    if let Some((_, Pending::Cancel(conversation))) =
        core.runtimes.reply(&cancelled.re)
    {
        conversations::set_cancelling(
            core.realm.store().connection(),
            conversation,
            false,
        )?;
    }
    Ok(())
}

/// A steering line a chief took back was answered: taken back from
/// the runtime's inbox, or already read.
fn withdrawn(
    core: &mut Core,
    _runtime: Entity,
    withdrawn: runtime::Withdrawn,
) -> Result<()> {
    core.changed.runtime_answered = true;
    let Some((
        _,
        Pending::Withdraw {
            conversation,
            request,
            client,
            reply: asked,
        },
    )) = core.runtimes.reply(&withdrawn.re)
    else {
        return Ok(());
    };
    let answer = match withdrawn.how {
        runtime::WithdrawnHow::Withdrawn => {
            let db = core.realm.store().connection();
            let ended = inputs::settled(
                db,
                conversation,
                &request,
                Status::Unanswered,
                Some("withdrawn"),
                None,
            )?;
            core.changed.queues.insert(conversation);
            if ended {
                core.input_ended(conversation, &request);
            }
            core.settle_said(conversation, &request);
            Ok(String::new())
        }
        runtime::WithdrawnHow::Placed => Err(Rejection::AlreadyRead),
        runtime::WithdrawnHow::Ended
        | runtime::WithdrawnHow::Unknown => Err(Rejection::NotQueued),
    };
    core.reply(client, &asked, answer)?;
    Ok(())
}

/// A conversation's tools were told.
fn configured(
    core: &mut Core,
    _: Entity,
    configured: runtime::Configured,
) -> Result<()> {
    core.changed.runtime_answered = true;
    if let Some((_, Pending::Configure(conversation, told))) =
        core.runtimes.reply(&configured.re)
    {
        conversations::told_tools(
            core.realm.store().connection(),
            conversation,
            &told,
        )?;
    }
    Ok(())
}
