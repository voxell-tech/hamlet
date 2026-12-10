//! The chief's commands to the hamlets, as the chief would type them.

use bevy::ecs::entity::Entity;
use bevy::ecs::event::Event;
use bevy::ecs::world::World;
use hamlet_client::realm::{self as agents, HamletId};

/// A chief's command for the hamlet `hamlet`, or for the Hand when
/// there is none, as the chief would type it.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct Decree {
    pub hamlet: Option<String>,
    pub text: String,
}

/// A chief's command sent to the lead of `agent`'s hamlet, or to the
/// Hand when it has none.
pub fn decree(world: &mut World, agent: Entity, text: String) {
    let hamlet = agents::hamlet_of(world, agent).map(str::to_owned);
    world.trigger(Decree { hamlet, text });
    world.flush();
}

/// A chief's command for the hamlet `hamlet`, as the chief would type
/// it.
pub fn decree_for(world: &mut World, hamlet: Entity, text: String) {
    let Some(name) =
        world.get::<HamletId>(hamlet).map(|id| id.0.clone())
    else {
        return;
    };
    world.trigger(Decree {
        hamlet: Some(name),
        text,
    });
    world.flush();
}
