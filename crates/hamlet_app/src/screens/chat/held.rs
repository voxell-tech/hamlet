//! The line at the end of a stopped chat: inputs waiting, and Resume.

use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use bevy::ui::{AlignItems, Display, JustifyContent};
use bevy_fynix::views::{FrameProps, row};
use bevy_fynix::{derived, every_frame};
use hamlet_client::chats::{Status, Transcript};
use hamlet_client::messages::{Resume, SteerNow};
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
/// while the agent's turn runs steers the turn: it is `steering`, and
/// waits only for the runtime to place it. Any other waits for the
/// turn to end.
fn waiting_words(
    world: &World,
    chat: Entity,
    id: &str,
) -> &'static str {
    let steering = world
        .get::<Transcript>(chat)
        .and_then(|transcript| transcript.item(id))
        .is_some_and(|item| item.steering);
    match steering {
        true => "Joining the turn",
        false => "Queued",
    }
}

/// Whether the line `id`, which waits for the turn to end, can be
/// sent into the turn now: not once it is being sent, nor while a
/// stop holds it, nor when no turn runs for it to join.
fn can_send_now(world: &World, chat: Entity, id: &str) -> bool {
    let waits = world
        .get::<Transcript>(chat)
        .and_then(|transcript| transcript.item(id))
        .is_some_and(|item| item.queued && !item.steering);
    let status = world.get::<Status>(chat);
    waits
        && status
            .is_some_and(|status| status.is_working() && !status.held)
}

/// The note under a chief's line that waits, in `chat`, with the
/// button that sends a line that waits for the turn into it now.
pub(super) fn waiting(chat: Entity, id: String) -> impl View {
    with_cx(move |cx| {
        let (read, shown, press) =
            (id.clone(), id.clone(), id.clone());
        let words = derived(move |world: &World| {
            waiting_words(world, chat, &read).to_string()
        })
        .when(every_frame());
        let display =
            derived(move |world: &World| {
                match can_send_now(world, chat, &shown) {
                    true => Display::Flex,
                    false => Display::None,
                }
            })
            .when(every_frame());
        let now = action(Glyph::Send, "Send it now", move |world| {
            // A rejection is left unsaid, as a withdrawal's is: the
            // line is no longer queued, or is being sent already, and
            // the button is not offered while a stop holds it.
            world.trigger(SteerNow {
                chat,
                request: RequestId::new(),
                item: press.clone(),
            });
        });
        row((note(words), now))
            .gap(cx.theme().space.gap)
            .align(AlignItems::Center)
            .justify(JustifyContent::FlexEnd)
            .display(display)
    })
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
    use hamlet_client::chats::{Entry, Item};

    use super::*;

    /// What a chief's line and its chat are like.
    #[derive(Clone, Copy, Default)]
    struct Case {
        queued: bool,
        steering: bool,
        /// The agent works.
        working: bool,
        /// A stop holds the queue.
        held: bool,
    }

    /// A chat of one chief's line, in `case`.
    fn setup(case: Case) -> (World, Entity) {
        let mut world = World::new();
        let line = Item {
            id: "line".into(),
            at: 0,
            queued: case.queued,
            steering: case.steering,
            entry: Entry::Chief {
                name: "chief".into(),
                text: "go on".into(),
                images: Vec::new(),
                files: Vec::new(),
            },
        };
        let chat = world
            .spawn((
                Transcript::from_items(vec![line]),
                Status {
                    pending: u64::from(case.working),
                    held: case.held,
                    ..Status::default()
                },
            ))
            .id();
        (world, chat)
    }

    #[test]
    fn a_line_being_sent_into_the_turn_says_so_and_one_that_waits_says_queued()
     {
        let waits = Case {
            queued: true,
            working: true,
            ..Case::default()
        };
        let (world, chat) = setup(Case {
            steering: true,
            ..waits
        });
        assert_eq!(
            waiting_words(&world, chat, "line"),
            "Joining the turn"
        );
        let (world, chat) = setup(waits);
        assert_eq!(waiting_words(&world, chat, "line"), "Queued");
    }

    #[test]
    fn only_a_line_that_waits_for_a_running_turn_can_be_sent_now() {
        let waits = Case {
            queued: true,
            working: true,
            ..Case::default()
        };
        let can = |case| {
            let (world, chat) = setup(case);
            can_send_now(&world, chat, "line")
        };
        assert!(can(waits));
        // Already being sent, or placed in the transcript.
        assert!(!can(Case {
            steering: true,
            ..waits
        }));
        assert!(!can(Case {
            queued: false,
            ..waits
        }));
        // A stop holds it, or no turn runs.
        assert!(!can(Case {
            held: true,
            ..waits
        }));
        assert!(!can(Case {
            working: false,
            ..waits
        }));
        let (world, chat) = setup(waits);
        assert!(!can_send_now(&world, chat, "other"));
    }
}
