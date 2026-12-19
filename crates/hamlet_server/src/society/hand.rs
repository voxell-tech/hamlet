//! The Hand: the realm's own agent, above every lead.

use anyhow::Result;
use diesel::prelude::*;
use hamlet_store::Db;
use hamlet_store::ids::{AgentId, ProfileId};
use hamlet_store::schema::hand;
use serde_json::json;

use super::access::Access;
use super::agents::{self, AgentKind};
use super::hall;
use super::record::{self, Decision, DecisionKind};
use crate::realm::change::{Change, Done};
use crate::realm::jobs::{self, Job};

/// Makes the Hand, once, with the realm, starting from `character`.
pub(crate) fn make(
    cx: &mut Change<'_>,
    character: &str,
) -> Result<AgentId> {
    let profile = hall::make_hand(cx, character)?;
    let agent = agents::make(cx, AgentKind::Hand)?;
    diesel::insert_into(hand::table)
        .values((hand::agent.eq(agent), hand::profile.eq(profile)))
        .execute(cx.db)?;
    jobs::add(cx, &Job::Worktree { agent })?;
    Ok(agent)
}

/// The Hand's id.
pub(crate) fn id(db: &mut Db) -> Result<AgentId> {
    Ok(hand::table.select(hand::agent).first(db)?)
}

/// The model chosen for the Hand, if any.
pub(crate) fn model(db: &mut Db) -> Result<Option<String>> {
    Ok(hand::table.select(hand::model).first(db)?)
}

/// The Hand's own knowledge.
pub(crate) fn profile(db: &mut Db) -> Result<ProfileId> {
    Ok(hand::table.select(hand::profile).first(db)?)
}

/// How far the Hand's edits and commands go without a chief's answer
/// (C21); Auto until a chief sets it.
pub(crate) fn access(db: &mut Db) -> Result<Access> {
    Ok(hand::table.select(hand::access).first(db)?)
}

/// Sets how far the Hand goes without a chief's answer (S39), from
/// its next call.
pub(crate) fn set_access(
    cx: &mut Change<'_>,
    access: Access,
) -> Done<()> {
    let agent = id(cx.db)?;
    let was = self::access(cx.db)?;
    diesel::update(hand::table)
        .set(hand::access.eq(access))
        .execute(cx.db)?;
    if was != access {
        record::keep(
            cx,
            Decision::new(DecisionKind::Access, "")
                .subject(agent)
                .detail(json!({ "access": access })),
        )?;
    }
    cx.touched.agents.insert(agent);
    Ok(Ok(()))
}
