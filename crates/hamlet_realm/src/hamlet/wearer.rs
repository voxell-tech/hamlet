//! Each agent's robot tagged with its agent, so that it wears what
//! the agent wears.

use std::collections::HashMap;

use bevy::prelude::*;
use hamlet_client::realm::Identity;
use hamlet_protocol::client as protocol;

use super::Housed;
use crate::generator::Robot;
use crate::generator::society::AgentId;
use crate::keeper::Wearer;

/// Keeps each robot's [`Wearer`] the id of its agent.
pub(super) fn tag_robots(
    robots: Query<(Entity, &Robot, Option<&Wearer>)>,
    agents: Query<(&Housed, &Identity)>,
    moved: Query<
        (),
        (With<Housed>, Or<(Changed<Housed>, Changed<Identity>)>),
    >,
    added: Query<(), Added<Robot>>,
    mut commands: Commands,
) {
    if added.is_empty() && moved.is_empty() {
        return;
    }
    let ids = agents
        .iter()
        .map(|(housed, identity)| (housed.0, identity.0))
        .collect::<HashMap<AgentId, protocol::AgentId>>();
    for (robot, of, wearer) in &robots {
        match (ids.get(&of.agent), wearer) {
            (Some(id), Some(wearer)) if wearer.0 == *id => {}
            (Some(id), _) => {
                commands.entity(robot).try_insert(Wearer(*id));
            }
            (None, Some(_)) => {
                commands.entity(robot).try_remove::<Wearer>();
            }
            (None, None) => {}
        }
    }
}
