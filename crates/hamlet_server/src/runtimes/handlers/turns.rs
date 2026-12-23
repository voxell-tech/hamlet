//! The messages of a running turn: its tool calls, its prompt, the
//! ruling on each model call and its usage, its answer, and values
//! given back with their secrets taken out. A tool call's request
//! awaits the workspace, so it goes to the calls.

use anyhow::Result;
use bevy_app::App;
use bevy_ecs::entity::Entity;
use bevy_ecs::message::Messages;
use bevy_ecs::system::{Res, ResMut};
use hamlet_protocol::runtime::{self, ServerMessage};
use hamlet_store::ids::Actor;

use super::FromRuntime;
use crate::app::clock;
use crate::app::input::AddHandler;
use crate::conversations::turns::{self, Admission};
use crate::conversations::{self, verdicts};
use crate::core::Core;
use crate::providers::FAUX;
use crate::realm::credentials::Credentials;
use crate::runtimes::Runtimes;

pub(crate) fn plugin(app: &mut App) {
    // A tool call's permission is checked before it is kept as begun,
    // and it is carried out once under its key.
    app.add_core_handler(|core, from, call: runtime::Allow| {
        core.allow_call(from, call)
    })
    .add_core_handler(|core, from, call: runtime::Operation| {
        core.operation(from, call)
    })
    .add_core_handler(prompt)
    .add_core_handler(attempt)
    .add_core_handler(usage)
    .add_core_handler(yielded)
    .add_handler::<FromRuntime<runtime::Scrub>, _>(scrub);
}

/// The prompt of a conversation's next call, or what it waits for
/// first.
fn prompt(
    core: &mut Core,
    from: Entity,
    prompt: runtime::Prompt,
) -> Result<()> {
    let conversation =
        core.conversation_of(from, &prompt.conversation)?;
    let re = prompt.id.clone();
    if let Some((key, words)) =
        core.before_prompt(&conversation, prompt.input.as_deref())?
    {
        core.runtimes.send(from, |v, id| {
            ServerMessage::Waiting(runtime::Waiting {
                id,
                key,
                re,
                v,
                words,
            })
        });
        return Ok(());
    }
    let sections = core.prompt(&conversation)?;
    core.runtimes.send(from, |v, id| {
        ServerMessage::Sections(runtime::Sections {
            id,
            re,
            sections,
            v,
        })
    });
    Ok(())
}

/// The ruling on a model call: it goes on or stops, and with which
/// model and credential.
fn attempt(
    core: &mut Core,
    from: Entity,
    attempt: runtime::Attempt,
) -> Result<()> {
    let runtime = core.runtimes.id(from)?;
    let at = clock::now();
    let admission = turns::allow(
        core.realm.store().connection(),
        &core.env,
        &core.providers,
        &runtime,
        &attempt,
        at,
    )?;
    let re = attempt.id;
    match admission {
        Admission::Allowed(selection) => {
            let provider = selection.model.provider.clone();
            core.leases.grant(from, &attempt.key, &provider);
            let conversation =
                core.conversation_of(from, &attempt.conversation)?;
            core.live(conversation.id)?.activity.attempted();
            core.publish_activity(conversation.agent);
            let serving = core
                .env
                .settings
                .provider()
                .unwrap_or_default()
                .to_owned();
            let credential = (provider != FAUX)
                .then(|| core.credentials.model(&provider, &serving))
                .flatten()
                .map(crate::realm::credentials::pack)
                .transpose()?;
            core.runtimes.send(from, |v, id| {
                ServerMessage::Allowance(runtime::Allowance {
                    credential,
                    id,
                    re,
                    selection,
                    v,
                })
            });
        }
        Admission::Stopped(words) => {
            let notice = Some(
                conversations::marks::Mark::Notice {
                    text: words.clone(),
                    at,
                }
                .wire(),
            );
            core.runtimes.send(from, |v, id| {
                ServerMessage::Stopped(runtime::Stopped {
                    id,
                    notice,
                    re,
                    v,
                    words,
                })
            });
        }
    }
    Ok(())
}

/// A model call's usage, charged once.
fn usage(
    core: &mut Core,
    from: Entity,
    report: runtime::UsageReport,
) -> Result<()> {
    let runtime = core.runtimes.id(from)?;
    core.leases.finish(from, &report.key);
    let charged = turns::charge(
        core.realm.store().connection(),
        &runtime,
        &report.key,
        &report.usage,
        clock::now(),
    )?;
    if let Some(conversation) = charged {
        core.stream_usage(conversation)?;
        core.publish();
    }
    let re = report.id;
    core.runtimes.send(from, |v, id| {
        ServerMessage::Charged(runtime::Charged { id, re, v })
    });
    Ok(())
}

/// A turn's answer, ruled on.
fn yielded(
    core: &mut Core,
    from: Entity,
    answer: runtime::Yield,
) -> Result<()> {
    let conversation =
        core.conversation_of(from, &answer.conversation)?;
    let ruled = core.change(Actor::Realm, |cx, _| {
        verdicts::rule(cx, &conversation, &answer)
    })?;
    let re = answer.id;
    core.runtimes.send(from, |v, id| {
        ServerMessage::Verdict(runtime::Verdict {
            compact: ruled.compact.then_some(true),
            id,
            notice: ruled.notice,
            re,
            v,
            words: ruled.words,
        })
    });
    Ok(())
}

/// A value given back with every secret taken out.
fn scrub(
    mut heard: ResMut<Messages<FromRuntime<runtime::Scrub>>>,
    credentials: Res<Credentials>,
    mut runtimes: Runtimes,
) {
    for FromRuntime {
        from,
        message: scrub,
    } in heard.drain()
    {
        let mut value = scrub.value;
        credentials.scrub(&mut value);
        let re = scrub.id;
        runtimes.send(from, |v, id| {
            ServerMessage::Scrubbed(runtime::Scrubbed {
                id,
                re,
                v,
                value,
            })
        });
    }
}
