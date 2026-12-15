//! The line at the end of a stopped chat: inputs waiting, and Resume.

use bevy::ecs::entity::Entity;
use bevy::ecs::world::World;
use bevy::ui::{
    AlignItems, Display, JustifyContent, Overflow, UiRect, px,
};
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{FrameProps, column, frame, label, row};
use bevy_fynix::{ViewExt, derived, each, every_frame};
use hamlet_client::chats::{Entry, Status, Transcript};
use hamlet_client::messages::{Resume, SteerNow};
use hamlet_client::outbox::RequestId;
use hamlet_ui::styles::{action, note};
use hamlet_ui::widgets::ellipsis::{cut, one_line};
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::{AnyView, View, with_cx};

use super::{reply, rewind};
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
        .is_some_and(|item| {
            // Only a chief's line is sent into the turn: a queued
            // notice, as a compaction or a retry, is not.
            item.queued
                && !item.steering
                && matches!(item.entry, Entry::Chief { .. })
        });
    let status = world.get::<Status>(chat);
    waits
        && status
            .is_some_and(|status| status.is_working() && !status.held)
}

/// The most letters of a waiting line the strip shows.
const SHOWN: usize = 160;

/// A line that waits outside the transcript.
#[derive(Clone, PartialEq, Debug)]
struct Waiting {
    id: String,
    /// What it says, on one line.
    text: String,
    /// Whether the chief sent it, who may cancel it.
    chiefs: bool,
}

/// The lines of `hub`'s chat that wait to be read, in the order the
/// agent will read them.
fn lines_of(world: &World, hub: Entity) -> Vec<Waiting> {
    let Some(chat) = convo::of(world, hub).map(|c| c.chat) else {
        return Vec::new();
    };
    world
        .get::<Transcript>(chat)
        .map_or_else(Vec::new, lines_in)
}

/// The lines of `transcript` that wait, in order.
fn lines_in(transcript: &Transcript) -> Vec<Waiting> {
    transcript
        .items()
        .iter()
        .filter(|item| item.queued)
        .map(|item| {
            let (text, chiefs) = match &item.entry {
                Entry::Chief { text, .. } => {
                    (reply::own_words(text).1, true)
                }
                Entry::Agent { name, text, .. } => {
                    (format!("{name}: {text}"), false)
                }
                // A compaction asked for during a turn waits too, and
                // is taken back with a withdraw.
                Entry::Notice(text)
                    if item.id.starts_with("queued:compaction:") =>
                {
                    (text.clone(), true)
                }
                Entry::Notice(text) | Entry::Answered(text) => {
                    (text.clone(), false)
                }
                _ => (String::new(), false),
            };
            Waiting {
                id: item.id.clone(),
                text: cut(&text, SHOWN),
                chiefs,
            }
        })
        .collect()
}

/// The lines that wait for the agent to read them, between the
/// transcript and the field. A line joins the transcript where it is
/// placed, and not before. Each can be cancelled until then.
pub(super) fn strip(hub: Entity) -> impl View {
    each(
        derived(move |world: &World| lines_of(world, hub))
            .when(every_frame()),
        |line: &Waiting| line.id.clone(),
        move |line| waiting(hub, line),
    )
    .within(column(()).gap(2.0))
}

/// One waiting line: what it says, how it waits, and its buttons.
fn waiting(hub: Entity, line: &Waiting) -> AnyView {
    let (id, text, chiefs) =
        (line.id.clone(), line.text.clone(), line.chiefs);
    with_cx(move |cx| {
        let chat = convo::chat_of(cx.world, hub);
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
            // A rejection is left unsaid: the line is no longer
            // queued, or is being sent already, and the button is not
            // offered while a stop holds it.
            world.trigger(SteerNow {
                chat,
                request: RequestId::new(),
                item: press.clone(),
            });
        });
        let now = row((now,)).display(display);
        // A rejection of the cancel is left unsaid too: the line was
        // placed first, and is in the transcript now.
        let cancel = match chiefs {
            true => rewind::withdraw(chat, id.clone()).boxed(),
            false => frame().boxed(),
        };
        let theme = cx.theme();
        row((
            column((one_line(label(text.clone()).tone(Tone::Dim)),))
                .grow(1.0)
                .min_width(px(0.0))
                .overflow(Overflow::clip()),
            note(words),
            now,
            cancel,
        ))
        .gap(theme.space.gap)
        .align(AlignItems::Center)
        .padding(UiRect::axes(px(8.0), px(0.0)))
        .fill(theme.palette.button_hover)
        .radius(theme.space.round)
    })
    .boxed()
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
    fn the_lines_that_wait_are_listed_in_order_and_placed_ones_are_not()
     {
        let line = |id: &str, queued: bool, steering: bool| Item {
            id: id.into(),
            at: 0,
            queued,
            steering,
            entry: Entry::Chief {
                name: "chief".into(),
                text: format!("said {id}"),
                images: Vec::new(),
                files: Vec::new(),
            },
        };
        let transcript = Transcript::from_items(vec![
            line("placed", false, false),
            line("steer", true, true),
            line("later", true, false),
        ]);
        let ids = lines_in(&transcript)
            .into_iter()
            .map(|line| (line.id, line.text, line.chiefs))
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            [
                ("steer".to_string(), "said steer".to_string(), true),
                ("later".to_string(), "said later".to_string(), true),
            ]
        );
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
