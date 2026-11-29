//! The world's actions a part asks for, and the channels between
//! agents the chief opens and closes.

use bevy::ecs::entity::Entity;
use bevy::ecs::event::Event;
use bevy::ecs::name::Name;
use bevy::ecs::world::World;
use hamlet_core::client::realm::Actions;
use hamlet_core::decree::decree;

/// Words from the chief to `agent`, in its own chat.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct Tell {
    pub agent: Entity,
    pub text: String,
}

/// Has two agents greet each other in the world and opens a channel
/// between them.
#[derive(Event, Clone, Copy, Debug, PartialEq)]
pub struct Introduce(pub Entity, pub Entity);

/// Takes the town of a hamlet in hand, to be set down with a click on
/// the ground.
#[derive(Event, Clone, Copy, Debug, PartialEq)]
pub struct Carry(pub Entity);

/// Takes the house of a profile in hand, to be set down with a click
/// on the ground.
#[derive(Event, Clone, Copy, Debug, PartialEq)]
pub struct CarryHouse(pub Entity);

/// Takes the library in hand, to be set down with a click on the
/// ground.
#[derive(Event, Clone, Copy, Debug, PartialEq)]
pub struct CarryLibrary;

/// Takes the Hearth of the chief this window belongs to in hand, to
/// be set down with a click on the ground.
#[derive(Event, Clone, Copy, Debug, PartialEq)]
pub struct CarryHearth;

fn name(world: &World, agent: Entity) -> Option<String> {
    world
        .get::<Name>(agent)
        .map(|name| name.as_str().to_string())
}

/// Opens a channel between two agents at the chief's word.
pub fn channel(world: &mut World, a: Entity, b: Entity) {
    if !Actions::is_allowed(world, "channel") {
        return;
    }
    if let (Some(a_name), Some(b_name)) =
        (name(world, a), name(world, b))
    {
        decree(world, a, format!("/channel {a_name} {b_name}"));
    }
}

/// Closes the channel between two agents at the chief's word.
pub fn part(world: &mut World, a: Entity, b: Entity) {
    if !Actions::is_allowed(world, "unchannel") {
        return;
    }
    if let (Some(a_name), Some(b_name)) =
        (name(world, a), name(world, b))
    {
        decree(world, a, format!("/unchannel {a_name} {b_name}"));
    }
}
