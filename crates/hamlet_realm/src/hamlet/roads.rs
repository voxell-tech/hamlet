//! The channels between agents, drawn as roads, and who walks them.

use std::collections::BTreeMap;

use bevy::prelude::*;
use hamlet_core::client::realm::{
    Carried, Channel, ChannelUse, Traffic,
};
use hamlet_core::protocol::client::ChannelKind;

use super::{Housed, Laid};
use crate::generator::Trips;
use crate::generator::society::{AgentId, Pair, RoadLevel, Society};

fn level(level: ChannelUse) -> RoadLevel {
    match level {
        ChannelUse::Overgrown => RoadLevel::Overgrown,
        ChannelUse::Dirt => RoadLevel::Dirt,
        ChannelUse::Paved => RoadLevel::Paved,
        ChannelUse::Rail => RoadLevel::Rail,
    }
}

/// The most used of the levels `a` and `b`.
fn busier(a: Option<RoadLevel>, b: RoadLevel) -> RoadLevel {
    a.map_or(b, |a| a.max(b))
}

/// Keeps the roads of the channels the world has met, and their
/// use. Inside a town the roads are its tree, laid when an agent is
/// housed: a channel that is not between a parent and its child
/// has none, and the road to an agent shows the traffic of all that
/// answer to it. Between towns the roads join the leads.
pub(super) fn lay(
    mut commands: Commands,
    mut society: ResMut<Society>,
    agents: Query<&Housed>,
    channels: Query<(Entity, &Channel, &Traffic, Has<Laid>)>,
    changed: Query<(), Or<(Added<Channel>, Changed<Traffic>)>>,
    mut asked: Local<usize>,
) {
    // A road is looked at again when a channel or its use changed,
    // or when the society's tree did.
    let moved = society.is_changed() || !changed.is_empty();
    let count = channels.iter().count();
    if !moved && *asked == count {
        return;
    }
    *asked = count;
    let set = |society: &mut ResMut<Society>,
               pair: Pair,
               level: RoadLevel| {
        if society.road(pair).is_some_and(|r| r.level != level) {
            society.set_level(pair, level);
        }
    };
    // What each agent's own channels say of the use of its road.
    let mut own = BTreeMap::<AgentId, RoadLevel>::new();
    for (entity, channel, traffic, laid) in &channels {
        let (Ok(a), Ok(b)) =
            (agents.get(channel.ends.0), agents.get(channel.ends.1))
        else {
            continue;
        };
        let used = level(traffic.level);
        for end in [a.0, b.0] {
            let level = busier(own.get(&end).copied(), used);
            own.insert(end, level);
        }
        let town = |id: AgentId| society.agent(id).map(|a| a.town);
        if town(a.0) != town(b.0) {
            // Messages between two others lay no road: they go by the
            // leads' road, which has its own channel.
            if traffic.kind == ChannelKind::Messages {
                continue;
            }
            // Between towns: the road is the leads', and the agents
            // go to and from their leads over their towns' trees.
            let lead = |id: AgentId| {
                let town = society.town(town(id)?)?;
                Some(town.lead)
            };
            let (Some(a), Some(b)) = (lead(a.0), lead(b.0)) else {
                continue;
            };
            let pair = Pair::new(a, b);
            if society.road(pair).is_none() {
                society.add_road(pair.0, pair.1);
            }
            set(&mut society, pair, used);
            if !laid {
                commands.entity(entity).try_insert(Laid(pair));
            }
            continue;
        }
        let pair = Pair::new(a.0, b.0);
        if !laid && society.is_tree_road(pair) {
            commands.entity(entity).try_insert(Laid(pair));
        }
    }
    // The road to an agent shows the busiest traffic of it and all
    // that answer to it: each agent's level passes up to its parent,
    // the deepest first.
    let up = society
        .agents
        .iter()
        .filter(|a| !a.archived)
        .filter_map(|a| Some((a.id, a.parent?)))
        .collect::<BTreeMap<_, _>>();
    let depth = |mut id: AgentId| {
        let mut depth = 0;
        while let Some(&parent) = up.get(&id)
            && depth <= up.len()
        {
            id = parent;
            depth += 1;
        }
        depth
    };
    let mut order =
        up.iter().map(|(&a, &p)| (a, p)).collect::<Vec<_>>();
    order.sort_by_key(|&(agent, _)| core::cmp::Reverse(depth(agent)));
    let mut shown = own;
    for (agent, parent) in order {
        let Some(level) = shown.get(&agent).copied() else {
            continue;
        };
        set(&mut society, Pair::new(agent, parent), level);
        shown.insert(
            parent,
            busier(shown.get(&parent).copied(), level),
        );
    }
}

/// A channel went, with an agent or when a merge was undone, and
/// its road with it, when no other channel uses it.
pub(super) fn unlay(
    gone: On<Remove<Laid>>,
    channels: Query<(Entity, &Laid)>,
    mut society: ResMut<Society>,
) {
    let Ok((_, laid)) = channels.get(gone.entity) else {
        return;
    };
    let shared = channels
        .iter()
        .any(|(other, now)| other != gone.entity && now.0 == laid.0);
    // The roads inside a town are its tree, whose agents keep them.
    if !shared
        && society.road(laid.0).is_some()
        && !society.is_tree_road(laid.0)
    {
        society.roads.retain(|r| r.pair != laid.0);
    }
}

/// The sender of a message walks it to its receiver along the roads:
/// up its town's tree to the common ancestor and down, through the
/// leads when the two live in different towns.
pub(super) fn walk(
    carried: On<Carried>,
    channels: Query<&Channel>,
    agents: Query<&Housed>,
    society: Res<Society>,
    mut trips: ResMut<Trips>,
) {
    let Ok(channel) = channels.get(carried.channel) else {
        return;
    };
    let to = if channel.ends.0 == carried.from {
        channel.ends.1
    } else {
        channel.ends.0
    };
    if let (Ok(from), Ok(to)) =
        (agents.get(carried.from), agents.get(to))
        && let Some(way) = society.way(from.0, to.0)
    {
        trips.send_way(way);
    }
}
