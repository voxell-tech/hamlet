//! The chief this window belongs to, as the panels and the world ask
//! about it: its page in a Hub, the way to its Hearth, and the
//! company its mascot keeps.

use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::event::Event;
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use hamlet_core::client::realm::Chief as Signed;
use hamlet_core::ui::AnyView;

/// A human the world knows, by the name they sign in with.
#[derive(Component, Clone, Debug, PartialEq, Eq)]
pub struct Chief {
    pub name: String,
}

/// Selects the Hearth of the chief this window belongs to and brings
/// it into view.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoHome;

/// A message sent from the following Hub's field to `agent`.
#[derive(Event, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Spoke(pub Entity);

/// The one the chat of the Hub that follows the selection is with: an
/// agent, or a hamlet's lead.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub struct Talking(pub Option<Entity>);

/// The page a Hub shows for a chief, set by the part that draws the
/// chiefs. A Hub shows nothing for one without it.
#[derive(Resource, Clone, Copy)]
pub struct ChiefPage(pub fn(Entity) -> AnyView);

/// The chief called `name`, if the world knows one.
pub fn named(world: &mut World, name: &str) -> Option<Entity> {
    world
        .query::<(Entity, &Chief)>()
        .iter(world)
        .find(|(_, chief)| chief.name == name)
        .map(|(entity, _)| entity)
}

/// The name the chief signs in with.
pub fn chief_name(world: &World) -> String {
    world
        .get_resource::<Signed>()
        .map(|chief| chief.0.clone())
        .unwrap_or_default()
}
