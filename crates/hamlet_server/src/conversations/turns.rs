//! What a runtime requests of the server during a turn: its prompt,
//! leave for each model call and the charge of it, and the end of the
//! turn.

use anyhow::{Context, Result};
use bevy_ecs::entity::Entity;
use diesel::prelude::*;
use hamlet_protocol::runtime::{Attempt, Selection, Usage};
use hamlet_store::Db;
use hamlet_store::ids::ConversationId;
use hamlet_store::schema::{attempt, usage};

use super::{inputs, models, tasks};
use crate::conversations::{self, Conversation};
use crate::core::Core;
use crate::providers::Providers;
use crate::realm::settings::EffectiveSettings;

/// The conversation `runtime` knows as `handle`.
pub(crate) fn conversation(
    db: &mut Db,
    runtime: &str,
    handle: &str,
) -> Result<Conversation> {
    conversations::by_handle(db, runtime, handle)?.with_context(
        || format!("{runtime} has no conversation {handle}"),
    )
}

impl Core<'_, '_> {
    /// The conversation the runtime `from` knows as `handle`.
    pub(crate) fn conversation_of(
        &mut self,
        from: Entity,
        handle: &str,
    ) -> Result<Conversation> {
        let runtime = self.runtimes.id(from)?;
        let db = self.realm.store().connection();
        conversation(db, &runtime, handle)
    }
}

/// Whether a model call may be made.
pub(crate) enum Admission {
    /// With this model and price.
    Allowed(Selection),
    /// A budget, a task's cap or an allowance is spent, in these
    /// words.
    Stopped(String),
}

/// Admits the model call `call` of `runtime`, once (S20), with the
/// model its agent runs now, unless what pays for it is spent (H8,
/// H12). Who pays is its task's payer.
pub(crate) fn allow(
    db: &mut Db,
    env: &EffectiveSettings,
    providers: &Providers,
    runtime: &str,
    call: &Attempt,
    at: i64,
) -> Result<Admission> {
    let conversation = conversation(db, runtime, &call.conversation)?;
    let choice = models::choose(
        db,
        &env.settings,
        &env.overrides,
        conversation.agent,
    )?;
    let task = match &call.submission {
        Some(submission) => {
            inputs::by_submission(db, conversation.id, submission)?
                .and_then(|i| i.task)
        }
        None => None,
    };
    let payer = match task {
        Some(task) => tasks::get(db, task)?.payer,
        None => tasks::payer_of(db, conversation.agent)?,
    };
    let charged = attempt::table
        .find((runtime, &call.key))
        .count()
        .get_result::<i64>(db)?
        > 0;
    if !charged
        && let Some(words) = crate::society::spend::stopped(
            db,
            conversation.agent,
            payer.as_ref(),
            at,
        )?
    {
        return Ok(Admission::Stopped(words));
    }
    if !charged
        && conversation.kind == conversations::Kind::Dream
        && let Some(task) = task
        && crate::society::spend::of_task(db, task)?.micros
            >= env.settings.dreams.cost
    {
        return Ok(Admission::Stopped(format!(
            "This dream has spent the {} a dream may.",
            crate::society::spend::money(env.settings.dreams.cost)
        )));
    }
    let selection = providers.select(
        db,
        &env.settings,
        choice.model,
        choice.effort,
        choice.fast,
    )?;
    let model = &selection.model;
    let price = &selection.price;
    diesel::insert_into(attempt::table)
        .values((
            attempt::runtime.eq(runtime),
            attempt::key.eq(&call.key),
            attempt::conversation.eq(conversation.id),
            attempt::agent.eq(conversation.agent),
            attempt::payer.eq(&payer),
            attempt::task.eq(task),
            attempt::provider.eq(&model.provider),
            attempt::model.eq(&model.id),
            attempt::price.eq(serde_json::to_string(price)?),
            attempt::at.eq(at),
        ))
        .on_conflict_do_nothing()
        .execute(db)?;
    Ok(Admission::Allowed(selection))
}

/// Charges what the call `key` of `runtime` used, once. Returns the
/// conversation that made the call, when it was allowed.
pub(crate) fn charge(
    db: &mut Db,
    runtime: &str,
    key: &str,
    used: &Usage,
    at: i64,
) -> Result<Option<ConversationId>> {
    let ordinal = usage::table
        .select(diesel::dsl::max(usage::ordinal))
        .first::<Option<i64>>(db)?
        .map_or(0, |last| last + 1);
    let micros = used.billed.unwrap_or(used.cost) * 1_000_000.0;
    diesel::insert_into(usage::table)
        .values((
            usage::runtime.eq(runtime),
            usage::key.eq(key),
            usage::ordinal.eq(ordinal),
            usage::input.eq(i64::try_from(used.input)?),
            usage::output.eq(i64::try_from(used.output)?),
            usage::cache_read.eq(i64::try_from(used.cache_read)?),
            usage::cache_write.eq(i64::try_from(used.cache_write)?),
            usage::micros.eq(micros.round().max(0.0) as i64),
            usage::ms.eq(i64::try_from(used.ms.unwrap_or(0))?),
            usage::estimated.eq(used.estimated_tokens.is_some()),
            usage::detail.eq(serde_json::to_string(used)?),
            usage::at.eq(at),
        ))
        .on_conflict_do_nothing()
        .execute(db)?;
    Ok(attempt::table
        .find((runtime, key))
        .select(attempt::conversation)
        .first(db)
        .optional()?)
}
