//! The world's actions a part asks for.

use bevy::ecs::entity::Entity;
use bevy::ecs::event::Event;

/// Words from the chief to `agent`, in its own chat.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct Tell {
    pub agent: Entity,
    pub text: String,
}

/// Takes the town of a hamlet in hand, to be set down with a click on
/// the ground.
#[derive(Event, Clone, Copy, Debug, PartialEq)]
pub struct Carry(pub Entity);

/// Takes the library in hand, to be set down with a click on the
/// ground.
#[derive(Event, Clone, Copy, Debug, PartialEq)]
pub struct CarryLibrary;
