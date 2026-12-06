//! The realm as a client sees it.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use diesel::prelude::*;
use hamlet_git::{MAIN, Repository};
use hamlet_protocol::client as protocol;
use hamlet_store::Db;
use hamlet_store::ids::{AgentId, ProfileId};
use hamlet_store::schema::{agent, message, permission_grant};

use crate::conversations::activity::{self, Activity};
use crate::conversations::{errands, inputs, models};
use crate::knowledge;
use crate::realm::layout::Layout;
use crate::realm::settings::EffectiveSettings;
use crate::society::access::Access;
use crate::society::addresses::{self, wire_agent, wire_profile};
use crate::society::agents::{Agent, AgentKind, Effort, EndHow};
use crate::society::channels::{self, ChannelKind, Way};
use crate::society::city::{self, Arrival, Profile};
use crate::society::hamlet_agents::HamletAgent;
use crate::society::hamlets::{self, Hamlet};
use crate::society::limits::{
    self, Limits, Period, RealmLimits, Review,
};
use crate::society::workers::Worker;
use crate::society::{chiefs, hamlet_agents, hand, spend, workers};

/// What composing an agent's view reads besides the database.
pub(crate) struct AgentSources<'a> {
    pub layout: &'a Layout,
    pub env: &'a EffectiveSettings,
    pub activity: &'a BTreeMap<AgentId, Activity>,
    /// The agents whose branch holds what no dream took home yet.
    pub learned: &'a BTreeSet<AgentId>,
}

/// What composing the state reads besides the database.
pub(crate) struct Sources<'a> {
    pub agents: AgentSources<'a>,
    pub chief: String,
    pub confinement: protocol::Confinement,
    pub providers: Vec<protocol::ProviderView>,
    pub actions: Vec<protocol::Action>,
    pub settings_view: protocol::SettingsView,
    pub waits: Vec<protocol::Wait>,
    pub library: Vec<protocol::LibrarySkill>,
    pub terminals: Vec<protocol::TerminalView>,
}

/// What each profile's repository showed when last read: its skills
/// and versions, read again once any repository's refs change.
#[derive(Default)]
pub(crate) struct RepositoryViews {
    /// [`hamlet_git::ref_writes`] when these were read.
    writes: u64,
    by_profile: BTreeMap<ProfileId, RepositoryView>,
}

#[derive(Clone, Default)]
struct RepositoryView {
    skills: Vec<String>,
    versions: Vec<protocol::VersionView>,
}

/// The whole state at `at`.
pub(crate) fn compose(
    db: &mut Db,
    sources: &Sources<'_>,
    repositories: &mut RepositoryViews,
    epoch: i64,
    revision: i64,
    at: i64,
) -> Result<protocol::State> {
    let mut agents_shown = Vec::new();
    let kept = agent::table
        .filter(agent::erased.eq(false))
        .order(agent::id)
        .select(Agent::as_select())
        .load::<Agent>(db)?;
    for found in &kept {
        agents_shown.push(agent_view(
            db,
            &sources.agents,
            found,
            at,
        )?);
    }
    let mut hamlets_shown = Vec::new();
    let mut closed = Vec::new();
    for place in hamlets::all(db)? {
        if place.is_living() {
            hamlets_shown.push(hamlet_view(db, &place, at)?);
        } else {
            closed.push(protocol::ClosedHamlet {
                at: place.removed_at.unwrap_or_default(),
                by: addresses::actor_address(db, place.removed_by)?,
                id: place.id.to_string(),
                name: place.name.clone(),
                reason: place
                    .removed_reason
                    .clone()
                    .unwrap_or_default(),
            });
        }
    }
    // Taken before reading, so a write during the read is read again
    // next time.
    let writes = hamlet_git::ref_writes();
    let mut kept = std::mem::take(&mut repositories.by_profile);
    if repositories.writes != writes {
        kept.clear();
    }
    repositories.writes = writes;
    let mut profiles_shown = Vec::new();
    for profile in city::all(db)? {
        let repository = match kept.remove(&profile.id) {
            Some(view) => Some(view),
            None => {
                repository_view(sources.agents.layout, profile.id)?
            }
        };
        // A repository that did not open is tried again next time.
        let Some(repository) = repository else {
            let empty = RepositoryView::default();
            profiles_shown.push(profile_view(db, &profile, &empty)?);
            continue;
        };
        profiles_shown.push(profile_view(db, &profile, &repository)?);
        repositories.by_profile.insert(profile.id, repository);
    }
    Ok(protocol::State {
        agents: agents_shown,
        chief: sources.chief.clone(),
        closed,
        confinement: sources.confinement.clone(),
        actions: sources.actions.clone(),
        epoch,
        grants: grants(db)?,
        hamlets: hamlets_shown,
        hand: wire_agent(hand::id(db)?),
        library: sources.library.clone(),
        limits: realm_limits(&limits::realm(db)?),
        providers: sources.providers.clone(),
        realm: hamlet_os::fs::path::text(
            sources.agents.layout.root(),
        ),
        revision,
        profiles: profiles_shown,
        settings: sources.settings_view.clone(),
        terminals: sources.terminals.clone(),
        waits: sources.waits.clone(),
    })
}

/// The view of agent `id` at `at`; none once it is erased.
pub(crate) fn compose_agent(
    db: &mut Db,
    sources: &AgentSources<'_>,
    id: AgentId,
    at: i64,
) -> Result<Option<protocol::Agent>> {
    let found = agent::table
        .find(id)
        .filter(agent::erased.eq(false))
        .select(Agent::as_select())
        .first::<Agent>(db)
        .optional()?;
    found
        .map(|found| agent_view(db, sources, &found, at))
        .transpose()
}

fn wire_time(at: i64) -> u64 {
    u64::try_from(at).unwrap_or_default()
}

/// An agent's row in the table of its kind.
enum KindRow {
    Hand,
    Hamlet(HamletAgent),
    Worker(Worker),
}

fn agent_view(
    db: &mut Db,
    sources: &AgentSources<'_>,
    found: &Agent,
    at: i64,
) -> Result<protocol::Agent> {
    let id = found.id;
    let address = addresses::address_of(db, id)?;
    let row = match found.kind {
        AgentKind::Hand => KindRow::Hand,
        AgentKind::Hamlet => {
            KindRow::Hamlet(hamlet_agents::get(db, id)?)
        }
        AgentKind::Worker => KindRow::Worker(workers::get(db, id)?),
    };
    let (hamlet, profile, parent, purpose, lead) = match &row {
        KindRow::Hand => {
            let profile = hand::profile(db)?;
            (None, Some(profile), None, String::new(), false)
        }
        KindRow::Hamlet(agent) => {
            let lead = hamlet_agents::is_lead(db, id)?;
            let parent = match agent.parent {
                Some(parent) => Some(parent),
                None => Some(hand::id(db)?),
            };
            (
                Some(agent.hamlet.to_string()),
                Some(agent.profile),
                parent,
                agent.purpose.clone(),
                lead && found.is_living(),
            )
        }
        KindRow::Worker(worker) => (
            worker.hamlet.as_ref().map(ToString::to_string),
            None,
            worker.starter,
            worker.brief.clone(),
            false,
        ),
    };
    let model = models::choose(
        db,
        &sources.env.settings,
        &sources.env.overrides,
        id,
    )
    // Empty while no model is set up for it.
    .map(|choice| match (choice.model.provider, choice.model.id) {
        (provider, id) if provider.is_empty() || id.is_empty() => {
            String::new()
        }
        (provider, id) => format!("{provider}::{id}"),
    })
    .unwrap_or_default();
    let shown = sources.activity.get(&id);
    // A conversation shown for its failed turn does nothing now.
    let mut doing = shown
        .filter(|a| a.working)
        .map_or(protocol::Doing::Rest, |a| a.doing.clone());
    let mut doing_words = activity::words(&doing).to_owned();
    // An agent at rest that sent another a request waits on its
    // response.
    if doing == protocol::Doing::Rest
        && let Some(awaited) =
            crate::conversations::messages::awaited(db, id)?
                .first()
                .copied()
    {
        doing = protocol::Doing::Await;
        doing_words = format!(
            "Waiting on {}",
            addresses::name_of(db, awaited)?
        );
    }
    let spent = spend::of_agent(db, id, at)?;
    let left = match (found.ended_at, found.ended_how) {
        (Some(ended), Some(how)) => Some(protocol::Left {
            at: wire_time(ended),
            by: addresses::actor_address(db, found.ended_by)?,
            how: match how {
                EndHow::Ended => protocol::LeftHow::Ended,
                EndHow::Merged => protocol::LeftHow::Merged,
                EndHow::Profile => protocol::LeftHow::Profile,
                EndHow::Hamlet => protocol::LeftHow::Hamlet,
                EndHow::Answered => protocol::LeftHow::Answered,
                EndHow::Failed => protocol::LeftHow::Failed,
                EndHow::Stopped => protocol::LeftHow::Stopped,
            },
            into: match &row {
                KindRow::Hamlet(agent) => agent.merged_into,
                _ => None,
            }
            .map(wire_agent),
            reason: found.ended_reason.clone().unwrap_or_default(),
            words: how.words().into(),
        }),
        _ => None,
    };
    let access = match &row {
        KindRow::Hamlet(agent) => agent.access,
        _ => Access::Auto,
    };
    let own_model = match &row {
        KindRow::Hand => hand::model(db)?,
        KindRow::Hamlet(agent) => agent.model.clone(),
        KindRow::Worker(worker) => worker.model.clone(),
    };
    let (pin, name, allowance, tools_off) = match row {
        KindRow::Hamlet(agent) => (
            agent.pin,
            agent.name,
            agent.allowance.map(|micros| micros as f64 / 1_000_000.0),
            hamlet_agents::tools_off(db, id)?,
        ),
        KindRow::Worker(worker) => {
            (None, worker.name, None, Vec::new())
        }
        KindRow::Hand => (None, None, None, Vec::new()),
    };
    let skills = match found.kind {
        AgentKind::Worker => Vec::new(),
        _ => knowledge::worktree(db, sources.layout, id)
            .map(|worktree| worktree_skills(&worktree.path))
            .unwrap_or_default(),
    };
    Ok(protocol::Agent {
        activity: protocol::AgentActivity {
            doing_words,
            doing,
            failures: shown.map_or(0, |a| {
                u64::try_from(a.failures).unwrap_or(0)
            }),
            step: shown
                .map_or(0, |a| u64::try_from(a.step).unwrap_or(0)),
        },
        address,
        allowance,
        busy: found.is_living() && inputs::is_agent_busy(db, id)?,
        consulting: found.is_living()
            && errands::is_waited_on(
                db,
                id,
                crate::calls::society::library::LIBRARIAN,
            )?,
        access: access.wire(),
        effort: found.effort.map(Effort::wire),
        faulted: shown.is_some_and(|a| a.faulted),
        fast: found.fast,
        hamlet,
        id: wire_agent(id),
        kind: match found.kind {
            AgentKind::Hand => protocol::AgentKind::Hand,
            AgentKind::Hamlet => protocol::AgentKind::Hamlet,
            AgentKind::Worker => protocol::AgentKind::Worker,
        },
        learned: sources.learned.contains(&id),
        left,
        lead,
        model,
        name,
        own_model,
        parent: parent.map(wire_agent),
        pin,
        purpose,
        saying: protocol::AgentSaying {
            text: shown.map(|a| a.saying.clone()).unwrap_or_default(),
            thought: shown.is_some_and(|a| a.thought),
        },
        profile: profile.map(wire_profile),
        since: wire_time(found.since),
        skills,
        spent: protocol::AgentSpent {
            cost: spend::money(spent.micros),
            micros: spent.micros,
            ms: spent.ms,
            tokens: spent.tokens,
        },
        tools_off,
    })
}

/// The names of the skills in a worktree's `skills/`.
fn worktree_skills(worktree: &std::path::Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(worktree.join("skills"))
    else {
        return Vec::new();
    };
    let mut names = entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().join("SKILL.md").is_file())
        .filter_map(|entry| {
            entry.file_name().to_str().map(str::to_owned)
        })
        .collect::<Vec<_>>();
    names.sort();
    names
}

fn hamlet_view(
    db: &mut Db,
    place: &Hamlet,
    at: i64,
) -> Result<protocol::Hamlet> {
    let own = limits::of(db, &place.id)?;
    let mut channels_shown = Vec::new();
    let living = hamlet_agents::living_in(db, &place.id)?;
    let mut seen = BTreeSet::new();
    for agent in &living {
        for (other, way) in channels::ways(db, agent.agent)? {
            let pair =
                (agent.agent.min(other), agent.agent.max(other));
            if !seen.insert(pair) {
                continue;
            }
            let kind = match way {
                Way::Tree => protocol::ChannelKind::Tree,
                Way::Leads => protocol::ChannelKind::Leads,
                Way::Channel(_) => {
                    let found =
                        channels::between(db, pair.0, pair.1)?;
                    match found.map(|r| r.kind) {
                        Some(ChannelKind::Agreed) => {
                            protocol::ChannelKind::Agreed
                        }
                        _ => protocol::ChannelKind::Opened,
                    }
                }
            };
            let used = message::table
                .filter(
                    message::sender
                        .eq(pair.0)
                        .and(message::receiver.eq(pair.1))
                        .or(message::sender
                            .eq(pair.1)
                            .and(message::receiver.eq(pair.0))),
                )
                .order(message::at.desc())
                .select((message::sender, message::at))
                .load::<(AgentId, i64)>(db)?;
            let level = channel_level(
                used.len(),
                used.first().map(|(_, at)| *at),
                &own,
                at,
            );
            channels_shown.push(protocol::Channel {
                a: wire_agent(pair.0),
                b: wire_agent(pair.1),
                kind,
                last_from: used
                    .first()
                    .map(|(sender, _)| wire_agent(*sender)),
                level,
                messages: u64::try_from(used.len())
                    .unwrap_or_default(),
            });
        }
    }
    let mut chiefs_shown = Vec::new();
    for chief in hamlets::chiefs(db, &place.id)? {
        if let Some(found) = chiefs::find(db, chief)? {
            chiefs_shown.push(found.name);
        }
    }
    let before = hamlets::folders(db, &place.id)?;
    let folders = hamlets::working(db, &place.id)?;
    Ok(protocol::Hamlet {
        at: match (place.site_x, place.site_z) {
            (Some(x), Some(z)) => Some(protocol::TownAt { x, z }),
            _ => None,
        },
        before,
        budget: spend::report(db, Some(&place.id), at)?,
        chiefs: chiefs_shown,
        folders,
        id: place.id.to_string(),
        limits: hamlet_limits(&own),
        lead: wire_agent(place.lead),
        name: place.name.clone(),
        channels: channels_shown,
        supervised: hamlet_agents::any_supervised(db, &place.id)?,
        tier: u64::try_from(place.tier).unwrap_or_default(),
    })
}

/// How worn a channel is: by how much it carries, grown over once
/// unused for its days (H3).
fn channel_level(
    messages: usize,
    last: Option<i64>,
    limits: &Limits,
    at: i64,
) -> protocol::ChannelLevel {
    let grown = last.is_none_or(|last| {
        at - last
            > crate::app::clock::days(limits.channel.grows_over_days)
    });
    match messages {
        _ if grown && messages == 0 => protocol::ChannelLevel::Dirt,
        _ if grown => protocol::ChannelLevel::Overgrown,
        0..=4 => protocol::ChannelLevel::Dirt,
        5..=24 => protocol::ChannelLevel::Paved,
        _ => protocol::ChannelLevel::Rail,
    }
}

/// The skills on `profile`'s main and its versions, from its
/// repository; none while its repository does not open.
fn repository_view(
    layout: &Layout,
    profile: ProfileId,
) -> Result<Option<RepositoryView>> {
    let Ok(repo) = Repository::open(&layout.repository(profile))
    else {
        return Ok(None);
    };
    let skills = match repo.tip(MAIN)? {
        Some(tip) => {
            let mut names = repo
                .entries(tip)?
                .into_iter()
                .filter_map(|e| {
                    let rest = e.path.strip_prefix("skills/")?;
                    let (name, file) = rest.split_once('/')?;
                    (file == "SKILL.md").then(|| name.to_owned())
                })
                .collect::<Vec<_>>();
            names.sort();
            names.dedup();
            names
        }
        None => Vec::new(),
    };
    let versions = repo
        .versions()?
        .into_iter()
        .map(|v| protocol::VersionView {
            at: wire_time(v.at),
            name: v.name,
            note: v.note,
        })
        .collect();
    Ok(Some(RepositoryView { skills, versions }))
}

fn profile_view(
    db: &mut Db,
    profile: &Profile,
    repository: &RepositoryView,
) -> Result<protocol::Profile> {
    let mut agents_shown = Vec::new();
    for agent in agents_of(db, profile)? {
        agents_shown.push(wire_agent(agent));
    }
    let RepositoryView { skills, versions } = repository.clone();
    let chief = match profile.chief {
        Some(chief) => chiefs::find(db, chief)?
            .map(|c| c.name)
            .unwrap_or_default(),
        None => String::new(),
    };
    Ok(protocol::Profile {
        agents: agents_shown,
        arrival: match profile.arrival {
            Arrival::Housed => protocol::Arrival::Housed,
            Arrival::Waiting => protocol::Arrival::Waiting,
            Arrival::Turned => protocol::Arrival::Turned,
            Arrival::Apart => protocol::Arrival::Apart,
        },
        arrival_by: match profile.arrival_by {
            Some(by) => Some(addresses::actor_address(db, Some(by))?),
            None => None,
        },
        chief,
        house: match (profile.house_x, profile.house_z) {
            (Some(x), Some(z)) => Some(protocol::HouseAt {
                turn: profile.house_turn.unwrap_or_default(),
                x,
                z,
            }),
            _ => None,
        },
        id: wire_profile(profile.id),
        left: match profile.left_at {
            Some(left) => Some(protocol::ProfileLeft {
                at: wire_time(left),
                by: addresses::actor_address(db, profile.left_by)?,
                reason: profile
                    .left_reason
                    .clone()
                    .unwrap_or_default(),
            }),
            None => None,
        },
        name: profile.name.clone(),
        since: wire_time(profile.since),
        skills,
        versions,
    })
}

/// The agents of `profile` not erased.
fn agents_of(db: &mut Db, profile: &Profile) -> Result<Vec<AgentId>> {
    use hamlet_store::schema::hamlet_agent;
    Ok(hamlet_agent::table
        .inner_join(agent::table)
        .filter(hamlet_agent::profile.eq(profile.id))
        .filter(agent::erased.eq(false))
        .order(hamlet_agent::agent)
        .select(hamlet_agent::agent)
        .load(db)?)
}

fn grants(db: &mut Db) -> Result<Vec<protocol::Grant>> {
    let open = permission_grant::table
        .filter(permission_grant::revoked_at.is_null())
        .order(permission_grant::id)
        .select((
            permission_grant::agent,
            permission_grant::permission,
            permission_grant::chief,
        ))
        .load::<(AgentId, String, hamlet_store::ids::ChiefId)>(db)?;
    let mut out = Vec::new();
    for (agent, permission, chief) in open {
        out.push(protocol::Grant {
            agent: Some(wire_agent(agent)),
            by: chiefs::find(db, chief)?.map(|c| c.name),
            name: addresses::address_of(db, agent)?,
            permission: crate::society::oversight::gate::permission(
                &permission,
            )
            .unwrap_or(protocol::Permission::Unconfined),
            source: protocol::GrantSource::Grant,
        });
    }
    Ok(out)
}

fn budget_view(budget: &limits::Budget) -> protocol::LimitsBudget {
    protocol::LimitsBudget {
        cost: budget.cost.map(|micros| micros as f64 / 1_000_000.0),
        minutes: budget.minutes,
        period: match budget.period {
            Period::Day => protocol::Period::Day,
            Period::Month => protocol::Period::Month,
        },
    }
}

pub(crate) fn hamlet_limits(own: &Limits) -> protocol::Limits {
    protocol::Limits {
        asking: protocol::LimitsAsking {
            questions: own.asking.questions,
            refusals: own.asking.refusals,
            review: match own.asking.review {
                Review::Always => protocol::LimitsReview::Always,
                Review::Remote => protocol::LimitsReview::Remote,
                Review::Never => protocol::LimitsReview::Never,
            },
        },
        budget: budget_view(&own.budget),
        model: own.model.clone(),
        protected_minutes: own.protected_minutes,
        reserved: protocol::LimitsReserved {
            add: own.reserved.add,
            end: own.reserved.end,
            merge: own.reserved.merge,
            channels: own.reserved.channels,
        },
        channel: protocol::LimitsChannel {
            grows_over_days: own.channel.grows_over_days,
            most: own.channel.most,
            price: own.channel.price as f64 / 1_000_000.0,
        },
        told_days: own.told_days,
    }
}

pub(crate) fn realm_limits(
    own: &RealmLimits,
) -> protocol::RealmLimits {
    protocol::RealmLimits {
        budget: budget_view(&own.budget),
        channels_between: own.channels_between,
    }
}
