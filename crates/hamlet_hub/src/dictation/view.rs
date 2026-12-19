//! The microphone's button in the composer's toolbar, and the line
//! above the composer that tells what dictation waits for.

use bevy::color::Alpha;
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use bevy::ui::{
    AlignItems, Display, JustifyContent, PositionType, UiRect, px,
};
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, TooltipExt, button, column, frame,
    label, row,
};
use hamlet_core::fynix::{
    ScopedExt, ViewExt, derived, every_frame, keyed,
};
use hamlet_core::ui::styles::{
    ICON, Looks, action, description, note, progress_bar, small_rules,
};
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::effects::Variant;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::widgets::shimmer::shimmer;
use hamlet_core::ui::widgets::spoken::Spoken;
use hamlet_core::ui::{AnyView, with_cx};

use super::live::{self, STOP, TOGGLE};
use super::state::{Face, Model, STEPS, Strip};

/// On the microphone's button of a Hub's composer.
#[derive(Component, Clone, Copy)]
pub(crate) struct MicButton;

/// The microphone's button: a round one that starts and stops
/// dictating in `hub`'s chat, its face the level while it listens.
pub(super) fn microphone(hub: Entity) -> AnyView {
    with_cx(move |cx| {
        let side = cx.theme().space.row;
        let face = keyed(
            derived(move |world: &World| live::face_of(world, hub))
                .when(every_frame()),
            |&face| face_of(face),
        )
        .within(row(()));
        button(face)
            .width(px(side))
            .height(px(side))
            .padding(UiRect::all(px(0.0)))
            .radius(side / 2.0)
            .variant(Variant::Text)
            .tagged(MicButton)
            .tagged(Spoken::new("Dictate"))
            .tooltip(move || {
                note(
                    derived(move |world: &World| {
                        tip_of(live::face_of(world, hub))
                    })
                    .when(every_frame()),
                )
            })
            .on_activate(move |world| live::toggle(world, hub))
    })
    .boxed()
}

fn tip_of(face: Face) -> String {
    match face {
        Face::Idle => format!("Dictate ({TOGGLE})"),
        Face::Listening(_) => format!("Stop dictating ({STOP})"),
        Face::Busy => "Cancel dictation".into(),
    }
}

fn face_of(face: Face) -> AnyView {
    match face {
        Face::Idle => glyph(Glyph::Mic, ICON).boxed(),
        Face::Busy => {
            glyph(Glyph::Progress, ICON).tone(Tone::Warning).boxed()
        }
        Face::Listening(step) => listening(step),
    }
}

/// The red microphone over a halo that grows with the level.
fn listening(step: u8) -> AnyView {
    with_cx(move |cx| {
        let theme = cx.theme();
        let side = theme.space.row;
        let share = f32::from(step) / f32::from(STEPS);
        let across = side * (0.55 + 0.45 * share);
        let halo = frame()
            .width(px(across))
            .height(px(across))
            .radius(across / 2.0)
            .fill(theme.palette.red.with_alpha(0.15 + 0.35 * share));
        // As wide as the button, whatever the halo's size.
        let layer = column((halo,))
            .position(PositionType::Absolute)
            .inset(UiRect::all(px((ICON - side) / 2.0)))
            .align(AlignItems::Center)
            .justify(JustifyContent::Center);
        row((layer, glyph(Glyph::Mic, ICON).tone(Tone::Critical)))
    })
    .boxed()
}

/// What dictation in `hub` waits for: the chief's yes to the
/// download, the download, the model.
pub(super) fn strip(hub: Entity) -> AnyView {
    with_cx(move |cx| {
        let gap = cx.theme().space.gap;
        let state =
            derived(move |world: &World| live::strip_of(world, hub))
                .when(every_frame());
        keyed(state, move |&state| match state {
            None => row(()).display(Display::None).boxed(),
            Some(Strip::Consent) => consent(gap),
            Some(Strip::Download { model, percent }) => {
                download(gap, model, percent)
            }
            Some(Strip::Loading) => row((
                shimmer("Loading"),
                label(" the speech model")
                    .wrap(false)
                    .tone(Tone::Dim),
            ))
            .gap(0.0)
            .padding(UiRect::horizontal(px(gap)))
            .align(AlignItems::Center)
            .rules(small_rules)
            .boxed(),
        })
    })
    .boxed()
}

/// The question the first use asks, with the size of what it
/// downloads.
fn consent(gap: f32) -> AnyView {
    column((
        description(format!(
            "Dictation turns what you say into text, on this \
             computer. It first downloads a speech model of {} MB, \
             once.",
            Model::Small.megabytes()
        )),
        row((
            action(Glyph::Check, "Download", live::consent),
            action(Glyph::Cross, "Not Now", live::stop),
        ))
        .gap(gap),
    ))
    .gap(gap / 2.0)
    .padding(UiRect::horizontal(px(gap)))
    .boxed()
}

fn download(gap: f32, model: Model, percent: Option<u8>) -> AnyView {
    let words = match model {
        Model::Small => "Downloading the speech model",
        Model::Base => "Downloading the smaller speech model",
    };
    let (words, bar) = match percent {
        Some(percent) => (
            format!("{words}: {percent}%"),
            vec![
                progress_bar(
                    f32::from(percent) / 100.0,
                    StatusKind::Info,
                )
                .boxed(),
            ],
        ),
        None => (words.to_string(), Vec::new()),
    };
    row((
        note(words),
        column(bar).grow(1.0).min_width(px(40.0)),
        action(Glyph::Cross, "Cancel", live::stop),
    ))
    .gap(gap)
    .padding(UiRect::horizontal(px(gap)))
    .align(AlignItems::Center)
    .boxed()
}
