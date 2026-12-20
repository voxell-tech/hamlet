//! What every agent has, whatever its kind: when it came, the harness
//! of its new conversations, and how it ended.

use anyhow::{Context, Result};
use diesel::deserialize::FromSqlRow;
use diesel::expression::AsExpression;
use diesel::prelude::*;
use diesel::sql_types::Text;
use hamlet_protocol::client::ItemEvent;
use hamlet_store::Db;
use hamlet_store::ids::{Actor, AgentId};
use hamlet_store::schema::{agent, hand, permission_grant, worker};
use serde::{Deserialize, Serialize};
use strum::{Display, EnumString, IntoStaticStr};

use super::hamlet_agents;
use crate::realm::change::{Change, Done, done};

/// The harness an agent's conversations run in unless it is given
/// another.
pub(crate) const HARNESS: &str = "pi";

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
pub(crate) enum AgentKind {
    Hand,
    Hamlet,
    Worker,
}
hamlet_store::named_text!(AgentKind);

/// How an agent ended.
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
pub(crate) enum EndHow {
    /// A parent or a chief ended the agent.
    Ended,
    /// The agent was merged into another.
    Merged,
    /// Its profile left the Hall.
    Profile,
    /// Its hamlet was removed.
    Hamlet,
    /// The worker answered its task.
    Answered,
    /// The worker's task failed.
    Failed,
    /// The worker was stopped.
    Stopped,
}
hamlet_store::named_text!(EndHow);

/// How hard an agent's model thinks (H29a), weakest first.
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
pub(crate) enum Effort {
    Off,
    Minimal,
    Low,
    Medium,
    High,
    #[serde(rename = "xhigh")]
    #[strum(serialize = "xhigh")]
    XHigh,
    Max,
}
hamlet_store::named_text!(Effort);

impl Effort {
    /// Every effort, weakest first.
    pub const ALL: [Self; 7] = [
        Self::Off,
        Self::Minimal,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::XHigh,
        Self::Max,
    ];

    /// The effort as the protocols carry it.
    pub fn wire(self) -> agent_runtime_protocol::Effort {
        match self {
            Self::Off => agent_runtime_protocol::Effort::Off,
            Self::Minimal => agent_runtime_protocol::Effort::Minimal,
            Self::Low => agent_runtime_protocol::Effort::Low,
            Self::Medium => agent_runtime_protocol::Effort::Medium,
            Self::High => agent_runtime_protocol::Effort::High,
            Self::XHigh => agent_runtime_protocol::Effort::XHigh,
            Self::Max => agent_runtime_protocol::Effort::Max,
        }
    }

    /// The effort the protocols name.
    pub fn of(wire: agent_runtime_protocol::Effort) -> Self {
        match wire {
            agent_runtime_protocol::Effort::Off => Self::Off,
            agent_runtime_protocol::Effort::Minimal => Self::Minimal,
            agent_runtime_protocol::Effort::Low => Self::Low,
            agent_runtime_protocol::Effort::Medium => Self::Medium,
            agent_runtime_protocol::Effort::High => Self::High,
            agent_runtime_protocol::Effort::XHigh => Self::XHigh,
            agent_runtime_protocol::Effort::Max => Self::Max,
        }
    }

    /// The effort among `supported` nearest to this one, looking up
    /// first and then down; this one when `supported` is empty.
    pub fn clamped(self, supported: &[Self]) -> Self {
        let at = self as usize;
        Self::ALL[at..]
            .iter()
            .chain(Self::ALL[..at].iter().rev())
            .find(|e| supported.contains(e))
            .copied()
            .unwrap_or(self)
    }
}

impl EndHow {
    /// The words for an agent that ended this way.
    pub fn words(&self) -> &'static str {
        match self {
            Self::Ended => "it was ended",
            Self::Merged => "it was merged into another agent",
            Self::Profile => "its profile left the Hall",
            Self::Hamlet => "its hamlet was removed",
            Self::Answered => "it answered its task",
            Self::Failed => "its task failed",
            Self::Stopped => "it was stopped",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Queryable, Selectable)]
#[diesel(table_name = agent)]
pub(crate) struct Agent {
    pub id: AgentId,
    pub kind: AgentKind,
    pub since: i64,
    pub harness: String,
    pub effort: Option<Effort>,
    pub fast: bool,
    pub ended_at: Option<i64>,
    pub ended_by: Option<Actor>,
    pub ended_how: Option<EndHow>,
    pub ended_reason: Option<String>,
    pub erased: bool,
}

impl Agent {
    pub fn is_living(&self) -> bool {
        self.ended_at.is_none()
    }
}

pub(crate) fn make(
    cx: &mut Change<'_>,
    kind: AgentKind,
) -> Result<AgentId> {
    let id = diesel::insert_into(agent::table)
        .values((
            agent::kind.eq(kind),
            agent::since.eq(cx.at),
            agent::harness.eq(HARNESS),
        ))
        .returning(agent::id)
        .get_result(cx.db)?;
    cx.touched.agents.insert(id);
    Ok(id)
}

pub(crate) fn find(
    db: &mut Db,
    id: AgentId,
) -> Result<Option<Agent>> {
    Ok(agent::table
        .find(id)
        .select(Agent::as_select())
        .first(db)
        .optional()?)
}

pub(crate) fn get(db: &mut Db, id: AgentId) -> Result<Agent> {
    find(db, id)?.with_context(|| format!("no agent {id}"))
}

/// Chooses how hard the living agent `id` thinks, or lets it follow
/// the realm's setting again when `None`.
pub(crate) fn set_effort(
    cx: &mut Change<'_>,
    id: AgentId,
    effort: Option<Effort>,
) -> Done<()> {
    done!(hamlet_agents::require_living(cx.db, id));
    diesel::update(agent::table.find(id))
        .set(agent::effort.eq(effort))
        .execute(cx.db)?;
    cx.touched.agents.insert(id);
    Ok(Ok(()))
}

/// Turns the provider's fast tier on or off for the living agent
/// `id`.
pub(crate) fn set_fast(
    cx: &mut Change<'_>,
    id: AgentId,
    fast: bool,
) -> Done<()> {
    done!(hamlet_agents::require_living(cx.db, id));
    let was = get(cx.db, id)?.fast;
    diesel::update(agent::table.find(id))
        .set(agent::fast.eq(fast))
        .execute(cx.db)?;
    if was != fast {
        crate::conversations::chats::event(
            cx,
            id,
            ItemEvent::Fast { on: fast },
        )?;
    }
    cx.touched.agents.insert(id);
    Ok(Ok(()))
}

/// Chooses the model of the living agent `id`, or its hamlet's or the
/// realm's default when `None` (H29).
pub(crate) fn set_model(
    cx: &mut Change<'_>,
    id: AgentId,
    model: Option<&str>,
    reason: &str,
) -> Done<()> {
    let found = get(cx.db, id)?;
    match found.kind {
        AgentKind::Hamlet => {
            hamlet_agents::set_model(cx, id, model, reason)
        }
        AgentKind::Hand => {
            diesel::update(hand::table)
                .set(hand::model.eq(model))
                .execute(cx.db)?;
            cx.touched.agents.insert(id);
            Ok(Ok(()))
        }
        AgentKind::Worker => {
            done!(hamlet_agents::require_living(cx.db, id));
            diesel::update(worker::table.find(id))
                .set(worker::model.eq(model))
                .execute(cx.db)?;
            cx.touched.agents.insert(id);
            Ok(Ok(()))
        }
    }
}

/// Every agent of a hamlet, living or ended, oldest first.
pub(crate) fn all_hamlet_agents(db: &mut Db) -> Result<Vec<AgentId>> {
    Ok(agent::table
        .filter(agent::kind.eq(AgentKind::Hamlet))
        .order(agent::id)
        .select(agent::id)
        .load(db)?)
}

/// Every living agent, oldest first.
pub(crate) fn living(db: &mut Db) -> Result<Vec<AgentId>> {
    Ok(agent::table
        .filter(agent::ended_at.is_null())
        .order(agent::id)
        .select(agent::id)
        .load(db)?)
}

/// Ends the agent `id`: what waited on it lapses and what it was
/// granted is taken back (H28).
pub(crate) fn end(
    cx: &mut Change<'_>,
    id: AgentId,
    how: EndHow,
    reason: &str,
) -> Result<()> {
    diesel::update(agent::table.find(id))
        .set((
            agent::ended_at.eq(cx.at),
            agent::ended_by.eq(cx.actor),
            agent::ended_how.eq(how),
            agent::ended_reason.eq(reason),
        ))
        .execute(cx.db)?;
    diesel::update(
        permission_grant::table
            .filter(permission_grant::agent.eq(id))
            .filter(permission_grant::revoked_at.is_null()),
    )
    .set((
        permission_grant::revoked_at.eq(cx.at),
        permission_grant::revoked_by.eq(Actor::Realm),
    ))
    .execute(cx.db)?;
    super::oversight::lapse(cx, id, super::oversight::Ruling::Ended)?;
    super::watches::cancel_all(cx, id)?;
    cx.touched.agents.insert(id);
    Ok(())
}

/// Brings the agent `id` back, as it was before it ended.
pub(crate) fn come_back(
    cx: &mut Change<'_>,
    id: AgentId,
) -> Result<()> {
    diesel::update(agent::table.find(id))
        .set((
            agent::ended_at.eq(None::<i64>),
            agent::ended_by.eq(None::<Actor>),
            agent::ended_how.eq(None::<EndHow>),
            agent::ended_reason.eq(None::<String>),
        ))
        .execute(cx.db)?;
    cx.touched.agents.insert(id);
    Ok(())
}

/// Marks the ended agent `id` erased, for good.
pub(crate) fn erase(cx: &mut Change<'_>, id: AgentId) -> Result<()> {
    diesel::update(agent::table.find(id))
        .set(agent::erased.eq(true))
        .execute(cx.db)?;
    cx.touched.agents.insert(id);
    Ok(())
}
