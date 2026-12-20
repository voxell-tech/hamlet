//! The lines at the end of a chat about compaction: while its earlier
//! messages are summarized, and when the next message starts that.

use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use bevy::ui::{AlignItems, Display, JustifyContent, UiRect, px};
use hamlet_core::client::chats::Status;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{FrameProps, label, row};
use hamlet_core::fynix::{
    ScopedExt, ViewExt, derived, every_frame, keyed,
};
use hamlet_core::ui::styles::{action, note, small_rules};
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::widgets::shimmer::shimmer;
use hamlet_core::ui::{View, with_cx};

use crate::convo;
use crate::world_menu::ContextUse;

/// On a Hub whose next message to the chat it holds keeps the whole
/// conversation, though it is at its compaction point. Another chat
/// the Hub turns to does not take the choice.
#[derive(Component)]
pub(super) struct Deferred(Entity);

/// The chat `hub` shows, whose compaction the chief may defer.
fn chat_of(world: &World, hub: Entity) -> Option<Entity> {
    convo::of(world, hub).map(|convo| convo.chat)
}

/// Whether the chief kept `hub`'s chat whole for its next message.
fn deferred(world: &World, hub: Entity) -> bool {
    world.get::<Deferred>(hub).is_some_and(|deferred| {
        Some(deferred.0) == chat_of(world, hub)
    })
}

/// Whether the earlier messages of `hub`'s chat are being summarized.
fn compacting(world: &World, hub: Entity) -> bool {
    convo::of(world, hub)
        .and_then(|convo| world.get::<Status>(convo.chat))
        .is_some_and(|status| status.compacting)
}

/// "Compacting the earlier messages", in `hub`.
pub(super) fn line(hub: Entity) -> impl View {
    with_cx(move |cx| {
        let shown = derived(move |world: &World| {
            match compacting(world, hub) {
                true => Display::Flex,
                false => Display::None,
            }
        })
        .when(every_frame());
        row((
            shimmer("Compacting"),
            label(" the earlier messages")
                .wrap(false)
                .tone(Tone::Dim),
        ))
        .gap(0.0)
        .padding(UiRect::horizontal(px(cx.theme().space.gap)))
        .align(AlignItems::Center)
        .display(shown)
        .rules(small_rules)
    })
}

/// Whether `hub`'s next message keeps the whole conversation, taking
/// that choice back.
pub(super) fn take_deferred(world: &mut World, hub: Entity) -> bool {
    let kept = deferred(world, hub);
    if let Ok(mut hub) = world.get_entity_mut(hub) {
        hub.remove::<Deferred>();
    }
    kept
}

/// Defers or restores the compaction `hub`'s next message
/// starts.
fn toggle(world: &mut World, hub: Entity) {
    let was = deferred(world, hub);
    let chat = chat_of(world, hub);
    let Ok(mut entity) = world.get_entity_mut(hub) else {
        return;
    };
    entity.remove::<Deferred>();
    if let Some(chat) = chat.filter(|_| !was) {
        entity.insert(Deferred(chat));
    }
}

/// "The next message compacts the earlier messages", and the way to
/// keep them whole for it, in `hub`.
pub(super) fn due_line(hub: Entity) -> impl View {
    with_cx(move |cx| {
        let gap = cx.theme().space.gap;
        let state = derived(move |world: &World| {
            ContextUse::of(world, hub)
                .due()
                .then(|| deferred(world, hub))
        })
        .when(every_frame());
        keyed(state, move |&state| match state {
            None => row(()).display(Display::None).boxed(),
            Some(deferred) => {
                let (words, button) = match deferred {
                    false => (
                        "The next message compacts the earlier \
                         messages",
                        "Keep Whole",
                    ),
                    true => (
                        "The next message keeps the whole \
                         conversation",
                        "Compact",
                    ),
                };
                row((
                    note(words),
                    action(Glyph::History, button, move |world| {
                        toggle(world, hub);
                    }),
                ))
                .gap(gap)
                .align(AlignItems::Center)
                .justify(JustifyContent::FlexEnd)
                .boxed()
            }
        })
    })
}
