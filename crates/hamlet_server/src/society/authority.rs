//! Who may do what (C7, H23): every check of standing, in one place.

use anyhow::{Context, Result};
use diesel::prelude::*;
use hamlet_store::Db;
use hamlet_store::ids::{
    Actor, AgentId, ChiefId, HamletId, ProfileId,
};
use hamlet_store::schema::hamlet_chief;

use super::agents::{self, AgentKind};
use super::rejection::Rejection;
use super::{
    addresses, chiefs, hall, hamlet_agents, hamlets, tree, workers,
};
use crate::realm::change::Done;

/// Whether `chief` is a chief of `hamlet` (C7).
pub(crate) fn is_chief_of(
    db: &mut Db,
    chief: ChiefId,
    hamlet: &HamletId,
) -> Result<bool> {
    Ok(hamlet_chief::table
        .find((hamlet, chief))
        .count()
        .get_result::<i64>(db)?
        > 0)
}

/// Whether `actor` is the Hand.
pub(crate) fn is_hand(db: &mut Db, actor: Actor) -> Result<bool> {
    Ok(match actor {
        Actor::Agent(id) => {
            agents::get(db, id)?.kind == AgentKind::Hand
        }
        _ => false,
    })
}

/// Whether `actor` may govern `hamlet`: a chief of it, or the Hand.
pub(crate) fn may_govern(
    db: &mut Db,
    actor: Actor,
    hamlet: &HamletId,
) -> Result<bool> {
    Ok(match actor {
        Actor::Chief(chief) => is_chief_of(db, chief, hamlet)?,
        Actor::Agent(_) => is_hand(db, actor)?,
        Actor::Realm => true,
    })
}

/// Whether `actor` may change the realm: any chief, or the Hand.
pub(crate) fn may_rule(db: &mut Db, actor: Actor) -> Result<bool> {
    Ok(match actor {
        Actor::Chief(_) | Actor::Realm => true,
        Actor::Agent(_) => is_hand(db, actor)?,
    })
}

/// Whether `actor` may reach the agent `id`.
pub(crate) fn may_reach(
    db: &mut Db,
    actor: Actor,
    id: AgentId,
) -> Result<bool> {
    let chief = match actor {
        Actor::Chief(chief) => chief,
        Actor::Agent(_) => return is_hand(db, actor),
        Actor::Realm => return Ok(true),
    };
    Ok(match agents::get(db, id)?.kind {
        AgentKind::Hand => true,
        AgentKind::Hamlet => {
            let agent = hamlet_agents::get(db, id)?;
            is_chief_of(db, chief, &agent.hamlet)?
        }
        AgentKind::Worker => {
            let worker = workers::get(db, id)?;
            worker.chief == Some(chief)
                || match &worker.hamlet {
                    Some(hamlet) => is_chief_of(db, chief, hamlet)?,
                    None => true,
                }
        }
    })
}

/// Rejects unless `actor` may reach the agent `id`.
pub(crate) fn reaches(
    db: &mut Db,
    actor: Actor,
    id: AgentId,
) -> Done<()> {
    let Some(found) = agents::find(db, id)? else {
        return Ok(Err(Rejection::NoOne {
            address: id.to_string(),
        }));
    };
    if !may_reach(db, actor, found.id)? {
        let name = addresses::name_of(db, id)?;
        return Ok(Err(Rejection::NotYours { name }));
    }
    Ok(Ok(()))
}

/// Whether `actor` may direct the agent `id` of a hamlet: a chief of
/// its hamlet, the Hand, or an agent above it in its tree.
pub(crate) fn may_direct(
    db: &mut Db,
    actor: Actor,
    id: AgentId,
) -> Result<bool> {
    let hamlet = hamlet_agents::get(db, id)?.hamlet;
    Ok(match actor {
        Actor::Chief(chief) => is_chief_of(db, chief, &hamlet)?,
        Actor::Agent(agent) => {
            is_hand(db, actor)? || tree::is_above(db, agent, id)?
        }
        Actor::Realm => true,
    })
}

/// Whether `actor` may choose the model, effort and fast tier of
/// `id`.
pub(crate) fn may_steer(
    db: &mut Db,
    actor: Actor,
    id: AgentId,
) -> Result<bool> {
    Ok(match agents::get(db, id)?.kind {
        AgentKind::Hamlet => may_direct(db, actor, id)?,
        AgentKind::Hand => {
            matches!(actor, Actor::Chief(_) | Actor::Realm)
        }
        AgentKind::Worker => {
            let worker = workers::get(db, id)?;
            match actor {
                Actor::Chief(chief) => match &worker.hamlet {
                    _ if worker.chief == Some(chief) => true,
                    Some(hamlet) => is_chief_of(db, chief, hamlet)?,
                    None => worker.chief.is_none(),
                },
                Actor::Agent(agent) => {
                    worker.starter == Some(agent)
                        || is_hand(db, actor)?
                }
                Actor::Realm => true,
            }
        }
    })
}

/// Whether `actor` may keep the profile `id`: its chief, or the Hand.
pub(crate) fn may_keep(
    db: &mut Db,
    actor: Actor,
    id: ProfileId,
) -> Result<bool> {
    let profile = hall::get(db, id)?;
    Ok(match actor {
        Actor::Chief(chief) => profile.chief == Some(chief),
        Actor::Agent(_) => is_hand(db, actor)?,
        Actor::Realm => true,
    })
}

/// Whether `actor` may add an agent of the profile `id` to `hamlet`.
pub(crate) fn may_add(
    db: &mut Db,
    actor: Actor,
    id: ProfileId,
    hamlet: &HamletId,
) -> Result<bool> {
    let owner = hall::get(db, id)?.chief;
    Ok(match actor {
        Actor::Chief(chief) => {
            owner == Some(chief) && is_chief_of(db, chief, hamlet)?
        }
        Actor::Agent(_) if is_hand(db, actor)? => true,
        Actor::Agent(_) => match owner {
            Some(owner) => {
                hamlets::chiefs(db, hamlet)?.contains(&owner)
            }
            None => false,
        },
        Actor::Realm => true,
    })
}

/// Every agent below `parent` in its tree: the agents under it, and
/// the workers it or one of them started (H42).
pub(crate) fn subtree(
    db: &mut Db,
    parent: AgentId,
) -> Result<Vec<AgentId>> {
    let under = tree::under(db, parent)?;
    let mut all = under.clone();
    for starter in std::iter::once(parent).chain(under) {
        all.extend(
            workers::of_agent(db, starter)?
                .into_iter()
                .map(|worker| worker.agent),
        );
    }
    Ok(all)
}

/// Whether `actor` is a parent: the Hand, or an agent with someone
/// in its subtree.
pub(crate) fn is_parent(db: &mut Db, actor: Actor) -> Result<bool> {
    let Actor::Agent(parent) = actor else {
        return Ok(false);
    };
    Ok(is_hand(db, actor)? || !subtree(db, parent)?.is_empty())
}

/// Whether `actor` may answer the wait raised by `agent`: a parent
/// with `agent` in its subtree, or the Hand. A wait raised by none,
/// the realm's, is the Hand's alone.
pub(crate) fn may_answer(
    db: &mut Db,
    actor: Actor,
    agent: Option<AgentId>,
) -> Result<bool> {
    if is_hand(db, actor)? {
        return Ok(true);
    }
    let Actor::Agent(parent) = actor else {
        return Ok(false);
    };
    let Some(agent) = agent else {
        return Ok(false);
    };
    Ok(subtree(db, parent)?.contains(&agent))
}

/// The chief a profile belongs to when `actor` makes it.
pub(crate) fn owner_for(
    db: &mut Db,
    actor: Actor,
    hamlet: Option<&HamletId>,
    task_chief: Option<ChiefId>,
) -> Result<ChiefId> {
    if let Actor::Chief(chief) = actor {
        return Ok(chief);
    }
    if let Some(chief) = task_chief {
        return Ok(chief);
    }
    if let Some(hamlet) = hamlet
        && let Some(first) = hamlets::chiefs(db, hamlet)?.first()
    {
        return Ok(*first);
    }
    chiefs::first(db)?.context("the realm has no chief")
}
