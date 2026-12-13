//! Towns founded and agents housed: who lives on which plot, who left
//! and who came back.

use std::collections::HashMap;

use bevy::prelude::*;
use hamlet_client::realm::{
    HamletId, Identity, Kind, Lead, Left, Lived, LivesIn, MergedInto,
    Parent, Spot,
};
use hamlet_protocol::client::AgentKind;

use super::{Housed, Returning, Sited, Unhoused, Wing};
use crate::generator::land::Land;
use crate::generator::society::{AgentId, Outcome, Society};
use crate::generator::{Passage, Robot};
use crate::keeper::Act;

/// Archives `gone` in the society: a wing on the house that took it
/// in, or a ruin. Returns the house, when there is a wing.
fn archive(
    society: &mut Society,
    land: &Land,
    gone: AgentId,
    host: Option<AgentId>,
) -> Option<AgentId> {
    let host = host.filter(|host| {
        society.merge(land, *host, gone) == Outcome::Changed
    });
    if host.is_none() {
        society.remove_agent(land, gone);
    }
    host
}

/// Lets an agent that found no plot try again once its hamlet has
/// one.
pub(super) fn make_room(
    mut commands: Commands,
    land: Res<Land>,
    society: Res<Society>,
    hamlets: Query<&Sited>,
    unhoused: Query<
        (Entity, &LivesIn, Option<&Parent>),
        With<Unhoused>,
    >,
    identities: Query<(&Identity, &Housed)>,
) {
    for (agent, lives, parent) in &unhoused {
        let up = parent.and_then(|parent| {
            identities
                .iter()
                .find(|(id, _)| id.0 == parent.0)
                .map(|(_, housed)| housed.0)
        });
        let room = hamlets
            .get(lives.0)
            .is_ok_and(|sited| society.has_room(&land, sited.0, up));
        if room {
            commands.entity(agent).try_remove::<Unhoused>();
        }
    }
}

/// Founds each hamlet's town and gives every agent the world has
/// not met a plot.
pub(super) fn house(
    mut commands: Commands,
    mut land: ResMut<Land>,
    mut society: ResMut<Society>,
    hamlets: Query<(Entity, Option<&Sited>, &Spot), With<HamletId>>,
    housed: Query<(Entity, &Housed)>,
    homeless: Query<
        (
            Entity,
            &Identity,
            &LivesIn,
            Has<Left>,
            Option<&MergedInto>,
            &Lived,
            &Kind,
            Option<&Parent>,
        ),
        (Without<Housed>, Without<Unhoused>),
    >,
    identities: Query<(Entity, &Identity)>,
    names: Query<&Name>,
) {
    if homeless.is_empty() {
        return;
    }
    let mut homes = housed
        .iter()
        .map(|(entity, housed)| (entity, housed.0))
        .collect::<HashMap<_, _>>();
    for (hamlet, sited, spot) in &hamlets {
        let town = match sited {
            Some(sited) => sited.0,
            None => {
                // At the spot its chief set it down, or on the first
                // free site.
                let town = match spot.0 {
                    Some((x, z)) => {
                        let at =
                            land.hamlet_centre() + Vec2::new(x, z);
                        society.found_town_at(&mut land, at)
                    }
                    None => society.found_town(&mut land),
                };
                commands.entity(hamlet).try_insert(Sited(town));
                town
            }
        };
        let Some(lead) = society.town(town).map(|t| t.lead) else {
            continue;
        };
        // Agents are housed, and those who left are seen out, in the
        // order it happened, so that a newcomer takes the lowest plot
        // free at the time, as it did when the world last saw it.
        let new = homeless
            .iter()
            .filter(|(.., kind, _)| kind.0 == AgentKind::Hamlet)
            .filter(|(_, _, lives, ..)| lives.0 == hamlet)
            .collect::<Vec<_>>();
        let mut story = new
            .iter()
            .flat_map(|(entity, id, _, left, into, lived, _, up)| {
                let came = (lived.since, id.0, false);
                let went = left.then(|| {
                    let at = lived.until.unwrap_or(u64::MAX);
                    (at, id.0, true)
                });
                let host = into.map(|m| m.0);
                let up = up.and_then(|up| {
                    identities
                        .iter()
                        .find(|(_, id)| id.0 == up.0)
                        .map(|(parent, _)| parent)
                });
                core::iter::once(came)
                    .chain(went)
                    .map(move |when| (when, *entity, host, up))
            })
            .collect::<Vec<_>>();
        story.sort_by_key(|(when, ..)| *when);
        for ((_, _, goes), entity, host, up) in story {
            if !goes {
                // The first to come, the lead it was founded with,
                // is housed in the hall. A later lead trades houses
                // with it, in `seat`.
                let hall_free =
                    !homes.values().any(|home| *home == lead);
                // In its parent's cluster, when its parent is housed
                // already.
                let up = up.and_then(|up| homes.get(&up)).copied();
                let agent = if hall_free {
                    Some(lead)
                } else if society.has_room(&land, town, up) {
                    society.add_child(&land, town, up)
                } else {
                    None
                };
                match agent {
                    Some(agent) => {
                        homes.insert(entity, agent);
                        commands
                            .entity(entity)
                            .try_insert(Housed(agent));
                    }
                    None => {
                        let name = names
                            .get(entity)
                            .map_or("an agent", Name::as_str);
                        warn!(
                            "hamlet: no plot is left for {name}, \
                             which has no house until one is free"
                        );
                        commands.entity(entity).try_insert(Unhoused);
                    }
                }
                continue;
            }
            // Those who left before the world met them are not
            // seen going.
            let Some(gone) = homes.get(&entity).copied() else {
                continue;
            };
            let host =
                host.and_then(|host| homes.get(&host)).copied();
            if let Some(host) =
                archive(&mut society, &land, gone, host)
            {
                commands.entity(entity).try_insert(Wing(host));
            }
        }
    }
}

/// The lead lives in the hall: an agent that becomes lead trades
/// houses with the lead before it, whether it is seen happen or the
/// world meets the hamlet with a later lead than its first.
pub(super) fn seat(
    mut society: ResMut<Society>,
    leads: Query<
        &Housed,
        (
            With<Lead>,
            Without<Left>,
            Or<(Added<Lead>, Changed<Housed>)>,
        ),
    >,
) {
    for housed in &leads {
        let seated = society
            .agent(housed.0)
            .and_then(|agent| society.town(agent.town))
            .is_none_or(|town| town.lead == housed.0);
        if !seated {
            society.seat(housed.0);
        }
    }
}

/// Makes every housed agent answer in the society to the agent its
/// `Parent` names: it, and those that answer to it, move to the new
/// parent's cluster. Runs when a parent changes or an agent is
/// housed, so one whose new parent had no house yet follows it once
/// it has one. A move the tree refuses because another move has not
/// been made yet, as when the new parent is still under the agent,
/// is tried again after the others.
pub(super) fn regroup(
    mut society: ResMut<Society>,
    land: Res<Land>,
    agents: Query<(&Housed, &Parent), Without<Left>>,
    changed: Query<(), Or<(Changed<Parent>, Added<Housed>)>>,
    identities: Query<(&Identity, &Housed)>,
) {
    if changed.is_empty() {
        return;
    }
    let homes = identities
        .iter()
        .map(|(id, housed)| (id.0, housed.0))
        .collect::<HashMap<_, _>>();
    let wanted = agents
        .iter()
        .filter_map(|(housed, parent)| {
            Some((housed.0, *homes.get(&parent.0)?))
        })
        .collect::<Vec<_>>();
    // Each pass makes the moves the tree takes. Every move sets its
    // agent's parent for good, so the passes end.
    loop {
        let mut moved = false;
        for &(agent, up) in &wanted {
            let wrong = society
                .agent(agent)
                .is_some_and(|a| a.parent != Some(up));
            if wrong
                && society.reparent(&land, agent, up)
                    == Outcome::Changed
            {
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
}

/// Sets each town down where the record says its chief put it. A
/// place the ground cannot take is left out, and the town stays.
pub(super) fn resite(
    mut land: ResMut<Land>,
    mut society: ResMut<Society>,
    hamlets: Query<(&Sited, &Spot, &HamletId), Changed<Spot>>,
) {
    for (sited, spot, id) in &hamlets {
        let Some((x, z)) = spot.0 else {
            continue;
        };
        let to = land.hamlet_centre() + Vec2::new(x, z);
        let stands = society
            .town(sited.0)
            .map(|town| land.sites[town.site].at);
        if stands.is_none_or(|at| at == to) {
            continue;
        }
        if let Err(why) = society.move_town(&mut land, sited.0, to) {
            warn!(
                "the town of {} stays where it is: {to} is {why:?}",
                id.0
            );
        }
    }
}

/// An agent left: a ruin, or a wing on the house that took it in,
/// and its robot is seen going.
pub(super) fn leave(
    left: On<Add<Left>>,
    mut commands: Commands,
    mut society: ResMut<Society>,
    land: Res<Land>,
    agents: Query<(&Housed, Option<&MergedInto>)>,
    robots: Query<(Entity, &Robot), Without<Passage>>,
) {
    let Ok((gone, into)) = agents.get(left.entity) else {
        return;
    };
    let host = into
        .and_then(|m| agents.get(m.0).ok())
        .map(|(host, _)| host.0);
    let mut motions = vec![];
    match archive(&mut society, &land, gone.0, host) {
        Some(host) => {
            commands.entity(left.entity).try_insert(Wing(host));
            motions.push((gone.0, Act::MergeInto));
            motions.push((host, Act::MergeHost));
        }
        None => motions.push((gone.0, Act::Leave)),
    }
    for (entity, robot) in &robots {
        if let Some((_, act)) =
            motions.iter().find(|(agent, _)| *agent == robot.agent)
        {
            commands.entity(entity).try_insert(Passage::new(*act));
        }
    }
}

/// An agent came back: its house stands again, and the house a
/// merged one was split from loses the wing.
pub(super) fn come_back(
    back: On<Remove<Left>>,
    mut commands: Commands,
    land: Res<Land>,
    mut society: ResMut<Society>,
    agents: Query<(&Housed, Option<&Wing>)>,
) {
    let Ok((agent, wing)) = agents.get(back.entity) else {
        return;
    };
    let back_home = match wing {
        Some(wing) => society.split(&land, wing.0, agent.0),
        None => society.restore(&land, agent.0),
    };
    // A town with no plot left keeps the wing where it is. The agent
    // itself may be going with its hamlet.
    if back_home == Outcome::Changed
        && let Ok(mut entity) = commands.get_entity(back.entity)
    {
        entity.try_remove::<Wing>().try_insert(Returning);
    }
}

/// An agent is gone from its hamlet for good: it moved to another,
/// or the hamlet was removed. Its house there is a ruin.
pub(super) fn move_out(
    gone: On<Remove<Housed>>,
    agents: Query<&Housed>,
    mut society: ResMut<Society>,
    land: Res<Land>,
) {
    if let Ok(agent) = agents.get(gone.entity)
        && society.agent(agent.0).is_some_and(|a| !a.archived)
    {
        society.remove_agent(&land, agent.0);
    }
}

/// A hamlet is gone: its town goes with it, hall, common and all.
pub(super) fn close(
    gone: On<Remove<Sited>>,
    hamlets: Query<&Sited>,
    mut society: ResMut<Society>,
) {
    if let Ok(sited) = hamlets.get(gone.entity) {
        society.remove_town(sited.0);
    }
}
