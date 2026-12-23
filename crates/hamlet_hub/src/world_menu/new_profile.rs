//! The form a profile of the Hall is made with: its name, and folded
//! under it who it is, which may be left out.

use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;
use bevy::math::Vec2;
use hamlet_core::client::realm::Actions;
use hamlet_core::fynix::ViewExt;
use hamlet_core::fynix::views::{FrameProps, column, frame};
use hamlet_core::ui::styles::description;
use hamlet_core::ui::{AnyView, View, built};

use super::{asks, asks_first, close, form, optional};
use crate::chat;

/// The name of a profile being made, and the character it starts
/// from.
#[derive(Resource, Default, Clone, PartialEq)]
pub(crate) struct Making {
    name: String,
    character: String,
    /// Whether what may be left out is shown.
    more: bool,
}

impl Making {
    /// The chief's command that makes it. None until it is named.
    fn command(&self) -> Option<String> {
        // A name is free text, so a character after it is set off
        // by a colon.
        let name = self.name.trim();
        let character = self.character.trim();
        (!name.is_empty()).then(|| match character.is_empty() {
            true => format!("/profile new {name}"),
            false => format!("/profile new {name}: {character}"),
        })
    }
}

/// Makes the profile the form holds, once it is named.
pub(super) fn submit(world: &mut World) {
    if !Actions::is_allowed(world, "profile") {
        return;
    }
    let Some(command) = world.resource::<Making>().command() else {
        return;
    };
    close(world);
    *world.resource_mut::<Making>() = Making::default();
    chat::command(world, command);
}

/// The form a profile is made with.
pub(super) fn new_profile(at: Vec2) -> impl View {
    built(move |cx| {
        if !Actions::is_allowed(cx.world, "profile") {
            return cx.build(frame());
        }
        let fields = vec![
            description("It moves into the Hall at once.").boxed(),
            asks_first::<Making>(
                "Its name",
                |m| &m.name,
                |m, text| m.name = text,
            )
            .boxed(),
            optional::<Making>(
                |m| m.more,
                |m| m.more = !m.more,
                || -> AnyView {
                    column((
                        asks::<Making>(
                            "Who it is",
                            |m| &m.character,
                            |m, text| m.character = text,
                        ),
                        description(
                            "Left empty, it starts from the realm's \
                             default character.",
                        ),
                    ))
                    .gap(8.0)
                    .boxed()
                },
            )
            .boxed(),
        ];
        let title = "New profile".to_string();
        cx.build(form(at, 300.0, title, fields, "Make", submit))
    })
}
