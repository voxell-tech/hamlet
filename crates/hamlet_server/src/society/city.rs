//! The city: every profile of the realm, with its house (H45).

use std::f64::consts::PI;

use anyhow::{Context, Result};
use diesel::deserialize::FromSqlRow;
use diesel::expression::AsExpression;
use diesel::prelude::*;
use diesel::sql_types::Text;
use hamlet_protocol::client::{Choice, HouseAt, Newcomers};
use hamlet_store::Db;
use hamlet_store::ids::{Actor, AgentId, ChiefId, ProfileId};
use hamlet_store::schema::{
    agent, hamlet, hamlet_agent, profile, wait,
};
use serde::{Deserialize, Serialize};
use serde_json::json;
use strum::{Display, EnumString, IntoStaticStr};

use super::addresses::profile_address;
use super::agents::EndHow;
use super::hamlet_agents::{self, LastDream};
use super::hand;
use super::names::check_name;
use super::oversight::{self, Raise, Ruling, WaitKind};
use super::record::{self, Decision, DecisionKind};
use super::rejection::Rejection;
use crate::realm::change::{Change, Done, checked, done, reject};
use crate::realm::jobs::{self, Fork, Job};

/// The most characters a character may have (C11, C13).
pub(crate) const CHARACTER_MOST: usize = 4000;

/// The round at the city's middle that its landmarks keep.
pub(crate) const MIDDLE: f64 = HouseAt::MIDDLE;

/// The least distance between the middles of two houses.
pub(crate) const APART: f64 = HouseAt::APART;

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
pub(crate) enum ProfileKind {
    Profile,
    /// The Hand's own knowledge, never given an agent or listed.
    Hand,
}
hamlet_store::named_text!(ProfileKind);

/// Where a profile stands with the city.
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
pub(crate) enum Arrival {
    /// It lives in its house in the city.
    Housed,
    /// It waits at the harbor to be let in.
    Waiting,
    /// It was turned away, and waits at the harbor for a chief.
    Turned,
    /// It is a blank agent's alone, and never of the city.
    Apart,
}
hamlet_store::named_text!(Arrival);

#[derive(Clone, Debug, PartialEq, Queryable, Selectable)]
#[diesel(table_name = profile)]
pub(crate) struct Profile {
    pub id: ProfileId,
    pub kind: ProfileKind,
    pub name: String,
    pub chief: Option<ChiefId>,
    pub since: i64,
    pub made_by: Actor,
    pub planted: bool,
    pub arrival: Arrival,
    pub arrival_by: Option<Actor>,
    pub house_x: Option<f64>,
    pub house_z: Option<f64>,
    pub house_turn: Option<f64>,
    pub fork_of: Option<ProfileId>,
    pub fork_at: Option<String>,
    pub left_at: Option<i64>,
    pub left_by: Option<Actor>,
    pub left_reason: Option<String>,
    pub erased: bool,
}

impl Profile {
    pub fn is_living(&self) -> bool {
        self.left_at.is_none()
    }

    /// The profile's address with its name beside it.
    pub fn label(&self) -> String {
        format!("{} ({})", profile_address(self.id), self.name)
    }

    /// The rejection for a profile that left the city or is the
    /// Hand's.
    pub fn gone(&self) -> Option<Rejection> {
        (!self.is_living() || self.kind != ProfileKind::Profile)
            .then(|| Rejection::ProfileGone { name: self.label() })
    }

    /// The rejection for a blank agent's profile, which is never of
    /// the city.
    pub fn apart(&self) -> Option<Rejection> {
        (self.arrival == Arrival::Apart)
            .then(|| Rejection::Apart { name: self.label() })
    }
}

/// Makes a profile named `name` for `chief`, starting from
/// `character`, or from a commit of another profile when it is a
/// fork.
pub(crate) fn make(
    cx: &mut Change<'_>,
    name: &str,
    chief: ChiefId,
    character: &str,
    fork: Option<Fork>,
) -> Done<ProfileId> {
    let id = done!(insert(cx, name, chief, character, fork));
    arrive(cx, id)?;
    Ok(Ok(id))
}

/// Makes a profile of the city of what `agent` learned (H45).
pub(crate) fn make_of_agent(
    cx: &mut Change<'_>,
    agent: AgentId,
    name: &str,
    owner: ChiefId,
    commit: Option<String>,
    reason: &str,
) -> Done<ProfileId> {
    let found = hamlet_agents::get(cx.db, agent)?;
    let profile = get(cx.db, found.profile)?;
    if let Some(rejection) = profile.gone() {
        reject!(rejection);
    }
    let id = if profile.arrival == Arrival::Apart {
        let name = checked!(check_name(name));
        diesel::update(profile::table.find(profile.id))
            .set(profile::name.eq(name))
            .execute(cx.db)?;
        arrive(cx, profile.id)?;
        jobs::add(cx, &Job::BringHome { agent })?;
        profile.id
    } else {
        let Some(commit) = commit else {
            reject!(Rejection::NoBranch {
                name: super::addresses::name_of(cx.db, agent)?,
            });
        };
        let fork = Fork {
            from: profile.id,
            commit,
        };
        done!(make(cx, name, owner, "", Some(fork)))
    };
    record::keep(
        cx,
        Decision::new(DecisionKind::MadeProfile, reason)
            .hamlet(&found.hamlet)
            .subject(agent)
            .profile(id),
    )?;
    let profile = get(cx.db, id)?.name;
    crate::conversations::chats::event(
        cx,
        agent,
        hamlet_protocol::client::ItemEvent::Profile { profile },
    )?;
    Ok(Ok(id))
}

/// Lets the new profile `id` into the city, or has it wait at the
/// harbor as the realm's settings say (H45).
fn arrive(cx: &mut Change<'_>, id: ProfileId) -> Result<()> {
    match newcomer(cx)? {
        Some((maker, policy)) => {
            diesel::update(profile::table.find(id))
                .set((
                    profile::arrival.eq(Arrival::Waiting),
                    profile::arrival_by.eq(cx.actor),
                ))
                .execute(cx.db)?;
            // Under the Hand, its errand is begun where the settings
            // and the models are at hand.
            if policy == Newcomers::Chief {
                let about = get(cx.db, id)?.label();
                oversight::raise(
                    cx,
                    Raise {
                        kind: WaitKind::Newcomer,
                        danger: None,
                        agent: maker,
                        profile: Some(id),
                        conversation: None,
                        task: None,
                        about,
                        change: None,
                        answers: vec![
                            Choice::Welcome,
                            Choice::Dismiss,
                        ],
                        questions: None,
                        setup: None,
                        server: None,
                        overview: None,
                    },
                )?;
            }
        }
        None => house(cx, id)?,
    }
    cx.touched.profiles.insert(id);
    Ok(())
}

/// Makes the profile of a blank agent, apart from the city.
pub(crate) fn make_apart(
    cx: &mut Change<'_>,
    name: &str,
    chief: ChiefId,
    character: &str,
) -> Done<ProfileId> {
    let id = done!(insert(cx, name, chief, character, None));
    diesel::update(profile::table.find(id))
        .set((
            profile::arrival.eq(Arrival::Apart),
            profile::arrival_by.eq(cx.actor),
        ))
        .execute(cx.db)?;
    cx.touched.profiles.insert(id);
    Ok(Ok(id))
}

/// Keeps a new profile named `name` and the job that plants its
/// repository, as [`make`] says.
fn insert(
    cx: &mut Change<'_>,
    name: &str,
    chief: ChiefId,
    character: &str,
    fork: Option<Fork>,
) -> Done<ProfileId> {
    let name = checked!(check_name(name));
    if character.chars().count() > CHARACTER_MOST {
        reject!(Rejection::LongCharacter);
    }
    let id = diesel::insert_into(profile::table)
        .values((
            profile::kind.eq(ProfileKind::Profile),
            profile::name.eq(name),
            profile::chief.eq(chief),
            profile::since.eq(cx.at),
            profile::made_by.eq(cx.actor),
            profile::fork_of.eq(fork.as_ref().map(|f| f.from)),
            profile::fork_at
                .eq(fork.as_ref().map(|f| f.commit.clone())),
        ))
        .returning(profile::id)
        .get_result::<ProfileId>(cx.db)?;
    let kind = if fork.is_some() {
        DecisionKind::Forked
    } else {
        DecisionKind::ProfileMade
    };
    jobs::add(
        cx,
        &Job::Plant {
            profile: id,
            character: character.to_owned(),
            fork,
        },
    )?;
    record::keep(cx, Decision::new(kind, "").profile(id))?;
    Ok(Ok(id))
}

/// The agent making a profile now and who lets it in, when it waits
/// at the harbor.
fn newcomer(
    cx: &mut Change<'_>,
) -> Result<Option<(AgentId, Newcomers)>> {
    let Actor::Agent(maker) = cx.actor else {
        return Ok(None);
    };
    if maker == hand::id(cx.db)? {
        return Ok(None);
    }
    let policy = crate::realm::settings::stored(cx.db)?.newcomers;
    Ok((policy != Newcomers::Open).then_some((maker, policy)))
}

/// Whether the Hand is to judge the newcomer `id`.
pub(crate) fn awaits_hand(
    db: &mut Db,
    id: ProfileId,
) -> Result<bool> {
    Ok(get(db, id)?.arrival == Arrival::Waiting
        && crate::realm::settings::stored(db)?.newcomers
            == Newcomers::Hand)
}

/// Gives the profile `id` the next free spot in the city, its door
/// toward the middle, and lets it in.
fn house(cx: &mut Change<'_>, id: ProfileId) -> Result<()> {
    let (x, z) = free_spot(cx.db)?;
    diesel::update(profile::table.find(id))
        .set((
            profile::arrival.eq(Arrival::Housed),
            profile::arrival_by.eq(cx.actor),
            profile::house_x.eq(x),
            profile::house_z.eq(z),
            profile::house_turn.eq(facing_middle(x, z)),
        ))
        .execute(cx.db)?;
    cx.touched.profiles.insert(id);
    Ok(())
}

/// The turn about the vertical that faces a door at `x, z` toward the
/// city's middle.
fn facing_middle(x: f64, z: f64) -> f64 {
    (-x).atan2(-z)
}

/// The spots of every house that stands in the city, a profile's that
/// left included, but `but`'s own.
fn houses(
    db: &mut Db,
    but: Option<ProfileId>,
) -> Result<Vec<(f64, f64)>> {
    let kept = profile::table
        .filter(profile::erased.eq(false))
        .filter(profile::arrival.eq(Arrival::Housed))
        .select((profile::id, profile::house_x, profile::house_z))
        .load::<(ProfileId, Option<f64>, Option<f64>)>(db)?;
    Ok(kept
        .into_iter()
        .filter(|(id, ..)| Some(*id) != but)
        .filter_map(|(_, x, z)| Some((x?, z?)))
        .collect())
}

/// Whether a house at `x, z` keeps clear of the middle and of every
/// house in `taken`.
fn is_clear(taken: &[(f64, f64)], x: f64, z: f64) -> bool {
    HouseAt::is_clear(taken.iter().copied(), x, z)
}

/// The first spot on a golden-angle spiral out from the middle that
/// keeps clear of every house.
pub(crate) fn free_spot(db: &mut Db) -> Result<(f64, f64)> {
    let taken = houses(db, None)?;
    let golden = PI * (3.0 - 5f64.sqrt());
    let first = MIDDLE + APART * 0.5;
    // Each spot holds about this much ground, so the spiral packs
    // close without crowding.
    let share = APART * APART * 1.1 / PI;
    for k in 0..100_000_u32 {
        let k = f64::from(k);
        let radius = (first * first + k * share).sqrt();
        let (x, z) = (
            radius * (k * golden).cos(),
            radius * (k * golden).sin(),
        );
        if is_clear(&taken, x, z) {
            return Ok((x, z));
        }
    }
    anyhow::bail!("the city has no free spot left")
}

/// Lets the newcomer `id` into the city at the next free spot.
pub(crate) fn welcome(
    cx: &mut Change<'_>,
    id: ProfileId,
    reason: &str,
) -> Done<()> {
    let profile = get(cx.db, id)?;
    if let Some(rejection) =
        profile.gone().or_else(|| profile.apart())
    {
        reject!(rejection);
    }
    if profile.arrival == Arrival::Housed {
        reject!(Rejection::Housed {
            name: profile.label()
        });
    }
    house(cx, id)?;
    settle_newcomer(cx, id, Ruling::Welcome)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::Welcomed, reason).profile(id),
    )?;
    Ok(Ok(()))
}

/// Keeps the profile `id` at the harbor: a newcomer turned away, or
/// one sent back out of its house.
pub(crate) fn turn_away(
    cx: &mut Change<'_>,
    id: ProfileId,
    reason: &str,
) -> Done<()> {
    let profile = get(cx.db, id)?;
    if let Some(rejection) =
        profile.gone().or_else(|| profile.apart())
    {
        reject!(rejection);
    }
    if profile.arrival == Arrival::Turned {
        reject!(Rejection::TurnedAway {
            name: profile.label()
        });
    }
    diesel::update(profile::table.find(id))
        .set((
            profile::arrival.eq(Arrival::Turned),
            profile::arrival_by.eq(cx.actor),
            profile::house_x.eq(None::<f64>),
            profile::house_z.eq(None::<f64>),
            profile::house_turn.eq(None::<f64>),
        ))
        .execute(cx.db)?;
    settle_newcomer(cx, id, Ruling::Dismiss)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::TurnedAway, reason).profile(id),
    )?;
    cx.touched.profiles.insert(id);
    Ok(Ok(()))
}

/// Ends the open wait about the newcomer `id`, as `ruling`.
fn settle_newcomer(
    cx: &mut Change<'_>,
    id: ProfileId,
    ruling: Ruling,
) -> Result<()> {
    let open = wait::table
        .filter(wait::open.eq(true))
        .filter(wait::kind.eq(WaitKind::Newcomer))
        .filter(wait::profile.eq(id))
        .select(wait::id)
        .load(cx.db)?;
    let chief = match cx.actor {
        Actor::Chief(chief) => Some(chief),
        _ => None,
    };
    for wait in open {
        oversight::settle(cx, wait, ruling, "", chief)?;
    }
    Ok(())
}

/// Makes the Hand's own knowledge, once, with the realm.
pub(crate) fn make_hand(
    cx: &mut Change<'_>,
    character: &str,
) -> Result<ProfileId> {
    let id = diesel::insert_into(profile::table)
        .values((
            profile::kind.eq(ProfileKind::Hand),
            profile::name.eq("hand"),
            profile::since.eq(cx.at),
            profile::made_by.eq(cx.actor),
        ))
        .returning(profile::id)
        .get_result::<ProfileId>(cx.db)?;
    jobs::add(
        cx,
        &Job::Plant {
            profile: id,
            character: character.to_owned(),
            fork: None,
        },
    )?;
    cx.touched.profiles.insert(id);
    Ok(id)
}

pub(crate) fn find(
    db: &mut Db,
    id: ProfileId,
) -> Result<Option<Profile>> {
    Ok(profile::table
        .find(id)
        .select(Profile::as_select())
        .first(db)
        .optional()?)
}

pub(crate) fn get(db: &mut Db, id: ProfileId) -> Result<Profile> {
    find(db, id)?.with_context(|| format!("no profile {id}"))
}

/// The living profile `id`, if it is one and not the Hand's.
pub(crate) fn living(
    db: &mut Db,
    id: ProfileId,
) -> Result<Option<Profile>> {
    Ok(find(db, id)?.filter(|found| {
        found.is_living() && found.kind == ProfileKind::Profile
    }))
}

/// Gives the living profile `id` a new name (C10).
pub(crate) fn rename(
    cx: &mut Change<'_>,
    id: ProfileId,
    name: &str,
) -> Done<()> {
    let profile = get(cx.db, id)?;
    if let Some(rejection) = profile.gone() {
        reject!(rejection);
    }
    let name = checked!(check_name(name));
    diesel::update(profile::table.find(id))
        .set(profile::name.eq(name))
        .execute(cx.db)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::ProfileNamed, "")
            .profile(id)
            .detail(json!({ "name": name })),
    )?;
    cx.touched.profiles.insert(id);
    for agent in hamlet_agents::living_of(cx.db, id)? {
        cx.touched.agents.insert(agent.agent);
    }
    Ok(Ok(()))
}

/// Every profile of the city, living and archived, but none erased.
pub(crate) fn all(db: &mut Db) -> Result<Vec<Profile>> {
    Ok(profile::table
        .filter(profile::kind.eq(ProfileKind::Profile))
        .filter(profile::erased.eq(false))
        .order(profile::id)
        .select(Profile::as_select())
        .load(db)?)
}

/// Sets where the house of `id` stands in the city, and the way its
/// door faces: toward the middle unless `turn` says.
pub(crate) fn place(
    cx: &mut Change<'_>,
    id: ProfileId,
    x: f64,
    z: f64,
    turn: Option<f64>,
) -> Done<()> {
    let profile = get(cx.db, id)?;
    if let Some(rejection) =
        profile.gone().or_else(|| profile.apart())
    {
        reject!(rejection);
    }
    if profile.arrival != Arrival::Housed {
        reject!(Rejection::AtHarbor {
            name: profile.label()
        });
    }
    if !(x.is_finite()
        && z.is_finite()
        && turn.is_none_or(f64::is_finite))
    {
        reject!(Rejection::BadAddress {
            address: format!("{x}, {z}")
        });
    }
    let taken = houses(cx.db, Some(id))?;
    if !is_clear(&taken, x, z) {
        reject!(Rejection::Crowded {
            name: profile.label()
        });
    }
    diesel::update(profile::table.find(id))
        .set((
            profile::house_x.eq(x),
            profile::house_z.eq(z),
            profile::house_turn
                .eq(turn.unwrap_or_else(|| facing_middle(x, z))),
        ))
        .execute(cx.db)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::HouseMoved, "").profile(id),
    )?;
    cx.touched.profiles.insert(id);
    Ok(Ok(()))
}

/// Archives the profile `id`, ending its living agents first.
pub(crate) fn archive(
    cx: &mut Change<'_>,
    id: ProfileId,
    reason: &str,
) -> Done<()> {
    let profile = get(cx.db, id)?;
    if let Some(rejection) = profile.gone() {
        reject!(rejection);
    }
    for agent in hamlet_agents::living_of(cx.db, id)? {
        done!(hamlet_agents::end(
            cx,
            agent.agent,
            EndHow::Profile,
            LastDream::Without,
            reason,
        ));
    }
    diesel::update(profile::table.find(id))
        .set((
            profile::left_at.eq(cx.at),
            profile::left_by.eq(cx.actor),
            profile::left_reason.eq(reason),
        ))
        .execute(cx.db)?;
    record::keep(
        cx,
        Decision::new(DecisionKind::ProfileArchived, reason)
            .profile(id),
    )?;
    cx.touched.profiles.insert(id);
    Ok(Ok(()))
}

/// Brings back the archived profile `id`, with the agents its
/// archiving ended in hamlets that still live.
pub(crate) fn restore(
    cx: &mut Change<'_>,
    id: ProfileId,
    reason: &str,
) -> Done<()> {
    let profile = get(cx.db, id)?;
    if profile.erased {
        reject!(Rejection::ProfileErased {
            name: profile.label()
        });
    }
    if profile.is_living() {
        reject!(Rejection::ProfileLiving {
            name: profile.label()
        });
    }
    diesel::update(profile::table.find(id))
        .set((
            profile::left_at.eq(None::<i64>),
            profile::left_by.eq(None::<Actor>),
            profile::left_reason.eq(None::<String>),
        ))
        .execute(cx.db)?;
    let ended_with = hamlet_agent::table
        .inner_join(agent::table)
        .inner_join(hamlet::table)
        .filter(hamlet_agent::profile.eq(id))
        .filter(agent::ended_how.eq(EndHow::Profile))
        .filter(agent::erased.eq(false))
        .filter(hamlet::removed_at.is_null())
        .order(hamlet_agent::agent)
        .select(hamlet_agent::agent)
        .load(cx.db)?;
    for agent in ended_with {
        done!(hamlet_agents::come_back(cx, agent, reason));
    }
    record::keep(
        cx,
        Decision::new(DecisionKind::ProfileRestored, reason)
            .profile(id),
    )?;
    cx.touched.profiles.insert(id);
    Ok(Ok(()))
}

/// Erases the archived profile `id` for good, with every agent of it.
pub(crate) fn erase(cx: &mut Change<'_>, id: ProfileId) -> Done<()> {
    let profile = get(cx.db, id)?;
    if profile.erased {
        reject!(Rejection::ProfileErased {
            name: profile.label()
        });
    }
    if profile.is_living() {
        reject!(Rejection::ProfileLiving {
            name: profile.label()
        });
    }
    let kept = hamlet_agent::table
        .inner_join(agent::table)
        .filter(hamlet_agent::profile.eq(id))
        .filter(agent::erased.eq(false))
        .select(hamlet_agent::agent)
        .load(cx.db)?;
    for agent in kept {
        done!(hamlet_agents::erase(cx, agent));
    }
    diesel::update(profile::table.find(id))
        .set(profile::erased.eq(true))
        .execute(cx.db)?;
    jobs::add(cx, &Job::EraseProfile { profile: id })?;
    record::keep(
        cx,
        Decision::new(DecisionKind::ProfileErased, "").profile(id),
    )?;
    cx.touched.profiles.insert(id);
    Ok(Ok(()))
}

/// Marks the repository of `id` made.
pub(crate) fn planted(db: &mut Db, id: ProfileId) -> Result<()> {
    diesel::update(profile::table.find(id))
        .set(profile::planted.eq(true))
        .execute(db)?;
    Ok(())
}
