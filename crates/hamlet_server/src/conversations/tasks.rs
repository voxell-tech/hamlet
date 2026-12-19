//! Tasks (H12): what a chief's line, a retry, a reflection, an
//! errand, a dream or a worker starts, followed by every message and
//! turn it causes.

use anyhow::{Context, Result};
use diesel::deserialize::FromSqlRow;
use diesel::expression::AsExpression;
use diesel::prelude::*;
use diesel::sql_types::Text;
use hamlet_store::Db;
use hamlet_store::ids::{AgentId, ChiefId, HamletId, TaskId};
use hamlet_store::schema::{conversation, input, task};
use serde::{Deserialize, Serialize};
use strum::{Display, EnumString, IntoStaticStr};

use super::inputs::{State, Status};
use crate::realm::change::Change;
use crate::society::agents::{self, AgentKind};
use crate::society::{hamlet_agents, workers};

#[derive(
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    Serialize,
    Deserialize,
    AsExpression,
    FromSqlRow,
    IntoStaticStr,
    EnumString,
    Display,
)]
#[serde(rename_all = "kebab-case")]
#[strum(serialize_all = "kebab-case")]
#[diesel(sql_type = Text)]
pub(crate) enum Origin {
    Chief,
    Retry,
    Reflection,
    Errand,
    Dream,
    Worker,
    Notice,
    /// A watch ended and woke its agent.
    Watch,
}
hamlet_store::named_text!(Origin);

#[derive(Clone, Debug, PartialEq, Queryable, Selectable)]
#[diesel(table_name = task)]
pub(crate) struct Task {
    pub id: TaskId,
    pub origin: Origin,
    pub agent: AgentId,
    /// The chief overseeing it, who answers its questions (H10).
    pub chief: Option<ChiefId>,
    /// The hamlet that pays for it; the realm when `None`.
    pub payer: Option<HamletId>,
    pub at: i64,
    /// A chief's instruction, as typed.
    pub text: Option<String>,
    pub done_at: Option<i64>,
}

/// Starts a task of `origin` at `agent`, paid for where the agent
/// works.
pub(crate) fn mint(
    cx: &mut Change<'_>,
    origin: Origin,
    agent: AgentId,
    chief: Option<ChiefId>,
    text: Option<&str>,
) -> Result<TaskId> {
    let payer = payer_of(cx.db, agent)?;
    Ok(diesel::insert_into(task::table)
        .values((
            task::origin.eq(origin),
            task::agent.eq(agent),
            task::chief.eq(chief),
            task::payer.eq(&payer),
            task::at.eq(cx.at),
            task::text.eq(text),
        ))
        .returning(task::id)
        .get_result(cx.db)?)
}

/// The hamlet that pays for what `agent` does on its own account: a
/// hamlet agent's hamlet, a worker's starter's, and the realm for the
/// Hand.
pub(crate) fn payer_of(
    db: &mut Db,
    agent: AgentId,
) -> Result<Option<HamletId>> {
    let found = agents::get(db, agent)?;
    Ok(match found.kind {
        AgentKind::Hand => None,
        AgentKind::Hamlet => {
            Some(hamlet_agents::get(db, agent)?.hamlet)
        }
        AgentKind::Worker => workers::get(db, agent)?.hamlet,
    })
}

pub(crate) fn get(db: &mut Db, id: TaskId) -> Result<Task> {
    task::table
        .find(id)
        .select(Task::as_select())
        .first(db)
        .optional()?
        .with_context(|| format!("no task {id}"))
}

/// Marks the chief's instruction `id` answered.
pub(crate) fn done(db: &mut Db, id: TaskId, at: i64) -> Result<()> {
    diesel::update(
        task::table.find(id).filter(task::done_at.is_null()),
    )
    .set(task::done_at.eq(at))
    .execute(db)?;
    Ok(())
}

/// The latest instructions chiefs gave `agent`, newest first.
pub(crate) fn instructions(
    db: &mut Db,
    agent: AgentId,
    most: i64,
) -> Result<Vec<Task>> {
    Ok(task::table
        .filter(task::agent.eq(agent))
        .filter(task::origin.eq(Origin::Chief))
        .order(task::id.desc())
        .limit(most)
        .select(Task::as_select())
        .load(db)?)
}

/// Whether a parent may not end or merge `agent` at `at` (H7): an
/// input of a chief's task is still to end in one of its
/// conversations, or a chief's instruction it worked on is unanswered
/// or was answered less than `minutes` ago.
pub(crate) fn protects(
    db: &mut Db,
    agent: AgentId,
    at: i64,
    minutes: i64,
) -> Result<bool> {
    let working = input::table
        .inner_join(conversation::table)
        .inner_join(task::table)
        .filter(conversation::agent.eq(agent))
        .filter(task::chief.is_not_null())
        .filter(input::state.ne(State::Dropped))
        .filter(
            input::status.is_null().or(input::status
                .ne(Status::Done)
                .and(input::status.ne(Status::Unanswered))),
        )
        .count()
        .get_result::<i64>(db)?;
    if working > 0 || minutes <= 0 {
        return Ok(working > 0);
    }
    let since = at - crate::app::clock::minutes(minutes);
    let recent = input::table
        .inner_join(conversation::table)
        .inner_join(task::table)
        .filter(conversation::agent.eq(agent))
        .filter(task::origin.eq(Origin::Chief))
        .filter(task::done_at.is_null().or(task::done_at.gt(since)))
        .count()
        .get_result::<i64>(db)?;
    Ok(recent > 0)
}
