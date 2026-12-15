//! The chief's actions by hand, carried to the server as commands,
//! and the moves of what the hand set down.

use bevy::prelude::*;
use hamlet_client::realm::{self as agents, Actions, HamletId};

use crate::generator::society::Ground;
use crate::hamlet::{hamlet_of, town_of};
use crate::moving::{self, SetDown};

pub(super) fn plugin(app: &mut App) {
    app.add_systems(Update, grant);
}

/// A chief's command for the hamlet `hamlet`, or for the Hand when
/// there is none, as the chief would type it.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct Decree {
    pub hamlet: Option<String>,
    pub text: String,
}

/// Words from the chief to `agent`, in its own chat.
#[derive(Event, Clone, Debug, PartialEq)]
pub struct Tell {
    pub agent: Entity,
    pub text: String,
}

/// A chief's command sent to the lead of `agent`'s hamlet, or to the
/// Hand when it has none.
pub fn decree(world: &mut World, agent: Entity, text: String) {
    let hamlet = agents::hamlet_of(world, agent).map(str::to_owned);
    world.trigger(Decree { hamlet, text });
    world.flush();
}

/// Takes the town of `hamlet` in hand, to be set down with a click
/// on the ground.
pub fn carry(world: &mut World, hamlet: Entity) {
    if !Actions::is_allowed(world, "move-hamlet") {
        return;
    }
    if let Some(town) = town_of(world, hamlet) {
        moving::pick_up(world, Ground::Town(town));
    }
}

/// Records the place a chief set a town down. The world moves it
/// when the record says so.
fn set_down(world: &mut World, set: SetDown) {
    // Nothing else is carried, so nothing else is set down.
    let Ground::Town(town) = set.place else {
        return;
    };
    if !Actions::is_allowed(world, "move-hamlet") {
        return;
    }
    let Some(hamlet) = hamlet_of(world, town) else {
        return;
    };
    let Some(name) =
        world.get::<HamletId>(hamlet).map(|id| id.0.clone())
    else {
        return;
    };
    let (x, z) = (set.to.x, set.to.y);
    world.trigger(Decree {
        text: format!("/move-hamlet {name} {x:.1} {z:.1}"),
        hamlet: Some(name),
    });
    world.flush();
}

/// Carries out everything the hand asked for.
fn grant(mut set: MessageReader<SetDown>, mut commands: Commands) {
    for set in set.read().copied() {
        commands.queue(move |world: &mut World| set_down(world, set));
    }
}
