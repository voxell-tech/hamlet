//! The realm as a client sees it.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use diesel::prelude::*;
use hamlet_git::{MAIN, Repository};
use hamlet_protocol::client as protocol;
use hamlet_store::Db;
use hamlet_store::ids::{AgentId, HamletId, ProfileId};
use hamlet_store::schema::{
    agent, hamlet_agent, message, permission_grant,
};

use crate::conversations::activity::{self, Activity};
use crate::conversations::{errands, inputs, models};
use crate::realm::layout::Layout;
use crate::realm::settings::EffectiveSettings;
use crate::society::access::Access;
use crate::society::addresses::{self, wire_agent, wire_profile};
use crate::society::agents::{Agent, AgentKind, Effort, EndHow};
use crate::society::hall::{self, Arrival, Profile};
use crate::society::hamlet_agents::HamletAgent;
use crate::society::hamlets::{self, Hamlet};
use crate::society::limits::{
    self, Limits, Period, RealmLimits, Review,
};
use crate::society::spend::{self, Amount, Counted, Ledger};
use crate::society::ways::{self, Way};
use crate::society::workers::Worker;
use crate::society::{chiefs, hamlet_agents, hand, tree, workers};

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
    pub devices: Vec<protocol::Device>,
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

/// What several agents' views read, each found once for a state.
struct Shared<'a> {
    at: i64,
    ledger: &'a mut Ledger,
    hand: AgentId,
    places: BTreeMap<HamletId, Place>,
    /// What counts as spent by an agent whose turns the realm pays.
    realm: Option<Counted>,
}

/// What an agent's view reads of its hamlet.
struct Place {
    lead: AgentId,
    /// The model it names for its agents.
    model: Option<String>,
    counted: Counted,
}

impl<'a> Shared<'a> {
    fn new(
        db: &mut Db,
        ledger: &'a mut Ledger,
        at: i64,
    ) -> Result<Self> {
        ledger.catch_up(db)?;
        Ok(Self {
            at,
            ledger,
            hand: hand::id(db)?,
            places: BTreeMap::new(),
            realm: None,
        })
    }

    fn place(
        &mut self,
        db: &mut Db,
        hamlet: &HamletId,
    ) -> Result<&Place> {
        if !self.places.contains_key(hamlet) {
            let own = limits::of(db, hamlet)?;
            let period = own.budget.period;
            let place = Place {
                lead: tree::lead(db, hamlet)?,
                model: own.model,
                counted: Counted::of(
                    db,
                    Some(hamlet),
                    period,
                    self.at,
                )?,
            };
            self.places.insert(hamlet.clone(), place);
        }
        Ok(&self.places[hamlet])
    }

    /// What `agent` spent in its period, whose turns `payer` pays.
    fn spent(
        &mut self,
        db: &mut Db,
        agent: AgentId,
        payer: Option<&HamletId>,
    ) -> Result<Amount> {
        let counted = match (payer, self.realm) {
            (Some(hamlet), _) => self.place(db, hamlet)?.counted,
            (None, Some(counted)) => counted,
            (None, None) => {
                let period = limits::realm(db)?.budget.period;
                let counted = Counted::of(db, None, period, self.at)?;
                self.realm = Some(counted);
                counted
            }
        };
        self.ledger.of_agent(db, agent, counted)
    }
}

/// The whole state at `at`.
pub(crate) fn compose(
    db: &mut Db,
    sources: &Sources<'_>,
    repositories: &mut RepositoryViews,
    ledger: &mut Ledger,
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
    let mut in_hamlets = hamlet_agent::table
        .select(HamletAgent::as_select())
        .load::<HamletAgent>(db)?
        .into_iter()
        .map(|placed| (placed.agent, placed))
        .collect::<BTreeMap<_, _>>();
    let mut shared = Shared::new(db, ledger, at)?;
    for found in &kept {
        let row = match in_hamlets.remove(&found.id) {
            Some(placed) => KindRow::Hamlet(placed),
            None => KindRow::of(db, found)?,
        };
        agents_shown.push(agent_view(
            db,
            &sources.agents,
            &mut shared,
            found,
            row,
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
    for profile in hall::all(db)? {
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
        devices: sources.devices.clone(),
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
    ledger: &mut Ledger,
    id: AgentId,
    at: i64,
) -> Result<Option<protocol::Agent>> {
    let found = agent::table
        .find(id)
        .filter(agent::erased.eq(false))
        .select(Agent::as_select())
        .first::<Agent>(db)
        .optional()?;
    let Some(found) = found else {
        return Ok(None);
    };
    let row = KindRow::of(db, &found)?;
    let mut shared = Shared::new(db, ledger, at)?;
    agent_view(db, sources, &mut shared, &found, row).map(Some)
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

impl KindRow {
    fn of(db: &mut Db, found: &Agent) -> Result<Self> {
        Ok(match found.kind {
            AgentKind::Hand => Self::Hand,
            AgentKind::Hamlet => {
                Self::Hamlet(hamlet_agents::get(db, found.id)?)
            }
            AgentKind::Worker => {
                Self::Worker(workers::get(db, found.id)?)
            }
        })
    }

    /// The hamlet that pays for its turns, none when the realm does.
    fn payer(&self) -> Option<&HamletId> {
        match self {
            Self::Hand => None,
            Self::Hamlet(agent) => Some(&agent.hamlet),
            Self::Worker(worker) => worker.hamlet.as_ref(),
        }
    }
}

fn agent_view(
    db: &mut Db,
    sources: &AgentSources<'_>,
    shared: &mut Shared<'_>,
    found: &Agent,
    row: KindRow,
) -> Result<protocol::Agent> {
    let id = found.id;
    let address = addresses::address_of_kind(id, found.kind);
    let (hamlet, profile, parent, purpose, lead) = match &row {
        KindRow::Hand => {
            let profile = hand::profile(db)?;
            (None, Some(profile), None, String::new(), false)
        }
        KindRow::Hamlet(agent) => {
            let lead = shared.place(db, &agent.hamlet)?.lead == id;
            let parent = Some(agent.parent.unwrap_or(shared.hand));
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
    let (settings, overrides) =
        (&sources.env.settings, &sources.env.overrides);
    let model = match &row {
        KindRow::Hamlet(agent) => Some(models::of_hamlet_agent(
            settings,
            overrides,
            agent,
            shared.place(db, &agent.hamlet)?.model.as_deref(),
        )),
        _ => models::choose(db, settings, overrides, id)
            .ok()
            .map(|choice| choice.model),
    };
    // Empty while no model is set up for it.
    let model = model
        .filter(|model| {
            !model.provider.is_empty() && !model.id.is_empty()
        })
        .map(|model| format!("{}::{}", model.provider, model.id))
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
    let spent = shared.spent(db, id, row.payer())?;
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
        KindRow::Hand => hand::access(db)?,
        KindRow::Worker(_) => Access::Auto,
    };
    let own_model = match &row {
        KindRow::Hand => hand::model(db)?,
        KindRow::Hamlet(agent) => {
            agent.chosen_model().map(String::from)
        }
        KindRow::Worker(worker) => worker.model.clone(),
    };
    let worktree = match &row {
        KindRow::Hand => Some(sources.layout.hand()),
        KindRow::Hamlet(agent) => {
            Some(sources.layout.worktree(&agent.hamlet, id))
        }
        KindRow::Worker(_) => None,
    };
    let skills = worktree
        .map(|worktree| worktree_skills(&worktree))
        .unwrap_or_default();
    let (pin, name, allowance) = match row {
        KindRow::Hamlet(agent) => (
            agent.pin,
            agent.name,
            agent.allowance.map(|micros| micros as f64 / 1_000_000.0),
        ),
        KindRow::Worker(worker) => (None, worker.name, None),
        KindRow::Hand => (None, None, None),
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
    let living = hamlet_agents::living_in(db, &place.id)?;
    let channels_shown = roads(
        db,
        &living.iter().map(|agent| agent.agent).collect::<Vec<_>>(),
    )?;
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

/// What two agents sent each other.
struct Carried {
    messages: u64,
    /// When the last was sent, and by whom.
    last: Option<(i64, AgentId)>,
}

/// The roads of the agents `living` of one hamlet: each way of the
/// tree they stand in, and each other pair of living agents that
/// sent each other messages, with what they carried. A pair needs no
/// way to message, so a message between two agents with none is shown
/// as a road of its own kind, for the window to walk the tree path
/// for.
fn roads(
    db: &mut Db,
    living: &[AgentId],
) -> Result<Vec<protocol::Channel>> {
    use diesel::dsl::{count_star, max};

    // One row per direction a pair sent messages in.
    let rows = message::table
        .filter(
            message::sender
                .eq_any(living)
                .or(message::receiver.eq_any(living)),
        )
        .group_by((message::sender, message::receiver))
        .select((
            message::sender,
            message::receiver,
            count_star(),
            max(message::at),
        ))
        .load::<(AgentId, AgentId, i64, Option<i64>)>(db)?;
    let mut carried = BTreeMap::<(AgentId, AgentId), Carried>::new();
    for (sender, receiver, count, last) in rows {
        let pair = (sender.min(receiver), sender.max(receiver));
        let road = carried.entry(pair).or_insert(Carried {
            messages: 0,
            last: None,
        });
        road.messages += u64::try_from(count).unwrap_or_default();
        if let Some(at) = last
            && road.last.is_none_or(|(before, _)| at >= before)
        {
            road.last = Some((at, sender));
        }
    }
    let mut kinds = BTreeMap::new();
    for agent in living {
        for (other, way) in ways::ways(db, *agent)? {
            let kind = match way {
                Way::Tree => protocol::ChannelKind::Tree,
                Way::Leads => protocol::ChannelKind::Leads,
            };
            kinds.insert(
                (*agent.min(&other), *agent.max(&other)),
                kind,
            );
        }
    }
    // A pair that only sent messages: both ends live, none a worker.
    for pair in carried.keys() {
        if kinds.contains_key(pair) {
            continue;
        }
        let mut both = true;
        for end in [pair.0, pair.1] {
            let found = crate::society::agents::get(db, end)?;
            both &=
                found.is_living() && found.kind != AgentKind::Worker;
        }
        if both {
            kinds.insert(*pair, protocol::ChannelKind::Messages);
        }
    }
    Ok(kinds
        .into_iter()
        .map(|(pair, kind)| {
            let road = carried.get(&pair);
            let messages = road.map_or(0, |road| road.messages);
            protocol::Channel {
                a: wire_agent(pair.0),
                b: wire_agent(pair.1),
                kind,
                last_from: road
                    .and_then(|road| road.last)
                    .map(|(_, sender)| wire_agent(sender)),
                level: channel_level(
                    usize::try_from(messages).unwrap_or(usize::MAX),
                ),
                messages,
            }
        })
        .collect())
}

/// How worn a road is, by how much it carries.
fn channel_level(messages: usize) -> protocol::ChannelLevel {
    match messages {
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
        },
        told_days: own.told_days,
    }
}

pub(crate) fn realm_limits(
    own: &RealmLimits,
) -> protocol::RealmLimits {
    protocol::RealmLimits {
        budget: budget_view(&own.budget),
    }
}

#[cfg(test)]
mod tests {
    use hamlet_store::ids::Actor;
    use hamlet_store::schema::tool_call;

    use super::*;
    use crate::conversations::chats;
    use crate::conversations::messages::{self, MessageKind, Send};
    use crate::conversations::tasks::{self, Origin};
    use crate::realm::settings::{
        EffectiveSettings, Overrides, Settings,
    };
    use crate::testing::Realm;

    /// `from` notifies `to`, as the call `key`.
    fn notify(
        realm: &mut Realm,
        from: AgentId,
        to: AgentId,
        key: &str,
    ) {
        let env = EffectiveSettings {
            settings: Settings::default(),
            overrides: Overrides {
                faux: true,
                ..Overrides::default()
            },
        };
        realm
            .by(Actor::Agent(from), |cx| {
                let at = chats::current(cx, &env, from)?;
                let task = tasks::mint(
                    cx,
                    Origin::Notice,
                    from,
                    None,
                    None,
                )?;
                diesel::insert_into(tool_call::table)
                    .values((
                        tool_call::runtime.eq("pi"),
                        tool_call::key.eq(key),
                        tool_call::conversation.eq(at),
                        tool_call::digest.eq(Vec::<u8>::new()),
                        tool_call::tool.eq("notify"),
                    ))
                    .execute(cx.db)?;
                messages::send(
                    cx,
                    &env,
                    Send {
                        kind: MessageKind::Notification,
                        runtime: "pi",
                        key,
                        sender: from,
                        receiver: to,
                        from: at,
                        address: "",
                        task,
                        text: key,
                        images: &[],
                        steer: false,
                    },
                )?;
                Ok(Ok(()))
            })
            .unwrap();
    }

    #[test]
    fn the_roads_are_the_tree_and_every_pair_that_sent_messages() {
        let mut realm = Realm::new();
        let docs = realm.found("docs", "ada");
        let scout = realm.add_agent(&docs, "scout");
        let mill = realm.add_agent(&scout, "mill");
        let site = realm.found("site", "bea");
        let (ada, scout, mill, bea) =
            (docs.agent, scout.agent, mill.agent, site.agent);
        // No way joins ada and mill, nor ada and a worker's pair.
        notify(&mut realm, mill, ada, "one");
        notify(&mut realm, ada, mill, "two");
        notify(&mut realm, ada, mill, "three");
        notify(&mut realm, scout, bea, "four");
        let hand = realm.hand;
        let roads = roads(realm.db(), &[ada, scout, mill]).unwrap();
        let find = |a: AgentId, b: AgentId| {
            let (a, b) = (wire_agent(a.min(b)), wire_agent(a.max(b)));
            roads.iter().find(|r| r.a == a && r.b == b)
        };
        // The tree and the leads, carrying nothing.
        for (a, b, kind) in [
            (hand, ada, protocol::ChannelKind::Tree),
            (ada, scout, protocol::ChannelKind::Tree),
            (scout, mill, protocol::ChannelKind::Tree),
            (ada, bea, protocol::ChannelKind::Leads),
        ] {
            let road = find(a, b).unwrap();
            assert_eq!(road.kind, kind);
            assert_eq!(road.messages, 0);
        }
        // Agents with no way between them, by what they carried.
        let road = find(ada, mill).unwrap();
        assert_eq!(road.kind, protocol::ChannelKind::Messages);
        assert_eq!(road.messages, 3);
        assert_eq!(road.last_from, Some(wire_agent(ada)));
        assert_eq!(road.level, protocol::ChannelLevel::Dirt);
        // Across hamlets too, where no lead is at an end.
        let road = find(scout, bea).unwrap();
        assert_eq!(road.kind, protocol::ChannelKind::Messages);
        assert_eq!(road.messages, 1);
        assert_eq!(roads.len(), 6);
        // An end that left takes its road along.
        realm
            .chief(|cx| {
                hamlet_agents::end(
                    cx,
                    mill,
                    EndHow::Ended,
                    hamlet_agents::LastDream::Without,
                    "done",
                )
            })
            .unwrap();
        let roads = roads_after(&mut realm, &[ada, scout]);
        assert!(
            !roads.iter().any(|r| r.b == wire_agent(mill)
                || r.a == wire_agent(mill))
        );
    }

    fn roads_after(
        realm: &mut Realm,
        living: &[AgentId],
    ) -> Vec<protocol::Channel> {
        roads(realm.db(), living).unwrap()
    }
}
