//! The line at the end of a stopped chat: inputs waiting, and Resume.

use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use bevy::ui::{AlignItems, Display, JustifyContent};
use bevy_fynix::views::{FrameProps, row};
use bevy_fynix::{derived, every_frame};
use hamlet_client::chats::{Status, Transcript};
use hamlet_client::messages::Resume;
use hamlet_client::outbox::RequestId;
use hamlet_ui::styles::{action, note};
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::{View, with_cx};

use crate::convo;

/// How many inputs wait in `hub`'s chat, while a stop holds them.
fn held(world: &World, hub: Entity) -> Option<usize> {
    let chat = convo::of(world, hub)?.chat;
    if !world.get::<Status>(chat)?.held {
        return None;
    }
    let transcript = world.get::<Transcript>(chat)?;
    Some(transcript.items().iter().filter(|item| item.queued).count())
}

/// What the note under a chief's line that waits says. A line sent
/// while the agent's turn runs steers the turn: the runtime places it
/// after the call the agent is making. It waits in a queue only when
/// no turn runs, or the chat is stopped.
fn waiting_words(world: &World, chat: Entity) -> &'static str {
    let held = world.get::<Status>(chat).is_some_and(|s| s.held);
    let running = world
        .get::<Transcript>(chat)
        .is_some_and(Transcript::is_answering);
    match running && !held {
        true => "Joining the turn",
        false => "Queued",
    }
}

/// The note under a chief's line that waits, in `chat`.
pub(super) fn waiting(chat: Entity) -> impl View {
    note(
        derived(move |world: &World| {
            waiting_words(world, chat).to_string()
        })
        .when(every_frame()),
    )
}

/// "Stopped · 3 waiting" and Resume, in `hub`.
pub(super) fn line(hub: Entity) -> impl View {
    with_cx(move |cx| {
        let words =
            derived(move |world: &World| match held(world, hub) {
                Some(0) | None => "Stopped".to_string(),
                Some(waiting) => {
                    format!("Stopped · {waiting} waiting")
                }
            })
            .when(every_frame());
        let shown =
            derived(move |world: &World| match held(world, hub) {
                Some(_) => Display::Flex,
                None => Display::None,
            })
            .when(every_frame());
        let resume = move |world: &mut World| {
            let agent = convo::agent_of(world, hub);
            if agent == Entity::PLACEHOLDER {
                return;
            }
            world.trigger(Resume {
                request: RequestId::new(),
                agent,
            });
        };
        row((note(words), action(Glyph::Play, "Resume", resume)))
            .gap(cx.theme().space.gap)
            .align(AlignItems::Center)
            .justify(JustifyContent::FlexEnd)
            .display(shown)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn says(running: bool, held: bool) -> &'static str {
        let mut world = World::new();
        let chat = world
            .spawn((
                Transcript::from_items(Vec::new())
                    .with_answering(running),
                Status {
                    held,
                    ..Status::default()
                },
            ))
            .id();
        waiting_words(&world, chat)
    }

    #[test]
    fn a_line_sent_in_a_running_turn_joins_it_and_waits_only_otherwise()
     {
        assert_eq!(says(true, false), "Joining the turn");
        // Stopped, or with no turn running, it waits its turn.
        assert_eq!(says(true, true), "Queued");
        assert_eq!(says(false, false), "Queued");
    }
}
