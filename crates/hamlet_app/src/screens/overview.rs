//! The Hub's pages of the realm and of one hamlet.

mod hamlet;
mod record;
mod rows;

use std::collections::HashMap;

use bevy::app::{App, Update};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::query::{Has, With, Without};
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Query, ResMut};
use bevy::ecs::world::World;
use bevy::ui::{
    AlignItems, Display, InteractionDisabled, percent, px,
};
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{
    BehaviorExt, FrameProps, TooltipExt, button, column, frame,
    label, row,
};
use bevy_fynix::{
    ScopedExt, ViewExt, Visual, derived, keyed, resource,
};
use hamlet_client::messages::Veto;
use hamlet_client::outbox::RequestId;
use hamlet_client::realm::{
    Actions, Busy, Closed, HamletId, Identity, Left, Profile,
    Treasury,
};
use hamlet_client::waits::Waiting;
use hamlet_protocol::client as protocol;
use hamlet_realm::pick::Thing;
use hamlet_realm::terrace::glide_to_terrace;
use hamlet_ui::kinds::tile;
use hamlet_ui::styles::{
    Fills, ICON, action, bad_action, bare, buttons, card_button,
    card_name, close, group, note, raised, scroll_area, small_rules,
    title,
};
use hamlet_ui::theme::StatusKind;
use hamlet_ui::widgets::effects::{Variant, lit_panels};
use hamlet_ui::widgets::icons::{Glyph, glyph};
use hamlet_ui::widgets::platform::Wraps;
use hamlet_ui::widgets::tabs;
use hamlet_ui::{AnyView, Cx, View, kinds, rules, with_cx};

use self::hamlet::budget;
pub use self::hamlet::{Page, hamlet};
pub use self::record::Annals;
pub(crate) use self::rows::standing;
use self::rows::{agent_rows, hamlet_rows, pressable, stale};
use crate::standing::{Standing, need_you};
use crate::wait::Queue;
use crate::{chat, words, world_menu};

pub fn plugin(app: &mut App) {
    app.add_plugins((record::plugin, crate::naming::plugin))
        .init_resource::<Erasing>()
        // Its plans part reads them, filled by `plans::plugin`.
        .init_resource::<crate::plans::Plans>()
        // The realm's page lists what waits.
        .init_resource::<Queue>()
        .add_observer(disarm)
        .add_systems(Update, reconcile_erasing)
        .init_resource::<crate::forms::OpenForm>()
        .add_systems(Update, tabs::mark_on::<Page>);
}

/// A heading over a part of the panel, behind its icon.
pub(crate) fn heading(
    which: Glyph,
    text: impl Into<String>,
) -> AnyView {
    let text = text.into();
    with_cx(move |cx| {
        row((
            raised(glyph(which, ICON).tone(Tone::Dim)),
            label(text.clone())
                .size(cx.theme().text.heading)
                .bold(true)
                .wrap(false),
        ))
        .gap(6.0)
        .align(AlignItems::Center)
    })
    .boxed()
}

/// A [`heading`] with `end` at the far end of its line.
pub(crate) fn heading_line(
    which: Glyph,
    text: &'static str,
    end: AnyView,
) -> AnyView {
    with_cx(move |cx| {
        row((heading(which, text), frame().grow(1.0), end))
            .gap(cx.theme().space.gap)
            .align(AlignItems::Center)
            .width(percent(100.0))
    })
    .boxed()
}

/// The title of a part of a list, as the rail heads its parts.
pub(crate) fn part_title(text: String, tone: Tone) -> impl View {
    with_cx(move |cx| {
        label(text.clone())
            .size(cx.theme().text.heading)
            .bold(true)
            .tone(tone)
            .wrap(false)
    })
}

/// A [`part_title`] with its count.
fn counted(text: &str, count: usize) -> AnyView {
    row((
        part_title(text.to_owned(), Tone::Faint),
        label(count.to_string()).tone(Tone::Dim).wrap(false),
    ))
    .gap(6.0)
    .align(AlignItems::Center)
    .boxed()
}

/// The size of a figure of the day.
const FIGURE: f32 = 24.0;

/// The realm's page in `hub`: its figures, the plans' limits, what
/// waits, and the hamlets.
pub fn overview(hub: Entity) -> impl View {
    with_cx(move |cx| {
        column((
            // Stopping every agent stands apart, at the far end.
            row((title("Realm"), frame().grow(1.0), stop_all()))
                .gap(cx.theme().space.gap)
                .align(AlignItems::Center),
            // A realm with no hamlet shows only the ways to begin.
            keyed(derived(any_hamlet).when(stale()), move |&any| {
                if any { today() } else { get_started(hub) }
            })
            .within(bare()),
            // Ways about the world, under the figures they lead to.
            buttons(vec![
                action(
                    Glyph::Hearth,
                    "Your Hearth",
                    crate::chief::go_home,
                )
                .tooltip(|| note(words::HEARTH))
                .boxed(),
                action(Glyph::Anchor, "Terrace", glide_to_terrace)
                    .tooltip(|| {
                        note(
                            "The Lighthouse, the Hall and the \
                             library",
                        )
                    })
                    .boxed(),
                action(
                    Glyph::Profile,
                    "New Profile",
                    world_menu::ask_new_profile,
                )
                .tooltip(|| note(words::PROFILE))
                .boxed(),
            ]),
            scroll_area((column((
                crate::plans::part(),
                needs(),
                hamlets(hub),
                closed(hub),
            ))
            .gap(cx.theme().space.section),)),
        ))
        .fills_height()
        .gap(cx.theme().space.section)
    })
}

/// Whether the realm has a hamlet open.
fn any_hamlet(world: &World) -> bool {
    world
        .try_query_filtered::<(), With<HamletId>>()
        .is_some_and(|mut hamlets| {
            hamlets.iter(world).next().is_some()
        })
}

/// The ways a new chief begins: the Hand, or a hamlet.
fn get_started(hub: Entity) -> AnyView {
    with_cx(move |cx| {
        column((
            part_title("Get started".into(), Tone::Faint),
            start_card(
                Glyph::Tower,
                "Talk to the Hand",
                "Your own agent. Ask it anything, or to set things \
                 up for you.",
                move |world| talk_to_hand(world, hub),
            ),
            start_card(
                Glyph::Folder,
                "Work on a Folder",
                "Create a hamlet: a team of agents that works on \
                 one folder of yours.",
                world_menu::ask_found,
            ),
        ))
        .gap(cx.theme().space.gap)
    })
    .boxed()
}

/// Opens the Hand's chat in `hub`.
fn talk_to_hand(world: &mut World, hub: Entity) {
    if let Some(hand) = hamlet_client::realm::hand(world) {
        crate::convo::seat(world, hub, hand);
        crate::hub::show(world, hub, crate::hub::Showing::Thread);
    }
}

/// A card of [`get_started`] that does `act` when pressed.
fn start_card(
    which: Glyph,
    head: &'static str,
    words: &'static str,
    act: impl Fn(&mut World) + Send + Sync + Clone + 'static,
) -> AnyView {
    with_cx(move |cx| {
        let gap = cx.theme().space.gap;
        button(
            row((
                glyph(which, ICON).tone(Tone::Dim),
                column((label(head).bold(true), note(words)))
                    .gap(gap / 2.0)
                    .grow(1.0)
                    .min_width(px(0.0))
                    .align(AlignItems::FlexStart),
                glyph(Glyph::Into, ICON).tone(Tone::Dim),
            ))
            .gap(gap)
            .grow(1.0)
            .align(AlignItems::Center),
        )
        .rules(card_button)
        .tagged(Variant::Default)
        .on_activate(act.clone())
    })
    .boxed()
}

/// The button that stops every agent.
fn stop_all() -> AnyView {
    keyed(
        derived(|world: &World| {
            let today = today_of(world);
            today.working + today.needs > 0
        })
        .when(bevy_fynix::every_frame()),
        |&any| {
            let stop = bad_action(Glyph::Stop, "Stop All", |world| {
                let request = RequestId::new();
                crate::toasts::announce(
                    world,
                    request.clone(),
                    "Stopped every agent",
                );
                world.trigger(Veto {
                    request,
                    agent: None,
                });
                world.flush();
            });
            if any {
                stop
            } else {
                row((stop.tagged(InteractionDisabled),))
                    .rules(faded)
                    .boxed()
            }
        },
    )
    .within(bare())
    .boxed()
}

/// Faded as disabled, less in light mode where red would be
/// unreadable.
fn faded(cx: &mut Cx) {
    let opacity = if lit_panels(cx.theme()) { 0.85 } else { 0.5 };
    cx.set::<Visual>(move |visual, _| visual.opacity(opacity));
}

/// How the realm stands today.
#[derive(Clone, PartialEq)]
struct Today {
    needs: usize,
    working: usize,
    resting: usize,
    profiles: usize,
    harbor: usize,
}

fn today_of(world: &World) -> Today {
    let needs = world
        .try_query::<&Waiting>()
        .map_or(0, |mut waits| waits.iter(world).count());
    let (mut working, mut resting) = (0, 0);
    if let Some(mut query) = world.try_query_filtered::<Has<Busy>, (
        With<Identity>,
        Without<Left>,
    )>() {
        for busy in query.iter(world) {
            if busy {
                working += 1;
            } else {
                resting += 1;
            }
        }
    }
    let (mut profiles, mut harbor) = (0, 0);
    if let Some(mut query) = world.try_query::<&Profile>() {
        for profile in query.iter(world).map(|profile| &profile.0) {
            if profile.left.is_some() {
                continue;
            }
            match profile.arrival {
                protocol::Arrival::Housed => profiles += 1,
                _ => harbor += 1,
            }
        }
    }
    Today {
        needs,
        working,
        resting,
        profiles,
        harbor,
    }
}

/// One figure of the day on a card of its own.
fn figure(
    count: usize,
    which: Glyph,
    words: &'static str,
    tone: Tone,
    tip: &'static str,
) -> AnyView {
    let (mark, words_tone) = if count == 0 {
        (Tone::Dim, Tone::Dim)
    } else {
        (tone, Tone::Body)
    };
    tile((
        row((
            glyph(which, ICON).tone(mark),
            label(count.to_string())
                .size(FIGURE)
                .bold(true)
                .tone(words_tone)
                .wrap(false),
        ))
        .gap(6.0)
        .align(AlignItems::Center),
        label(words).tone(words_tone).wrap(false).rules(small_rules),
    ))
    // As wide as its words, and the row's room left shared out.
    .grow(1.0)
    .tooltip(move || note(tip))
    .boxed()
}

/// The day's figures.
fn today() -> AnyView {
    keyed(
        derived(today_of).when(bevy_fynix::every_frame()),
        |today| {
            let (waits, works, rests) =
                (Standing::Waits, Standing::Works, Standing::Rests);
            let figures = vec![
                figure(
                    today.needs,
                    waits.glyph(),
                    need_you(today.needs),
                    waits.tone(),
                    "Waits for your answer",
                ),
                figure(
                    today.working,
                    works.glyph(),
                    "at work",
                    works.tone(),
                    "Agents working now",
                ),
                figure(
                    today.resting,
                    rests.glyph(),
                    "at rest",
                    rests.tone(),
                    "Agents resting until there is work",
                ),
                figure(
                    today.profiles,
                    Glyph::Profile,
                    match today.profiles {
                        1 => "profile",
                        _ => "profiles",
                    },
                    Tone::Body,
                    words::PROFILE,
                ),
                figure(
                    today.harbor,
                    Glyph::Anchor,
                    "arriving",
                    Tone::Body,
                    words::HARBOR,
                ),
            ];
            // Tight, so five fit a narrow page.
            row(figures)
                .gap(6.0)
                .align(AlignItems::Stretch)
                .tagged(Wraps)
                .rules(rules::narrow)
                .boxed()
        },
    )
    .within(bare())
    .boxed()
}

/// What waits for the chief, under its heading.
fn needs() -> AnyView {
    let head = keyed(resource(Queue::len), |&count| {
        counted("Needs you", count)
    })
    .within(bare());
    with_cx(move |cx| {
        column((head, crate::wait::waiting()))
            .gap(cx.theme().space.gap)
            // Out of the page while nothing waits, its gap with it.
            .display(resource::<Queue, _>(|queue| {
                if queue.is_empty() {
                    Display::None
                } else {
                    Display::Flex
                }
            }))
    })
    .boxed()
}

/// A hamlet as its card on the realm's page.
#[derive(Clone, PartialEq)]
struct HamletCard {
    hamlet: Entity,
    title: String,
    standing: (Glyph, String, StatusKind),
    lead: Option<String>,
    account: String,
    spent: Option<rows::Meter>,
}

fn hamlet_cards(world: &World) -> Vec<HamletCard> {
    hamlet_rows(world)
        .into_iter()
        .map(|facts| {
            let agents = agent_rows(world, Some(facts.hamlet));
            let living = agents
                .iter()
                .filter(|row| !row.gone)
                .collect::<Vec<_>>();
            let how_many = |standing| {
                living
                    .iter()
                    .filter(|row| row.standing == standing)
                    .count()
            };
            let lead = living
                .iter()
                .find(|row| row.lead)
                .map(|row| format!("Lead: {}", row.name));
            HamletCard {
                hamlet: facts.hamlet,
                title: facts.title,
                standing: standing(
                    living.len(),
                    how_many(Standing::Works),
                    how_many(Standing::Waits),
                ),
                lead,
                // Its budget shows once something is spent.
                account: match world.get::<Treasury>(facts.hamlet) {
                    Some(t)
                        if t.0.spent.micros > 0
                            || t.0.spent.ms > 0 =>
                    {
                        facts.account
                    }
                    _ => String::new(),
                },
                spent: facts.spent,
            }
        })
        .collect()
}

/// Each hamlet on a card that opens its page in `hub`.
fn hamlets(hub: Entity) -> AnyView {
    keyed(derived(hamlet_cards).when(stale()), move |cards| {
        if cards.is_empty() {
            return column(()).boxed();
        }
        let mut parts = vec![counted("Hamlets", cards.len())];
        parts.extend(cards.iter().cloned().map(|card| {
            let hamlet = card.hamlet;
            let mut lines = Vec::from_iter(
                card.lead.map(|lead| note(lead).boxed()),
            );
            if !card.account.is_empty() {
                lines.push(budget(card.account, card.spent));
            }
            pressable(
                Thing::Common(hamlet),
                card.title,
                card.standing,
                lines,
                move |world| {
                    crate::hub::show(
                        world,
                        hub,
                        crate::hub::Showing::Hamlet(hamlet),
                    );
                    crate::hub::look_at(
                        world,
                        hub,
                        Thing::Common(hamlet),
                    );
                },
            )
            .boxed()
        }));
        group(parts).boxed()
    })
    .within(bare())
    .boxed()
}

/// The closed hamlet each Hub asks before deleting for good, by its
/// id and the time it closed.
#[derive(Resource, Default)]
struct Erasing(HashMap<Entity, (String, i64)>);

impl Erasing {
    fn asked(world: &World, hub: Entity) -> Option<(String, i64)> {
        world.resource::<Erasing>().0.get(&hub).cloned()
    }

    fn ask(
        world: &mut World,
        hub: Entity,
        asked: Option<(String, i64)>,
    ) {
        let mut erasing = world.resource_mut::<Erasing>();
        match asked {
            Some(asked) => erasing.0.insert(hub, asked),
            None => erasing.0.remove(&hub),
        };
    }
}

/// The closed hamlets of a Hub's realm page.
#[derive(Component)]
struct ClosedPanel(Entity);

fn disarm(
    gone: bevy::ecs::observer::On<
        bevy::ecs::lifecycle::Remove<ClosedPanel>,
    >,
    panels: Query<&ClosedPanel>,
    mut erasing: ResMut<Erasing>,
) {
    if let Ok(ClosedPanel(hub)) = panels.get(gone.entity) {
        erasing.0.remove(hub);
    }
}

fn reconcile_erasing(
    closed: bevy::ecs::system::Res<Closed>,
    mut erasing: ResMut<Erasing>,
) {
    let stale = erasing.0.values().any(|(id, at)| {
        !closed.0.iter().any(|h| &h.id == id && h.at == *at)
    });
    if stale {
        erasing.0.retain(|_, (id, at)| {
            closed.0.iter().any(|h| &h.id == id && h.at == *at)
        });
    }
}

/// The closed hamlets on `hub`'s realm page.
fn closed(hub: Entity) -> AnyView {
    keyed(
        derived(move |world: &World| {
            (
                world.resource::<Closed>().0.clone(),
                world
                    .resource::<Actions>()
                    .is_supported("restore-hamlet"),
                world
                    .resource::<Actions>()
                    .is_supported("erase-hamlet"),
                Erasing::asked(world, hub),
            )
        })
        .when(bevy_fynix::every_frame()),
        move |(closed, restore, erase, asking)| {
            if closed.is_empty() {
                return column(()).boxed();
            }
            let mut parts =
                vec![counted("Closed down", closed.len())];
            for hamlet in closed {
                let mut actions = Vec::new();
                if *restore {
                    let id = hamlet.id.clone();
                    actions.push(action(
                        Glyph::Restore,
                        "Restore",
                        move |world| {
                            if world
                                .resource::<Actions>()
                                .is_supported("restore-hamlet")
                            {
                                Erasing::ask(world, hub, None);
                                chat::command(
                                    world,
                                    format!("/restore-hamlet {id}"),
                                );
                            }
                        },
                    ));
                }
                // Deleting for good stands apart, at the far end.
                actions.push(frame().grow(1.0).boxed());
                let armed = asking.as_ref()
                    == Some(&(hamlet.id.clone(), hamlet.at));
                if *erase && !armed {
                    let id = hamlet.id.clone();
                    let at = hamlet.at;
                    actions.push(bad_action(
                        Glyph::Gone,
                        "Delete",
                        move |world| {
                            let asked = Some((id.clone(), at));
                            Erasing::ask(world, hub, asked);
                        },
                    ));
                }
                let mut card = vec![
                    card_name(hamlet.name.clone(), Tone::Body)
                        .boxed(),
                    note(hamlet.reason.clone()).boxed(),
                    row(actions).align(AlignItems::Center).boxed(),
                ];
                if *erase && armed {
                    let id = hamlet.id.clone();
                    let at = hamlet.at;
                    let name = hamlet.name.clone();
                    card.push(
                        close((
                            note(format!(
                                "Delete {} for good?",
                                hamlet.name
                            )),
                            note(
                                "Every archived worktree is \
                                 deleted. This cannot be undone.",
                            ),
                            buttons(vec![
                                bad_action(
                                    Glyph::Gone,
                                    "Delete",
                                    move |world| {
                                        Erasing::ask(world, hub, None);
                                        if world
                                            .resource::<Actions>()
                                            .is_supported(
                                                "erase-hamlet",
                                            )
                                            && world
                                                .resource::<Closed>()
                                                .0
                                                .iter()
                                                .any(|h| {
                                                    h.id == id
                                                        && h.at == at
                                                })
                                        {
                                            crate::hub::erasure::expect_hamlet(
                                                world,
                                                id.clone(),
                                                name.clone(),
                                            );
                                            chat::command(
                                                world,
                                                format!(
                                                    "/erase-hamlet \
                                                     {id}"
                                                ),
                                            );
                                        }
                                    },
                                ),
                                action(
                                    Glyph::Back,
                                    "Cancel",
                                    move |world| {
                                        Erasing::ask(world, hub, None);
                                    },
                                ),
                            ]),
                        ))
                        .boxed(),
                    );
                }
                parts.push(kinds::card(card).boxed());
            }
            group(parts).boxed()
        },
    )
    .within(bare().tagged(ClosedPanel(hub)))
    .boxed()
}

/// Sends a chief's command to `hamlet`, whoever the chat is with.
pub(crate) fn tell(world: &mut World, hamlet: Entity, text: String) {
    let Some(name) =
        world.get::<HamletId>(hamlet).map(|id| id.0.clone())
    else {
        return;
    };
    chat::decree(world, &name, text);
}

#[cfg(test)]
mod tests {
    use hamlet_protocol::client as protocol;

    use super::*;
    use crate::testing::{panel_app, words};

    #[test]
    fn closed_hamlets_restore_and_need_confirmation_to_erase() {
        use hamlet_client::outbox::Outbox;

        use crate::testing::press;
        let mut app = panel_app();
        app.add_plugins(plugin);
        let mut state = hamlet_testing::realm::state();
        state.actions = hamlet_testing::realm::actions(&[
            "restore-hamlet",
            "erase-hamlet",
        ]);
        state.closed = vec![protocol::ClosedHamlet {
            id: "mill".into(),
            name: "The Mill".into(),
            at: 100,
            by: "chief".into(),
            reason: "Finished grinding".into(),
        }];
        hamlet_client::receive(
            app.world_mut(),
            protocol::ServerMessage::State(state),
        );
        let hub = crate::testing::hub(&mut app);
        bevy_fynix::mount::<hamlet_ui::theme::HamletTheme>(
            app.world_mut(),
            overview(hub),
        );
        app.update();
        assert!(words(&mut app).iter().any(|s| s == "Closed down"));
        press(&mut app, "Restore");
        assert!(app.world().resource::<Outbox>().iter().any(|m| matches!(m, protocol::ClientMessage::Say(s) if s.text == "/restore-hamlet mill" && s.to == protocol::AgentId(1))));
        press(&mut app, "Delete");
        assert!(!app.world().resource::<Outbox>().iter().any(|m| matches!(m, protocol::ClientMessage::Say(s) if s.text.starts_with("/erase-hamlet"))));
        app.update();
        assert!(
            words(&mut app)
                .iter()
                .any(|s| s == "Delete The Mill for good?")
        );
        press(&mut app, "Delete");
        assert!(app.world().resource::<Outbox>().iter().any(|m| matches!(m, protocol::ClientMessage::Say(s) if s.text == "/erase-hamlet mill" && s.to == protocol::AgentId(1))));
        app.world_mut().resource_mut::<Actions>().0.clear();
        app.update();
        let shown = words(&mut app);
        assert!(
            !shown.iter().any(|s| s == "Restore" || s == "Delete")
        );
    }

    #[test]
    fn restoring_or_leaving_the_closed_list_disarms_permanent_deletion()
     {
        use crate::testing::press;
        let mut app = panel_app();
        app.add_plugins(plugin);
        let mut state = hamlet_testing::realm::state();
        state.actions = hamlet_testing::realm::actions(&[
            "restore-hamlet",
            "erase-hamlet",
        ]);
        state.closed = vec![protocol::ClosedHamlet {
            id: "mill".into(),
            name: "Mill".into(),
            at: 100,
            by: "chief".into(),
            reason: "Done".into(),
        }];
        hamlet_client::receive(
            app.world_mut(),
            protocol::ServerMessage::State(state.clone()),
        );
        let hub = crate::testing::hub(&mut app);
        let root = bevy_fynix::mount::<hamlet_ui::theme::HamletTheme>(
            app.world_mut(),
            closed(hub),
        );
        app.update();
        press(&mut app, "Delete");
        app.update();
        press(&mut app, "Restore");
        app.update();
        assert!(
            !words(&mut app)
                .contains(&"Delete Mill for good?".into())
        );
        press(&mut app, "Delete");
        app.update();
        app.world_mut().despawn(root);
        app.update();
        bevy_fynix::mount::<hamlet_ui::theme::HamletTheme>(
            app.world_mut(),
            closed(hub),
        );
        app.update();
        assert!(
            !words(&mut app)
                .contains(&"Delete Mill for good?".into())
        );
        press(&mut app, "Delete");
        app.update();
        state.closed[0].at = 200;
        hamlet_client::receive(
            app.world_mut(),
            protocol::ServerMessage::State(state),
        );
        app.update();
        assert!(
            !words(&mut app)
                .contains(&"Delete Mill for good?".into())
        );
    }
}
