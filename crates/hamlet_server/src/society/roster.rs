//! Finding whom to send to (H30): the agents and hamlets an agent may
//! name, by scope and by the words the window's `@` finds agents by.

use std::collections::BTreeSet;

use anyhow::Result;
use hamlet_protocol::address::{Address, named};
use hamlet_protocol::fuzzy::{Score, score};
use hamlet_store::Db;
use hamlet_store::ids::AgentId;
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::{Value, json};

use super::addresses::{self, Reach, Shown, wire_agent};
use super::agents::{self, AgentKind};
use super::rejection::Rejection;
use super::{hamlet_agents, hamlets, hand, tree};

/// The most entries a listing holds.
const MOST_LISTED: usize = 200;

/// What the Hand is for, as a listing says it.
const HAND_PURPOSE: &str = "The realm's own agent, over every lead.";

/// Where to look for agents.
#[derive(
    Clone,
    Copy,
    Debug,
    Default,
    PartialEq,
    Eq,
    Deserialize,
    JsonSchema,
)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Scope {
    /// The agents of your own hamlet.
    #[default]
    Hamlet,
    /// You and every agent under you.
    Subtree,
    /// Your parent, its parent and so on, up to the Hand.
    Parents,
    /// The hamlets of the realm, each with its lead and how many
    /// agents it holds.
    Hamlets,
    /// Every agent of every hamlet, and the Hand.
    All,
}

/// An agent a listing may hold: the Hand, or an agent of a hamlet.
struct Entry<'a> {
    id: AgentId,
    shown: Option<&'a Shown>,
}

/// `scope`'s agents or hamlets as `agent` sees them, as JSON, those
/// that `query` names first. The query is matched as the window's `@`
/// does, over the hamlet's name and the agent's together.
///
/// A listing returns each agent's name, address, hamlet, parent,
/// purpose and standing; never its memory, permissions, prompt or
/// conversation.
pub(crate) fn listing(
    db: &mut Db,
    agent: AgentId,
    scope: Scope,
    query: &str,
) -> Result<Result<String, Rejection>> {
    let all = addresses::shown(db, Reach::Living)?;
    let hand = hand::id(db)?;
    let query = query.trim();
    if scope == Scope::Hamlets {
        return Ok(Ok(hamlets_listing(db, &all, query)?));
    }
    let kind = agents::get(db, agent)?.kind;
    let own = match kind {
        AgentKind::Hamlet => {
            Some(hamlet_agents::get(db, agent)?.hamlet)
        }
        _ => None,
    };
    // The agents above and under the caller, nearest first.
    let mut above = Vec::new();
    let mut at = agent;
    while let Some(parent) =
        hamlet_agents::find(db, at)?.and_then(|found| found.parent)
    {
        above.push(parent);
        at = parent;
    }
    if kind == AgentKind::Hamlet {
        above.push(hand);
    }
    let under = match kind {
        AgentKind::Hamlet | AgentKind::Hand => {
            tree::under(db, agent)?
                .into_iter()
                .collect::<BTreeSet<_>>()
        }
        AgentKind::Worker => BTreeSet::new(),
    };
    let children = tree::children(db, Some(agent))?;
    let of = |id: AgentId| all.iter().find(|one| one.agent == id);
    let mut found: Vec<Entry> = match scope {
        Scope::Hamlet => {
            let Some(own) = &own else {
                return Ok(Err(Rejection::NoHamletHere));
            };
            all.iter()
                .filter(|one| &one.hamlet_id == own)
                .map(|one| Entry {
                    id: one.agent,
                    shown: Some(one),
                })
                .collect()
        }
        Scope::Subtree => {
            let mut members = vec![Entry {
                id: agent,
                shown: of(agent),
            }];
            // The Hand is over every agent.
            members.extend(
                all.iter()
                    .filter(|one| {
                        kind == AgentKind::Hand
                            || under.contains(&one.agent)
                    })
                    .filter(|one| one.agent != agent)
                    .map(|one| Entry {
                        id: one.agent,
                        shown: Some(one),
                    }),
            );
            members
        }
        Scope::Parents => above
            .iter()
            .map(|id| Entry {
                id: *id,
                shown: of(*id),
            })
            .collect(),
        Scope::All => std::iter::once(Entry {
            id: hand,
            shown: None,
        })
        .chain(all.iter().map(|one| Entry {
            id: one.agent,
            shown: Some(one),
        }))
        .collect(),
        Scope::Hamlets => unreachable!("read above"),
    };
    // The Hand heads a listing it belongs to, and is no agent of a
    // hamlet.
    found.retain(|entry| entry.id == hand || entry.shown.is_some());
    let mut ranked = Vec::new();
    for (place, entry) in found.into_iter().enumerate() {
        let (name, hamlet, address) = match entry.shown {
            Some(one) => (
                one.name.clone(),
                Some(one.hamlet.clone()),
                Address::Agent(wire_agent(one.agent)).to_string(),
            ),
            None => {
                ("Hand".to_owned(), None, Address::Hand.to_string())
            }
        };
        let matched = if query.is_empty() {
            Some(Score(0))
        } else {
            score(query, hamlet.as_deref(), &name, &address)
        };
        let Some(matched) = matched else {
            continue;
        };
        let standing = if entry.id == agent {
            "you"
        } else if entry.id == hand {
            "the Hand"
        } else if above.first() == Some(&entry.id) {
            "your parent"
        } else if above.contains(&entry.id) {
            "above you"
        } else if children.contains(&entry.id) {
            "your child"
        } else if under.contains(&entry.id) {
            "under you"
        } else if entry.shown.is_some_and(|one| {
            Some(&one.hamlet_id) == own.as_ref() && one.lead
        }) {
            "the lead of your hamlet"
        } else if entry
            .shown
            .is_some_and(|one| Some(&one.hamlet_id) == own.as_ref())
        {
            "in your hamlet"
        } else if entry.shown.is_some_and(|one| one.lead) {
            "the lead of another hamlet"
        } else {
            "in another hamlet"
        };
        let parent = match entry.shown {
            Some(one) => match one.parent {
                Some(parent) => Some(addresses::name_of(db, parent)?),
                None => Some(Address::Hand.to_string()),
            },
            None => None,
        };
        ranked.push((
            matched,
            place,
            json!({
                "address": address,
                "name": name,
                "hamlet": hamlet,
                "hamletId": entry.shown
                    .map(|one| one.hamlet_id.to_string()),
                "typed": hamlet
                    .as_deref()
                    .map(|hamlet| named(hamlet, &name)),
                "parent": parent,
                "lead": entry.shown.is_some_and(|one| one.lead),
                "purpose": entry
                    .shown
                    .map_or(HAND_PURPOSE, |one| one.purpose.as_str()),
                "standing": standing,
            }),
        ));
    }
    ranked.sort_by_key(|(matched, place, _)| (*matched, *place));
    Ok(Ok(rendered(
        "agents",
        ranked.into_iter().map(|(.., entry)| entry).collect(),
    )?))
}

/// The living hamlets that `query` names, each with its lead and
/// how many agents it holds. Folders, limits and budgets are the
/// chiefs' and are not shown.
fn hamlets_listing(
    db: &mut Db,
    all: &[Shown],
    query: &str,
) -> Result<String> {
    let mut ranked = Vec::new();
    for (place, hamlet) in hamlets::all(db)?.into_iter().enumerate() {
        if !hamlet.is_living() {
            continue;
        }
        let lead = all.iter().find(|one| one.agent == hamlet.lead);
        let lead_name = lead.map(|one| one.name.as_str());
        let address =
            Address::Agent(wire_agent(hamlet.lead)).to_string();
        // A hamlet is found by its name, or its lead's, as `agent`
        // reads in `hamlet.agent`.
        let matched = if query.is_empty() {
            Some(Score(0))
        } else {
            score(
                query,
                Some(&hamlet.name),
                lead_name.unwrap_or_default(),
                &address,
            )
        };
        let Some(matched) = matched else {
            continue;
        };
        let agents = all
            .iter()
            .filter(|one| one.hamlet_id == hamlet.id)
            .count();
        ranked.push((
            matched,
            place,
            json!({
                "name": hamlet.name,
                "id": hamlet.id.to_string(),
                "lead": addresses::name_of(db, hamlet.lead)?,
                "purpose": lead.map(|one| one.purpose.as_str()),
                "agents": agents,
            }),
        ));
    }
    ranked.sort_by_key(|(matched, place, _)| (*matched, *place));
    rendered(
        "hamlets",
        ranked.into_iter().map(|(.., entry)| entry).collect(),
    )
}

/// `entries` as the listing's JSON, cut to the most a listing holds.
fn rendered(what: &str, mut entries: Vec<Value>) -> Result<String> {
    let total = entries.len();
    entries.truncate(MOST_LISTED);
    let mut out = json!({ "total": total, what: entries });
    if total > MOST_LISTED {
        out["note"] = json!(format!(
            "Only the first {MOST_LISTED} are shown; give a `query` \
             or a narrower `scope` to find the rest."
        ));
    }
    Ok(serde_json::to_string_pretty(&out)?)
}
