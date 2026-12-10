//! Closing the window, and the saves it waits for first.

use bevy::ecs::event::Event;
use bevy::ecs::world::World;
use hamlet_client::outbox::RequestId;

/// A save on its way to the server, as the request that carries it,
/// which the window waits for before it closes.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct Saving(pub RequestId);

/// A step the window takes as it closes; false keeps it open.
pub type Then = fn(&mut World) -> bool;

/// Asks the window to close once no save waits, taking a step as it
/// does.
#[derive(Event, Clone, Copy, Debug)]
pub struct CloseThen(pub Then);
