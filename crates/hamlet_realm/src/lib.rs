//! The realm as the chief sees it (docs/tour.md): the generated
//! world and what it stands on, the bridge from the client's entities
//! to it, the chief's mascot, the pointer and the library.

pub mod beacon;
pub mod bubble;
pub mod chief;
pub mod debug;
pub mod decor;
pub mod generator;
pub mod hamlet;
pub mod hand;
pub mod harbor;
pub mod keeper;
pub mod lantern;
pub mod library;
pub mod meshes;
pub mod moving;
pub mod needs;
pub mod orders;
pub mod palette;
pub mod panels;
pub mod pick;
pub mod play;
pub mod scene;
pub mod settings;
pub mod skin;
pub mod sky;
pub mod sound;
pub mod stage;
pub mod stock;
pub mod terrace;

mod hover;
mod label;
mod paints;
mod pointer;
#[cfg(test)]
mod testing;
mod world_view;

use bevy::prelude::*;

pub use self::sky::{
    Dark, DayPart, Hour, LowSun, North, Sky, WorldCamera,
};
pub use self::stage::{
    Clock, RealmSystems, Stage, Step, WorldSystems,
};
pub use self::stock::Stock;

/// The realm: the generated world and everything that lives in it.
/// Add it after Bevy's default plugins. An app that wants only the
/// scene, with no hamlets, adds [`scene::plugin`] itself.
pub struct RealmPlugin;

impl Plugin for RealmPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins((
            // Later plugins read what the scene puts in.
            scene::plugin,
            // What is drawn in it.
            generator::plugin,
            // What the chief does in it.
            (
                pick::plugin,
                needs::plugin,
                beacon::plugin,
                bubble::plugin,
                hand::plugin,
                orders::plugin,
                chief::plugin,
                library::plugin,
                terrace::plugin,
                harbor::plugin,
                moving::plugin,
                lantern::plugin,
                pointer::plugin,
            ),
            // The client's entities, drawn.
            hamlet::plugin,
            paints::plugin,
        ));
    }
}

/// Puts `child` under `parent`, or despawns it if the parent has
/// gone, as a house does with its town.
pub(crate) fn adopt(
    commands: &mut Commands,
    parent: Entity,
    child: Entity,
) {
    commands.queue(move |world: &mut World| {
        if world.get_entity(parent).is_ok() {
            if let Ok(mut child) = world.get_entity_mut(child) {
                child.insert(ChildOf(parent));
            }
        } else if let Ok(child) = world.get_entity_mut(child) {
            child.despawn();
        }
    });
}
