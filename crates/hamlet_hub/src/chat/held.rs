//! The line at the end of a stopped chat: inputs waiting, and Resume.

use std::collections::{HashMap, HashSet};

use bevy::app::App;
use bevy::ecs::entity::Entity;
use bevy::ecs::observer::On;
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Commands, ResMut};
use bevy::ecs::world::World;
use bevy::ui::{
    AlignItems, Display, JustifyContent, Overflow, UiRect, px,
};
use hamlet_core::client::chats::{Entry, Status, Transcript};
use hamlet_core::client::messages::{
    Reconnected, Response, Resume, SteerNow, Withdraw,
};
use hamlet_core::client::names;
use hamlet_core::client::outbox::RequestId;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    FrameProps, column, frame, label, row,
};
use hamlet_core::fynix::{ViewExt, derived, each, every_frame};
use hamlet_core::protocol::client::{
    AgentId, Fault, Reply, ReplyKind, ServerMessage,
};
use hamlet_core::ui::styles::{
    action, first_line, first_line_inset, ghost_icon, note,
};
use hamlet_core::ui::widgets::ellipsis::{cut, one_line};
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::{AnyView, View, with_cx};

use super::{reply, rewind};
use crate::convo;
use crate::reference::agent_mention;

/// The cancels sent whose answer has not come, by request: the chat
/// and the line each is for.
#[derive(Resource, Default)]
pub(super) struct Withdrawing(HashMap<RequestId, (Entity, String)>);

impl Withdrawing {
    fn holds(&self, chat: Entity, id: &str) -> bool {
        self.0.values().any(|(c, i)| *c == chat && i == id)
    }
}

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Withdrawing>()
        .init_resource::<Steering>()
        .init_resource::<Opened>()
        .add_observer(
            |withdraw: On<Withdraw>,
             mut held: ResMut<Withdrawing>| {
                held.0.insert(
                    withdraw.request.clone(),
                    (withdraw.chat, withdraw.item.clone()),
                );
            },
        )
        .add_observer(steering)
        .add_observer(steering_answered)
        .add_observer(steering_lost)
        .add_observer(answered);
}

/// The lines whose steer was asked for, by request: the chat and the
/// line each is for.
#[derive(Resource, Default)]
struct Steering(HashMap<RequestId, (Entity, String)>);

fn steering(steer: On<SteerNow>, mut steering: ResMut<Steering>) {
    steering.0.insert(
        steer.request.clone(),
        (steer.chat, steer.item.clone()),
    );
}

fn steering_answered(
    response: On<Response>,
    mut steering: ResMut<Steering>,
) {
    steering.0.remove(&response.to);
}

/// A flushed steer whose answer was lost with the connection never
/// gets another answer, so its pending marker is dropped on
/// reconnect.
fn steering_lost(_: On<Reconnected>, mut steering: ResMut<Steering>) {
    steering.0.clear();
}

fn steering_or_confirmed(
    world: &World,
    chat: Entity,
    id: &str,
) -> bool {
    world.get_resource::<Steering>().is_some_and(|steering| {
        steering.0.values().any(|(c, i)| *c == chat && i == id)
    }) || world
        .get::<Transcript>(chat)
        .and_then(|transcript| transcript.item(id))
        .is_some_and(|item| item.steering)
}

/// A cancel's answer: Ok, and the line is gone with the next update.
/// An error leaves the line and is told in the chat, so a refusal
/// never looks like a button that does nothing.
fn answered(
    response: On<Response>,
    mut held: ResMut<Withdrawing>,
    mut commands: Commands,
) {
    let Some((chat, _)) = held.0.remove(&response.to) else {
        return;
    };
    let (ServerMessage::Reply(Reply {
        kind: ReplyKind::Error,
        text,
        ..
    })
    | ServerMessage::Fault(Fault { text, .. })) = &response.message
    else {
        return;
    };
    let text = text.clone();
    commands.queue(move |world: &mut World| {
        let hub = world
            .query::<(Entity, &convo::Convo)>()
            .iter(world)
            .find_map(|(hub, convo)| {
                (convo.chat == chat).then_some(hub)
            });
        super::tell(world, hub, &text);
    });
}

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
    if world
        .get_resource::<Withdrawing>()
        .is_some_and(|held| held.holds(chat, id))
    {
        return "Withdrawing";
    }
    match steering_or_confirmed(world, chat, id) {
        true => "Steer",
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
            // A chief's line or another agent's message is sent into
            // the turn: a queued notice, as a compaction or a retry,
            // is not.
            item.queued
                && !item.steering
                && matches!(
                    item.entry,
                    Entry::Chief { .. } | Entry::Agent { .. }
                )
        });
    let waits = waits && !steering_or_confirmed(world, chat, id);
    let status = world.get::<Status>(chat);
    waits
        && status
            .is_some_and(|status| status.is_working() && !status.held)
}

/// The most letters of a waiting line the strip shows.
const SHOWN: usize = 160;

/// The waiting lines the chief opened to read in full, by id.
#[derive(Resource, Default)]
pub(super) struct Opened(HashSet<String>);

/// A line that waits outside the transcript.
#[derive(Clone, PartialEq, Debug)]
struct Waiting {
    id: String,
    /// What it says, cut for one line.
    text: String,
    /// What it says in full.
    full: String,
    /// The agent that sent it, shown as a chip.
    from: Option<AgentId>,
    /// Whether the chief may take it back: their own line, a
    /// compaction, or a message another agent sent.
    can_withdraw: bool,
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
        .into_iter()
        .map(|mut line| {
            line.full = names::say(world, &line.full);
            line.text = cut(&names::say(world, &line.text), SHOWN);
            line
        })
        .collect()
}

/// The lines of `transcript` that wait, in order.
fn lines_in(transcript: &Transcript) -> Vec<Waiting> {
    let mut lines = transcript
        .items()
        .iter()
        .filter(|item| item.queued)
        .map(|item| {
            let mut from = None;
            let (text, can_withdraw) = match &item.entry {
                Entry::Chief { text, .. } => {
                    (reply::own_words(text).1, true)
                }
                Entry::Agent { text, from: by, .. } => {
                    from = *by;
                    (text.clone(), true)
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
            (
                item.steering,
                Waiting {
                    id: item.id.clone(),
                    text: cut(&text, SHOWN),
                    full: text,
                    from,
                    can_withdraw,
                },
            )
        })
        .collect::<Vec<_>>();
    // A steering line is read by the running turn first; queued lines
    // run after it, so steering lines go above, arrival order kept.
    lines.sort_by_key(|(steering, _)| !*steering);
    lines.into_iter().map(|(_, line)| line).collect()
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
    let (id, text, can_withdraw, full, from) = (
        line.id.clone(),
        line.text.clone(),
        line.can_withdraw,
        line.full.clone(),
        line.from,
    );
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
        let now = action(Glyph::Send, "Steer", move |world| {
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
        let cancel = match can_withdraw {
            true => {
                first_line(rewind::withdraw(chat, id.clone())).boxed()
            }
            false => frame().boxed(),
        };
        // Not offered again while its answer is awaited.
        let cancelling = id.clone();
        let cancel = row((cancel,)).display(
            derived(move |world: &World| {
                let held =
                    world.get_resource::<Withdrawing>().is_some_and(
                        |held| held.holds(chat, &cancelling),
                    );
                match held {
                    true => Display::None,
                    false => Display::Flex,
                }
            })
            .when(every_frame()),
        );
        let theme = cx.theme();
        let (open_a, open_b, open_c, open_d) =
            (id.clone(), id.clone(), id.clone(), id.clone());
        let is_open = move |world: &World, id: &str| {
            world
                .get_resource::<Opened>()
                .is_some_and(|opened| opened.0.contains(id))
        };
        let toggle =
            {
                let closed = derived(move |world: &World| {
                    match is_open(world, &open_a) {
                        true => Display::None,
                        false => Display::Flex,
                    }
                })
                .when(every_frame());
                let opened = derived(move |world: &World| {
                    match is_open(world, &open_b) {
                        true => Display::Flex,
                        false => Display::None,
                    }
                })
                .when(every_frame());
                let flip = move |world: &mut World| {
                    let mut opened = world.resource_mut::<Opened>();
                    if !opened.0.remove(&open_c) {
                        opened.0.insert(open_c.clone());
                    }
                };
                let flip_again = flip.clone();
                row((
                    row((ghost_icon(Glyph::Into, "Show all", flip),))
                        .display(closed),
                    row((ghost_icon(
                        Glyph::Down,
                        "Show less",
                        flip_again,
                    ),))
                    .display(opened),
                ))
            };
        let sender = match from.and_then(|from| {
            hamlet_core::client::realm::agent(cx.world, from)
        }) {
            Some(agent) => {
                first_line(agent_mention(cx.world, agent)).boxed()
            }
            None => frame().boxed(),
        };
        let short = one_line(label(text.clone()).tone(Tone::Dim));
        let long = label(full.clone()).tone(Tone::Dim);
        let words_short =
            derived(move |world: &World| {
                match is_open(world, &open_d) {
                    true => Display::None,
                    false => Display::Flex,
                }
            })
            .when(every_frame());
        let shown_long = id.clone();
        let words_long =
            derived(move |world: &World| {
                match is_open(world, &shown_long) {
                    true => Display::Flex,
                    false => Display::None,
                }
            })
            .when(every_frame());
        // The words start level with the first line of the buttons
        // beside them, which are taller, as the chip and the notes
        // do.
        let level = first_line_inset(theme.text.body);
        row((
            first_line(toggle),
            sender,
            column((
                column((short,)).display(words_short),
                column((long,)).display(words_long),
            ))
            .grow(1.0)
            .min_width(px(0.0))
            .padding(level)
            .overflow(Overflow::clip()),
            first_line(note(words)),
            now,
            cancel,
        ))
        .gap(theme.space.gap)
        // Top left, as a fold's chevron is, when the words open to
        // several lines.
        .align(AlignItems::FlexStart)
        .padding(UiRect::axes(px(8.0), px(4.0)))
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
    use hamlet_core::client::chats::{Entry, Item};
    use hamlet_core::ui::styles::ICON;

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
            .map(|line| (line.id, line.text, line.can_withdraw))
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
    fn a_message_another_agent_sent_can_be_withdrawn() {
        let transcript = Transcript::from_items(vec![Item {
            id: "queued:1".into(),
            at: 0,
            queued: true,
            steering: false,
            entry: Entry::Agent {
                name: "Mira".into(),
                from: None,
                message: None,
                text: "done".into(),
            },
        }]);
        let lines = lines_in(&transcript);
        assert_eq!(lines[0].text, "done");
        assert!(lines[0].can_withdraw);
    }

    /// The cross of the strip of a hub whose chat holds a message
    /// another agent sent, id `queued:req-9`: pressed, it asks the
    /// server to withdraw exactly that id, and a refusal is told.
    #[test]
    fn the_cross_withdraws_an_agents_message_and_a_refusal_is_told() {
        use hamlet_core::client::outbox::Outbox;
        use hamlet_core::protocol::client as protocol;

        use crate::chat::Draft;
        use crate::testing::{convo, hub, panel_app};

        let mut app = panel_app();
        app.add_plugins(plugin);
        let hub = hub(&mut app);
        let chat = convo(&app).chat;
        app.world_mut().entity_mut(chat).insert(
            Transcript::from_items(vec![Item {
                id: "queued:req-9".into(),
                at: 0,
                queued: true,
                steering: false,
                entry: Entry::Agent {
                    name: "Mira".into(),
                    from: None,
                    message: None,
                    text: "done".into(),
                },
            }]),
        );
        app.update();
        hamlet_core::testing::mount(&mut app, strip(hub));
        app.update();
        let world = app.world_mut();
        let mut cross = world
            .query::<(Entity, &bevy::ui::widget::ImageNode)>()
            .iter(world)
            .find(|(_, image)| {
                image.image == Glyph::Cross.image(ICON)
            })
            .expect("the strip has a cross")
            .0;
        while world.get::<bevy::ui_widgets::Button>(cross).is_none() {
            cross = world
                .get::<bevy::ecs::hierarchy::ChildOf>(cross)
                .unwrap()
                .parent();
        }
        world.trigger(bevy::ui_widgets::Activate { entity: cross });
        app.update();
        let (to, item) = app
            .world()
            .resource::<Outbox>()
            .iter()
            .find_map(|message| match message {
                protocol::ClientMessage::Withdraw(w) => {
                    Some((w.id.clone(), w.item.clone()))
                }
                _ => None,
            })
            .expect("a withdraw was sent");
        assert_eq!(item, "queued:req-9");
        hamlet_core::client::receive(
            app.world_mut(),
            ServerMessage::Reply(Reply::new(
                to,
                ReplyKind::Error,
                "That message is not yours to take back.",
            )),
        );
        app.update();
        let draft = app.world().get::<Draft>(hub).unwrap();
        assert_eq!(
            draft.notice,
            "That message is not yours to take back."
        );
    }

    /// The cross is shorter than the button beside it, and the row
    /// sits at its top.
    #[test]
    fn the_cross_is_level_with_the_words_beside_it() {
        use bevy::asset::{AssetApp, AssetPlugin};
        use bevy::camera::{
            Camera, Camera2d, ComputedCameraValues, RenderTargetInfo,
        };
        use bevy::image::{Image, TextureAtlasLayout};
        use bevy::math::UVec2;
        use bevy::text::TextPlugin;
        use bevy::ui::widget::{ImageNode, Text};
        use bevy::ui::{UiGlobalTransform, UiPlugin};
        use hamlet_core::ui::widgets::platform::install_fonts;

        use crate::testing::{convo, hub, panel_app};

        let mut app = panel_app();
        app.add_plugins((
            AssetPlugin::default(),
            bevy::transform::TransformPlugin,
            bevy::input::InputPlugin,
            bevy::picking::PickingPlugin,
            bevy::picking::InteractionPlugin,
            TextPlugin,
            UiPlugin,
            plugin,
        ))
        .init_asset::<Image>()
        .init_asset::<TextureAtlasLayout>();
        install_fonts(app.world_mut());
        app.world_mut().spawn((
            Camera2d,
            Camera {
                computed: ComputedCameraValues {
                    target_info: Some(RenderTargetInfo {
                        physical_size: UVec2::splat(1000),
                        scale_factor: 1.0,
                    }),
                    ..Default::default()
                },
                ..Default::default()
            },
        ));
        let hub = hub(&mut app);
        let chat = convo(&app).chat;
        app.world_mut().entity_mut(chat).insert(
            Transcript::from_items(vec![Item {
                id: "line".into(),
                at: 0,
                queued: true,
                steering: true,
                entry: Entry::Chief {
                    name: "chief".into(),
                    text: "go on".into(),
                    images: Vec::new(),
                    files: Vec::new(),
                },
            }]),
        );
        app.update();
        hamlet_core::testing::mount(&mut app, strip(hub));
        app.update();
        app.update();
        let world = app.world_mut();
        let words = world
            .query::<(&Text, &UiGlobalTransform)>()
            .iter(world)
            .find(|(text, at)| {
                // The hidden Steer button has the word too.
                text.0 == "Steer" && at.translation.y > 0.0
            })
            .map(|(_, at)| at.translation.y);
        let cross = world
            .query::<(&ImageNode, &UiGlobalTransform)>()
            .iter(world)
            .find(|(image, _)| {
                image.image == Glyph::Cross.image(ICON)
            })
            .map(|(_, at)| at.translation.y);
        let (words, cross) = (words.unwrap(), cross.unwrap());
        assert!((words - cross).abs() <= 1.0, "{words} {cross}");
    }

    #[test]
    fn steering_lines_are_listed_above_queued_ones_each_in_arrival_order()
     {
        let line = |id: &str, steering: bool| Item {
            id: id.into(),
            at: 0,
            queued: true,
            steering,
            entry: Entry::Chief {
                name: "chief".into(),
                text: id.into(),
                images: Vec::new(),
                files: Vec::new(),
            },
        };
        let transcript = Transcript::from_items(vec![
            line("queued-1", false),
            line("steer-1", true),
            line("queued-2", false),
            line("steer-2", true),
        ]);
        let ids = lines_in(&transcript)
            .into_iter()
            .map(|line| line.id)
            .collect::<Vec<_>>();
        assert_eq!(
            ids,
            ["steer-1", "steer-2", "queued-1", "queued-2"]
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
        assert_eq!(waiting_words(&world, chat, "line"), "Steer");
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

    #[test]
    fn a_steer_button_makes_the_line_steer_immediately() {
        use bevy::ecs::hierarchy::ChildOf;
        use hamlet_core::client::outbox::Outbox;
        use hamlet_core::protocol::client as protocol;

        use crate::testing::{convo, hub, panel_app};

        let mut app = panel_app();
        app.add_plugins(plugin);
        let hub = hub(&mut app);
        let chat = convo(&app).chat;
        app.world_mut().entity_mut(chat).insert((
            Transcript::from_items(vec![Item {
                id: "line".into(),
                at: 0,
                queued: true,
                steering: false,
                entry: Entry::Chief {
                    name: "chief".into(),
                    text: "go on".into(),
                    images: Vec::new(),
                    files: Vec::new(),
                },
            }]),
            Status {
                pending: 1,
                ..Status::default()
            },
        ));
        app.update();
        hamlet_core::testing::mount(&mut app, strip(hub));
        app.update();
        let world = app.world_mut();
        let mut button = world
            .query::<(Entity, &bevy::ui::widget::Text)>()
            .iter(world)
            .find(|(_, text)| text.0 == "Steer")
            .expect("the strip has a Steer button")
            .0;
        while world.get::<bevy::ui_widgets::Button>(button).is_none()
        {
            button = world.get::<ChildOf>(button).unwrap().parent();
        }
        world.trigger(bevy::ui_widgets::Activate { entity: button });
        app.update();
        let steering = can_send_now(app.world(), chat, "line");
        assert!(!steering);
        assert_eq!(waiting_words(app.world(), chat, "line"), "Steer");
        let item =
            app.world().get::<Transcript>(chat).unwrap().items();
        assert_eq!(item[0].id, "line");
        let sent = app.world().resource::<Outbox>().iter().find_map(
            |message| match message {
                protocol::ClientMessage::SteerNow(steer) => {
                    Some(steer.item.clone())
                }
                _ => None,
            },
        );
        assert_eq!(sent.as_deref(), Some("line"));
    }

    fn steer_app() -> (App, Entity) {
        use crate::testing::panel_app;

        let mut app = panel_app();
        app.add_plugins(plugin);
        let chat = app
            .world_mut()
            .spawn((
                Transcript::from_items(vec![Item {
                    id: "line".into(),
                    at: 0,
                    queued: true,
                    steering: false,
                    entry: Entry::Chief {
                        name: "chief".into(),
                        text: "go on".into(),
                        images: Vec::new(),
                        files: Vec::new(),
                    },
                }]),
                Status {
                    pending: 1,
                    ..Status::default()
                },
            ))
            .id();
        app.update();
        (app, chat)
    }

    #[test]
    fn an_unrelated_error_keeps_a_pending_steer() {
        let (mut app, chat) = steer_app();
        let steer = RequestId::new();
        app.world_mut().trigger(SteerNow {
            chat,
            request: steer.clone(),
            item: "line".into(),
        });
        app.update();
        app.world_mut().trigger(Response {
            to: RequestId::new(),
            message: ServerMessage::Fault(Fault {
                text: "another request failed".into(),
                to: None,
            }),
        });
        app.update();
        assert_eq!(waiting_words(app.world(), chat, "line"), "Steer");
        assert!(!can_send_now(app.world(), chat, "line"));
        app.world_mut().trigger(Response {
            to: steer,
            message: ServerMessage::Reply(Reply::new(
                RequestId::new(),
                ReplyKind::Error,
                "steer refused",
            )),
        });
        app.update();
        assert_eq!(
            waiting_words(app.world(), chat, "line"),
            "Queued"
        );
        assert!(can_send_now(app.world(), chat, "line"));
    }

    #[test]
    fn a_lost_connection_drops_pending_steer() {
        let (mut app, chat) = steer_app();
        app.world_mut().trigger(SteerNow {
            chat,
            request: RequestId::new(),
            item: "line".into(),
        });
        app.update();
        app.world_mut().trigger(Reconnected);
        app.update();
        assert_eq!(
            waiting_words(app.world(), chat, "line"),
            "Queued"
        );
        assert!(can_send_now(app.world(), chat, "line"));
    }

    #[test]
    fn a_message_from_another_agent_can_be_sent_now_but_a_notice_cannot()
     {
        let (mut world, chat) = setup(Case {
            queued: true,
            working: true,
            ..Case::default()
        });
        let item = |entry| Item {
            id: "line".into(),
            at: 0,
            queued: true,
            steering: false,
            entry,
        };
        let mut set = |entry| {
            world
                .entity_mut(chat)
                .insert(Transcript::from_items(vec![item(entry)]));
        };
        set(Entry::Agent {
            name: "Mira".into(),
            from: None,
            message: None,
            text: "done".into(),
        });
        assert!(can_send_now(&world, chat, "line"));
        let mut set = |entry| {
            world
                .entity_mut(chat)
                .insert(Transcript::from_items(vec![item(entry)]));
        };
        set(Entry::Notice("compacting".into()));
        assert!(!can_send_now(&world, chat, "line"));
    }
}
