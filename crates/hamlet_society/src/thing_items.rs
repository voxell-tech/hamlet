//! The items parts add to the menu of a thing in the world.

use std::sync::Arc;

use bevy::app::App;
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::ui::widgets::icons::Glyph;

use crate::pick::Thing;

pub fn plugin(app: &mut App) {
    app.init_resource::<ThingItems>();
}

/// An item a part adds to the menu of a thing in the world.
///
/// The action is shared, not boxed: the item is made from the world
/// each time the menu is built, and its callback keeps what it acts
/// on.
#[derive(Clone)]
pub struct ThingItem {
    pub glyph: Glyph,
    pub tone: Tone,
    pub text: &'static str,
    pub act: Arc<dyn Fn(&mut World) + Send + Sync>,
}

/// What makes the item a part adds to the menu of a thing, if it adds
/// one there.
pub type MakeThingItem = fn(&World, Thing) -> Option<ThingItem>;

/// The parts' producers of items for the menus of things.
#[derive(Resource, Default)]
pub struct ThingItems(Vec<MakeThingItem>);

impl ThingItems {
    pub fn iter(&self) -> impl Iterator<Item = &MakeThingItem> {
        self.0.iter()
    }
}

/// Adds items to the menus of things from a part's own plugin.
pub trait ThingMenuAppExt {
    fn add_thing_item(&mut self, item: MakeThingItem) -> &mut Self;
}

impl ThingMenuAppExt for App {
    fn add_thing_item(&mut self, item: MakeThingItem) -> &mut Self {
        self.init_resource::<ThingItems>();
        self.world_mut().resource_mut::<ThingItems>().0.push(item);
        self
    }
}
