//! The chat the chief works in, for the parts beside the Hub that
//! follow it or add to it.

use bevy::ecs::entity::Entity;
use bevy::ecs::event::Event;
use bevy::ecs::resource::Resource;

/// The chat of the Hub the chief works in: the one last pressed or
/// typed in, else the one that follows the selection. Set by the Hub.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct ActiveChat(pub Option<ChatWith>);

/// Who a chat is with.
#[derive(Clone, PartialEq, Debug)]
pub struct ChatWith {
    pub agent: Entity,
    /// The agent's name, `None` for the Hand.
    pub name: Option<String>,
}

/// Shows the chat of the Hub the chief works in, and puts `words`,
/// then `pictures`, in its field for the chief to send.
#[derive(Event, Clone, Debug)]
pub struct AddToChat {
    pub words: String,
    pub pictures: Vec<Vec<u8>>,
}
