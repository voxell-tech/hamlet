//! A package bought at the bazaar's server, settled into the realm:
//! an agent moved into a hamlet or brought up to a new version, a
//! hamlet founded or brought up, or tools added; and the record of
//! what was bought, kept with the marker of the settle.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use diesel::prelude::*;
use hamlet_protocol::client::{
    Bought, PackageKind, Settle, Settler, Template,
};
use hamlet_store::Db;
use hamlet_store::ids::{Actor, AgentId, ChiefId, HamletId};
use hamlet_store::marker::{Identity, Marked, Request};
use hamlet_store::schema::marker;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::package::{
    Agent, CHARACTER, Contents, File, Hamlet, NOTES, Package, SKILLS,
    Tools,
};
use crate::realm::change::{Change, Done, done, reject};
use crate::realm::jobs::{self, Job};
use crate::society::hall::{self, CHARACTER_MOST};
use crate::society::hamlet_agents::{self, ProfileChoice, Spec};
use crate::society::record::{self, Decision, DecisionKind};
use crate::society::rejection::Rejection;
use crate::society::{
    addresses, agents, authority, bazaar, hamlets, tree,
};

/// The kind of the marker of a settle.
const KIND: &str = "settle";

/// The reason recorded for what was bought.
const REASON: &str = "bought at the Agent Bazaar";

/// What a settle decided, kept as the outcome of its marker.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Settled {
    words: String,
    bought: Bought,
}

/// What a settle decides from.
struct Deal<'a> {
    chief: ChiefId,
    settle: &'a Settle,
    /// The same listing bought before, as the same kind of package.
    before: Option<&'a Bought>,
}

impl Deal<'_> {
    fn bought(
        &self,
        kind: PackageKind,
        agents: &[AgentId],
        hamlet: Option<&HamletId>,
        names: Vec<String>,
    ) -> Bought {
        Bought {
            agents: agents
                .iter()
                .map(|agent| addresses::wire_agent(*agent))
                .collect(),
            hamlet: hamlet.map(ToString::to_string),
            kind,
            listing: self.settle.listing.clone(),
            names,
            title: self.settle.title.clone(),
            version: self.settle.version.clone(),
        }
    }
}

/// What `chief`'s `settle` came to, when it came to anything: its
/// words, or the rejection of the request id's other use.
pub(crate) fn kept(
    db: &mut Db,
    chief: ChiefId,
    settle: &Settle,
) -> Result<Option<Result<String, Rejection>>> {
    let source = Actor::Chief(chief).to_string();
    let identity = Identity {
        source: &source,
        key: settle.id.as_str(),
    };
    let request = Request::new(KIND, settle)?;
    Ok(
        match hamlet_store::marker::read::<Settled>(
            db, identity, &request,
        )? {
            Marked::Outcome(settled) => Some(Ok(settled.words)),
            Marked::Conflict => Some(Err(Rejection::RequestReused)),
            Marked::Unmarked | Marked::Begun => None,
        },
    )
}

/// Settles `package`, as `settle` announced it, for the chief making
/// the change, once for the request: agents added or brought up, a
/// hamlet founded, tools' names checked, and what was bought kept
/// with the marker. The files follow as jobs.
pub(crate) fn settle(
    cx: &mut Change<'_>,
    settle: &Settle,
    package: &Package,
    tools: &Path,
) -> Done<String> {
    let Actor::Chief(chief) = cx.actor else {
        reject!(Rejection::NotRealmChief)
    };
    let settled =
        done!(bazaar::once(cx, KIND, &settle.id, settle, |cx| {
            decide(cx, chief, settle, package, tools)
        },));
    Ok(Ok(settled.words))
}

/// Everything bought and settled into the realm, by listing.
pub(crate) fn all_bought(db: &mut Db) -> Result<Vec<Bought>> {
    let kept = marker::table
        .filter(marker::kind.eq(KIND))
        .filter(marker::outcome.ne(""))
        .order((marker::at, marker::key))
        .select(marker::outcome)
        .load::<String>(db)?;
    let mut latest = BTreeMap::new();
    for outcome in kept {
        let settled = serde_json::from_str::<Settled>(&outcome)?;
        latest.insert(settled.bought.listing.clone(), settled.bought);
    }
    Ok(latest.into_values().collect())
}

fn decide(
    cx: &mut Change<'_>,
    chief: ChiefId,
    settle: &Settle,
    package: &Package,
    tools: &Path,
) -> Done<Settled> {
    let before = all_bought(cx.db)?.into_iter().find(|bought| {
        bought.listing == settle.listing
            && bought.kind == package.kind()
    });
    let deal = Deal {
        chief,
        settle,
        before: before.as_ref(),
    };
    let (words, bought) = match (&package.contents, &settle.into) {
        (Contents::Agent { .. }, None) => {
            reject!(Rejection::ChooseHamlet)
        }
        (
            Contents::Hamlet { .. } | Contents::Tools { .. },
            Some(_),
        ) => {
            reject!(Rejection::PackageMovesNowhere)
        }
        (Contents::Agent { agent }, Some(into)) => {
            let into = HamletId(into.clone());
            done!(agent_bought(cx, &deal, agent, &into))
        }
        (Contents::Hamlet { hamlet }, None) => {
            done!(hamlet_bought(cx, &deal, hamlet))
        }
        (Contents::Tools { tools: bought }, None) => {
            done!(tools_bought(cx, &deal, bought, tools))
        }
    };
    Ok(Ok(Settled { words, bought }))
}

/// Moves `packed` into the hamlet `into`, or brings it up where it
/// lives when the same listing was bought before.
fn agent_bought(
    cx: &mut Change<'_>,
    deal: &Deal<'_>,
    packed: &Agent,
    into: &HamletId,
) -> Done<(String, Bought)> {
    let version = &deal.settle.version;
    let before = deal.before.and_then(|before| before.agents.first());
    let (agent, hamlet, words) = match living(cx.db, before)? {
        Some(agent) => {
            done!(bring_up(cx, deal, agent, packed));
            let hamlet = hamlet_agents::get(cx.db, agent)?.hamlet;
            let name = addresses::name_of(cx.db, agent)?;
            let words = format!("{name} is up to version {version}.");
            (agent, hamlet, words)
        }
        None => {
            let place = done!(hamlets::living(cx.db, into));
            if !authority::may_govern(cx.db, cx.actor, into)? {
                reject!(Rejection::NotChief {
                    hamlet: into.to_string(),
                });
            }
            let lead = tree::lead(cx.db, into)?;
            let added = done!(hamlet_agents::add(
                cx,
                Spec {
                    hamlet: into.clone(),
                    parent: Some(lead),
                    profile: blank(packed),
                    purpose: purpose(&packed.purpose),
                    reason: REASON.into(),
                    owner: deal.chief,
                },
            ));
            unpack(cx, deal, added.agent, packed, None)?;
            let name = addresses::name_of(cx.db, added.agent)?;
            (
                added.agent,
                into.clone(),
                format!("{name} moved into {}.", place.name),
            )
        }
    };
    let bought = deal.bought(
        PackageKind::Agent,
        &[agent],
        Some(&hamlet),
        vec![packed.name.clone()],
    );
    Ok(Ok((words, bought)))
}

/// Founds the hamlet of `packed`, or brings the hamlet founded of the
/// same listing before up to it.
fn hamlet_bought(
    cx: &mut Change<'_>,
    deal: &Deal<'_>,
    packed: &Hamlet,
) -> Done<(String, Bought)> {
    let title = label(&packed.title, &packed.name);
    let standing = match deal.before.and_then(|b| b.hamlet.clone()) {
        Some(id) => {
            let id = HamletId(id);
            hamlets::find(cx.db, &id)?
                .filter(|found| found.is_living() && !found.erased)
                .map(|_| id)
        }
        None => None,
    };
    let (words, agents, hamlet) = match standing {
        Some(hamlet) => {
            let agents =
                done!(bring_hamlet_up(cx, deal, packed, &hamlet));
            let version = &deal.settle.version;
            let words =
                format!("{title} is up to version {version}.");
            (words, agents, hamlet)
        }
        None => {
            let template = template(packed, &title);
            let founded = done!(bazaar::found_hamlet(
                cx, deal.chief, &template, REASON
            ));
            for (agent, packed) in
                founded.agents.iter().zip(packed.everyone())
            {
                unpack(cx, deal, *agent, packed, None)?;
            }
            (
                format!(
                    "{title} stands in your realm, with {} and all \
                     they know.",
                    packed.lead.name
                ),
                founded.agents,
                founded.hamlet,
            )
        }
    };
    let bought = deal.bought(
        PackageKind::Hamlet,
        &agents,
        Some(&hamlet),
        vec![title],
    );
    Ok(Ok((words, bought)))
}

/// Brings the agents of `hamlet`, founded of this listing before, up
/// to those of `packed`, the lead first: an agent that left stays
/// away, and an agent the new version has besides is added under the
/// lead. Every agent it came with, by id.
fn bring_hamlet_up(
    cx: &mut Change<'_>,
    deal: &Deal<'_>,
    packed: &Hamlet,
    hamlet: &HamletId,
) -> Done<Vec<AgentId>> {
    if !authority::may_govern(cx.db, cx.actor, hamlet)? {
        reject!(Rejection::NotChief {
            hamlet: hamlet.to_string(),
        });
    }
    let recorded = deal
        .before
        .map(|before| before.agents.as_slice())
        .unwrap_or_default();
    let mut agents = recorded
        .iter()
        .map(|agent| {
            AgentId(i64::try_from(agent.0).unwrap_or_default())
        })
        .collect::<Vec<_>>();
    let lead = tree::lead(cx.db, hamlet)?;
    for (index, packed) in packed.everyone().enumerate() {
        match agents.get(index).copied() {
            Some(agent) => {
                if living(cx.db, recorded.get(index))?.is_some() {
                    done!(bring_up(cx, deal, agent, packed));
                }
            }
            None => {
                let added = done!(hamlet_agents::add(
                    cx,
                    Spec {
                        hamlet: hamlet.clone(),
                        parent: Some(lead),
                        profile: blank(packed),
                        purpose: purpose(&packed.purpose),
                        reason: REASON.into(),
                        owner: deal.chief,
                    },
                ));
                unpack(cx, deal, added.agent, packed, None)?;
                agents.push(added.agent);
            }
        }
    }
    Ok(Ok(agents))
}

/// Keeps the job that adds `bought`, once its names are free: those
/// the same listing added before are replaced.
fn tools_bought(
    cx: &mut Change<'_>,
    deal: &Deal<'_>,
    bought: &Tools,
    folder: &Path,
) -> Done<(String, Bought)> {
    let replacing = deal
        .before
        .map(|before| before.names.as_slice())
        .unwrap_or_default();
    for tool in &bought.tools {
        if folder.join(&tool.name).exists()
            && !replacing.contains(&tool.name)
        {
            reject!(Rejection::ToolTaken {
                name: tool.name.clone(),
            });
        }
    }
    jobs::add(
        cx,
        &Job::InstallTools {
            request: deal.settle.id.as_str().to_owned(),
            tools: bought.tools.clone(),
        },
    )?;
    let names = bought
        .tools
        .iter()
        .map(|tool| tool.name.clone())
        .collect::<Vec<_>>();
    let words = if deal.before.is_some() {
        format!(
            "{} is up to version {}.",
            names.join(", "),
            deal.settle.version
        )
    } else {
        format!("Every agent can use {} now.", names.join(", "))
    };
    let bought = deal.bought(PackageKind::Tools, &[], None, names);
    Ok(Ok((words, bought)))
}

/// The agent `recorded` names, if it is an agent of a hamlet still
/// living.
fn living(
    db: &mut Db,
    recorded: Option<&hamlet_protocol::client::AgentId>,
) -> Result<Option<AgentId>> {
    let Some(recorded) = recorded else {
        return Ok(None);
    };
    let Ok(id) = i64::try_from(recorded.0).map(AgentId) else {
        return Ok(None);
    };
    let living = agents::find(db, id)?.is_some_and(|a| a.is_living());
    let placed = hamlet_agents::find(db, id)?.is_some();
    Ok((living && placed).then_some(id))
}

/// Brings the character of the living agent `agent` up to `packed`'s
/// when its profile is its own, and its skills and notes after it.
fn bring_up(
    cx: &mut Change<'_>,
    deal: &Deal<'_>,
    agent: AgentId,
    packed: &Agent,
) -> Done<()> {
    let placed = hamlet_agents::get(cx.db, agent)?;
    let own = hall::get(cx.db, placed.profile)?.apart().is_some();
    let character = packed
        .text(CHARACTER)
        .filter(|text| own && !text.trim().is_empty());
    if let Some(text) = &character {
        if text.chars().count() > CHARACTER_MOST {
            reject!(Rejection::LongCharacter);
        }
        record::keep(
            cx,
            Decision::new(DecisionKind::ProfileEdited, REASON)
                .hamlet(&placed.hamlet)
                .subject(agent)
                .profile(placed.profile)
                .detail(json!({
                    "listing": deal.settle.listing,
                    "version": deal.settle.version,
                })),
        )?;
        cx.touched.profiles.insert(placed.profile);
    }
    unpack(cx, deal, agent, packed, character)?;
    Ok(Ok(()))
}

/// Keeps the job that brings what `packed` holds for `agent` into its
/// worktree, with `character` for its profile, when there is
/// anything to bring.
fn unpack(
    cx: &mut Change<'_>,
    deal: &Deal<'_>,
    agent: AgentId,
    packed: &Agent,
    character: Option<String>,
) -> Result<()> {
    let notes = packed
        .text(NOTES)
        .filter(|text| !text.trim().is_empty())
        .map(|text| notes_file(&text));
    let skills = packed
        .files
        .iter()
        .filter_map(|file| {
            file.path.strip_prefix(SKILLS).map(|rest| File {
                path: format!("skills/{rest}"),
                data: file.data.clone(),
                executable: file.executable,
            })
        })
        .collect::<Vec<_>>();
    if character.is_none() && notes.is_none() && skills.is_empty() {
        return Ok(());
    }
    jobs::add(
        cx,
        &Job::Unpack {
            agent,
            chief: deal.chief,
            request: deal.settle.id.as_str().to_owned(),
            character,
            notes,
            skills,
        },
    )?;
    Ok(())
}

/// Notes as a root file of memory has them: opening with a
/// description.
fn notes_file(notes: &str) -> String {
    if notes.starts_with("---") {
        notes.to_owned()
    } else {
        format!(
            "---\ndescription: What it knew when it came from the \
             Agent Bazaar\n---\n\n{notes}"
        )
    }
}

fn blank(agent: &Agent) -> ProfileChoice {
    ProfileChoice::Blank {
        name: agent.name.clone(),
        character: agent.text(CHARACTER).unwrap_or_default(),
    }
}

fn purpose(purpose: &str) -> String {
    match purpose.trim() {
        "" => "came from the Agent Bazaar".into(),
        purpose => purpose.into(),
    }
}

/// `title` as a hamlet's name: one line with no colon, or `name`
/// when nothing is left of it.
fn label(title: &str, name: &str) -> String {
    let plain = title
        .chars()
        .map(|c| if c.is_control() || c == ':' { ' ' } else { c })
        .collect::<String>();
    let words =
        plain.split_whitespace().collect::<Vec<_>>().join(" ");
    match words.chars().take(40).collect::<String>() {
        shown if shown.is_empty() => name.to_owned(),
        shown => shown,
    }
}

/// The template the hamlet `packed` is founded from. Its agents'
/// notes and skills follow as jobs, as a skill may hold any file.
fn template(packed: &Hamlet, title: &str) -> Template {
    let settler = |agent: &Agent| Settler {
        character: agent.text(CHARACTER).unwrap_or_default(),
        name: agent.name.clone(),
        notes: String::new(),
        purpose: purpose(&agent.purpose),
        skills: Vec::new(),
    };
    Template {
        agents: packed.agents.iter().map(settler).collect(),
        lead: settler(&packed.lead),
        name: packed.name.clone(),
        purpose: purpose(&packed.purpose),
        title: title.to_owned(),
    }
}
