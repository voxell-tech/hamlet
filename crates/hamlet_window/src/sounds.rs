//! The window's sounds that no single button makes, as [`Cue`]s: a
//! control's own, a menu opening, and a panel dragged, docked or
//! brought to the front.

use bevy::app::{App, Update};
use bevy::ecs::message::{MessageReader, MessageWriter};
use bevy::ecs::query::{Added, With};
use bevy::ecs::system::{Local, Query, Res};
use bevy::ecs::world::World;
use bevy::time::Time;
use hamlet_core::fynix::dock::{ActiveTab, DockDrag, DockTab};
use hamlet_core::sound::{Cue, Sound};
use hamlet_core::ui::widgets::effects::ControlSound;

use crate::menu::OpenMenu;

pub(crate) fn plugin(app: &mut App) {
    app.add_message::<ControlSound>()
        .add_systems(Update, (controls, menus, tabs));
}

fn controls(
    mut asked: MessageReader<ControlSound>,
    mut turn: Local<u32>,
    mut cues: MessageWriter<Cue>,
) {
    for sound in asked.read() {
        let sound = match sound {
            ControlSound::Hover => Sound::Tick,
            ControlSound::Press => Sound::Tap,
            ControlSound::Confirm => Sound::Confirm,
            ControlSound::Deny => Sound::Deny,
        };
        cues.write(Cue::next(sound, &mut turn));
    }
}

pub(crate) fn window_button(world: &mut World) {
    world.write_message(Cue::panel(Sound::Sash));
}

/// A menu of the top bar opening.
fn menus(
    bar: Res<OpenMenu>,
    mut was: Local<bool>,
    mut turn: Local<u32>,
    mut cues: MessageWriter<Cue>,
) {
    let now = bar.is_open();
    if now && !std::mem::replace(&mut *was, now) {
        cues.write(Cue::next(Sound::PopOpen, &mut turn));
    }
    *was = now;
}

#[derive(Default)]
struct Docked {
    dragging: bool,
    let_go: f32,
    tabs: bool,
}

fn tabs(
    time: Res<Time>,
    drag: Res<DockDrag>,
    fronted: Query<(), (Added<ActiveTab>, With<DockTab>)>,
    fronts: Query<(), With<ActiveTab>>,
    mut docked: Local<Docked>,
    mut turn: Local<u32>,
    mut cues: MessageWriter<Cue>,
) {
    let now = time.elapsed_secs();
    let dragging = matches!(*drag, DockDrag::Dragging { .. });
    if dragging != docked.dragging {
        docked.dragging = dragging;
        let sound = if dragging { Sound::Grab } else { Sound::Dock };
        cues.write(Cue::next(sound, &mut turn));
        docked.let_go = now;
    }
    let by_hand = docked.tabs && now - docked.let_go > 0.4;
    if !fronted.is_empty() && by_hand {
        cues.write(Cue::next(Sound::Tab, &mut turn));
    }
    docked.tabs = !fronts.is_empty();
}
