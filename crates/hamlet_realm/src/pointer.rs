//! What the world asks of the pointer: the hand's hold, the view
//! being slid or turned, and the things under it that take a click.

use bevy::prelude::*;
use bevy::window::SystemCursorIcon;
use hamlet_core::fynix::EntityCursor;
use hamlet_core::pointer::{Pointing, WorldPointer};
use hamlet_society::pick::{Hovered, Taken};

use crate::hand::{Grip, Hand};
use crate::pick::{Pressable, Steer};

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<WorldPointer>()
        .add_observer(lend)
        .add_systems(Last, tell);
}

/// Has every node over the world that takes a click ask for the
/// pressing cursor, as a button of the panels does.
fn lend(
    added: On<Add<Pressable>>,
    lent: Query<(), With<EntityCursor>>,
    mut commands: Commands,
) {
    if !lent.contains(added.entity) {
        commands
            .entity(added.entity)
            .try_insert(EntityCursor(SystemCursorIcon::Pointer));
    }
}

/// Says what the world asks of the pointer: a robot carried and the
/// view steered over the panels' asking, the hand's hold and the
/// things that take a click under it.
fn tell(
    hand: Res<Hand>,
    steer: Res<Steer>,
    hovered: Option<Res<Hovered>>,
    taken: Option<Res<Taken>>,
    buttons: Option<Res<ButtonInput<MouseButton>>>,
    mut pointer: ResMut<WorldPointer>,
) {
    // A drag that never ended does not hold the pointer.
    let down = |button: MouseButton| {
        buttons.as_ref().is_none_or(|all| all.pressed(button))
    };
    let grip = hand.grip();
    let first = match (grip, *steer) {
        (Some(Grip::Robot), _) => Some(Pointing::Carry),
        (_, Steer::Slide) if down(MouseButton::Left) => {
            Some(Pointing::Slide)
        }
        (_, Steer::Turn) if down(MouseButton::Right) => {
            Some(Pointing::Turn)
        }
        _ => None,
    };
    let over = hovered.is_some_and(|hovered| hovered.0.is_some())
        || taken.is_some_and(|taken| taken.click);
    let then = if grip.is_some() {
        Some(Pointing::Grab)
    } else {
        over.then_some(Pointing::Press)
    };
    pointer.set_if_neq(WorldPointer {
        first,
        then,
        // A robot in the hand is seen through it.
        faint: grip == Some(Grip::Robot),
    });
}
