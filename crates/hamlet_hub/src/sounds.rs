//! The Hub's sounds that no single button makes, as [`Cue`]s: a line
//! sent, a turn that failed, a question over the world, and a Hub
//! turning to another page.

use bevy::app::{App, Update};
use bevy::ecs::change_detection::{DetectChanges, Ref};
use bevy::ecs::message::MessageWriter;
use bevy::ecs::observer::On;
use bevy::ecs::system::{Local, Query, Res};
use hamlet_core::client::messages::{ChatOutput, ChiefMessage};
use hamlet_core::protocol::client as protocol;
use hamlet_core::sound::{Cue, Sound};

use crate::chat::ChatError;
use crate::hub::Showing;
use crate::world_menu::Open;

pub(crate) fn plugin(app: &mut App) {
    app.add_observer(sent)
        .add_observer(failed)
        .add_observer(
            |_: On<ChatError>, mut cues: MessageWriter<Cue>| {
                cues.write(Cue::panel(Sound::Error));
            },
        )
        .add_systems(Update, (asked, turned));
}

fn sent(_: On<ChiefMessage>, mut cues: MessageWriter<Cue>) {
    cues.write(Cue::panel(Sound::Send));
}

fn failed(output: On<ChatOutput>, mut cues: MessageWriter<Cue>) {
    if matches!(&output.operation, protocol::TranscriptOperation::Add { item, .. } if item.kind == protocol::ItemKind::Error)
    {
        cues.write(Cue::panel(Sound::Error));
    }
}

/// A question opening over the world.
fn asked(
    over: Res<Open>,
    mut was: Local<bool>,
    mut turn: Local<u32>,
    mut cues: MessageWriter<Cue>,
) {
    let now = matches!(*over, Open::Question(..));
    if now && !std::mem::replace(&mut *was, now) {
        cues.write(Cue::next(Sound::PopOpen, &mut turn));
    }
    *was = now;
}

/// A Hub turning to another page.
fn turned(
    showing: Query<Ref<Showing>>,
    mut turn: Local<u32>,
    mut cues: MessageWriter<Cue>,
) {
    if showing
        .iter()
        .any(|showing| showing.is_changed() && !showing.is_added())
    {
        cues.write(Cue::next(Sound::Tab, &mut turn));
    }
}
