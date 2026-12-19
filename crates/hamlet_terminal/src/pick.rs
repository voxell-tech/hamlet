//! The menu the list's plus opens: a new terminal, or an agent's log
//! to pin.

use std::sync::Arc;

use bevy::app::{App, PostUpdate};
use bevy::ecs::component::Component;
use bevy::ecs::hierarchy::Children;
use bevy::ecs::query::{Added, With};
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Query, ResMut};
use bevy::ecs::world::World;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::math::Rect;
use bevy::picking::Pickable;
use bevy::text::{EditableText, TextEdit};
use bevy::ui::{
    AlignItems, Display, JustifyContent, PositionType, UiRect, Val,
    percent, px,
};
use hamlet_core::client::realm::Identity;
use hamlet_core::client::terminals::Terminal;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, TooltipExt, button, column, frame,
    label, menu_item, overlay, popup, row, text_field,
};
use hamlet_core::fynix::{
    Binding, ScopedExt, ViewExt, derived, every_frame, keyed,
    resource,
};
use hamlet_core::protocol::client::{AgentKind, TerminalKind};
use hamlet_core::ui::styles::{
    ICON, guides, link_row, note, text_input,
};
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::widgets::rect_of;
use hamlet_core::ui::{AnyView, View, with_cx};
use hamlet_society::pick::Thing;
use hamlet_society::thing_items::{ThingItem, ThingMenuAppExt};

use super::list::{Branch, Group, Listed, Row, What};
use super::{PanelId, Pins, open};

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Adding>()
        .init_resource::<Typed>()
        .add_thing_item(pin_bash)
        .add_systems(PostUpdate, (read_search, focus_search));
}

/// Where the open menu hangs, and its panel.
#[derive(Resource, Default, Clone, PartialEq)]
pub(super) struct Adding(Option<(Rect, PanelId)>);

/// What the search holds.
#[derive(Resource, Default, Clone, PartialEq)]
struct Typed(String);

/// The root of the search field.
#[derive(Component)]
struct Find;

/// Opens the menu of `panel` below `anchor`, as a press there would.
pub fn show_menu(world: &mut World, panel: &PanelId, anchor: Rect) {
    world.resource_mut::<Typed>().0.clear();
    world.resource_mut::<Adding>().0 = Some((anchor, panel.clone()));
}

/// Opens the menu from the press `node` of `panel`, or closes it.
pub(super) fn toggle(
    world: &mut World,
    node: bevy::ecs::entity::Entity,
    panel: &PanelId,
) {
    let shut = world.resource::<Adding>().0.is_some();
    world.resource_mut::<Typed>().0.clear();
    world.resource_mut::<Adding>().0 = if shut {
        None
    } else {
        rect_of(world, node).map(|anchor| (anchor, panel.clone()))
    };
}

fn read_search(
    root: Query<&Children, With<Find>>,
    texts: Query<&EditableText>,
    mut typed: ResMut<Typed>,
) {
    let Some(text) = root
        .iter()
        .flat_map(|children| children.iter().copied())
        .find_map(|child| texts.get(child).ok())
    else {
        return;
    };
    if text.value() != typed.0.as_str() {
        typed.0 = text.value().to_string();
    }
}

/// Puts the keyboard in the search as the menu opens.
fn focus_search(
    fields: Query<&Children, Added<Find>>,
    mut texts: Query<&mut EditableText>,
    mut focus: ResMut<InputFocus>,
) {
    for children in &fields {
        if let Some(&text) =
            children.iter().find(|&&kid| texts.contains(kid))
        {
            focus.set(text, FocusCause::Navigated);
            if let Ok(mut field) = texts.get_mut(text) {
                field.queue_edit(TextEdit::SelectAll);
            }
        }
    }
}

/// The menu of what to open or pin, while it is open.
pub fn open_menu() -> impl View {
    keyed(
        derived(|world: &World| world.resource::<Adding>().0.clone())
            .when(every_frame()),
        |adding| match adding {
            Some((anchor, panel)) => {
                let anchor = *anchor;
                let panel = panel.clone();
                with_cx(move |cx| {
                    popup(anchor, content(&panel))
                        .on_dismiss(|world, _| {
                            world.resource_mut::<Adding>().0 = None;
                        })
                        .min_width(px(cx.theme().space.menu_width))
                })
                .boxed()
            }
            None => frame().boxed(),
        },
    )
    .within(overlay(()))
}

fn content(panel: &PanelId) -> Vec<AnyView> {
    let panel = panel.clone();
    let new = with_cx(move |cx| {
        menu_item(
            row((
                glyph(Glyph::Plus, ICON).tone(Tone::Faint),
                label("New Terminal").wrap(false),
            ))
            .gap(cx.theme().space.menu_gap)
            .align(AlignItems::Center),
        )
        .on_activate({
            let panel = panel.clone();
            move |world| {
                world.resource_mut::<Adding>().0 = None;
                open(world, &panel);
            }
        })
    })
    .boxed();
    let tree = keyed(
        derived(|world: &World| {
            (
                world.resource::<Listed>().clone(),
                world.resource::<Pins>().clone(),
                world.resource::<Typed>().0.clone(),
            )
        })
        .when(every_frame()),
        |(listed, pins, typed)| {
            let mut rows = Vec::new();
            for group in &listed.0 {
                rows.extend(group_rows(group, pins, typed));
            }
            column(rows).gap(0.0).boxed()
        },
    )
    .within(column(()).gap(0.0))
    .boxed();
    vec![
        new,
        with_cx(|cx| {
            frame()
                .height(px(1.0))
                .fill(cx.theme().palette.border)
                .margin(UiRect::axes(px(0.0), px(4.0)))
        })
        .boxed(),
        search().boxed(),
        tree,
    ]
}

/// The search, with a word in it while it is empty.
fn search() -> impl View {
    column((
        text_field(Binding::new(String::new(), |_, _| {}))
            .width(percent(100.0))
            .rules(text_input)
            .tagged(Find),
        // The placeholder passes the pointer through to the field.
        column((label("Search agents")
            .tone(Tone::Faint)
            .wrap(false),))
        .position(PositionType::Absolute)
        .inset(UiRect::new(px(8.0), Val::Auto, px(0.0), px(0.0)))
        .justify(JustifyContent::Center)
        .display(resource::<Typed, _>(|typed| {
            if typed.0.is_empty() {
                Display::Flex
            } else {
                Display::None
            }
        }))
        .tagged(Pickable::IGNORE),
    ))
    .width(percent(100.0))
    .margin(UiRect::bottom(px(4.0)))
}

/// The rows of `group` the search leaves, under the group's title.
fn group_rows(
    group: &Group,
    pins: &Pins,
    typed: &str,
) -> Vec<AnyView> {
    let agents = visible(group, typed);
    if agents.is_empty() {
        return Vec::new();
    }
    let mut views = vec![hamlet_row(group.title.clone())];
    for (at, (row, dim)) in agents.iter().enumerate() {
        let What::Agent(branch) = &row.what else {
            unreachable!("only agents are visible");
        };
        let later = |path: &[String]| {
            agents[at + 1..].iter().any(|(next, _)| next.path == path)
        };
        let depth = row.path.len();
        // A level keeps its guide while a sibling is still to come.
        let rails = (1..depth)
            .map(|level| later(&row.path[..level]))
            .collect();
        views.push(agent_row(
            branch.clone(),
            Tree {
                depth,
                rails,
                last: !later(&row.path),
            },
            *dim,
            pins.0.contains(&branch.key),
        ));
    }
    views
}

/// The agents of `group` that `typed` leaves, dim if only above a
/// match.
fn visible<'a>(
    group: &'a Group,
    typed: &str,
) -> Vec<(&'a Row, bool)> {
    let word = typed.trim().to_lowercase();
    let agents = group
        .rows
        .iter()
        .filter(|row| matches!(&row.what, What::Agent(Branch { .. })))
        .collect::<Vec<_>>();
    if word.is_empty() || group.title.to_lowercase().contains(&word) {
        return agents.into_iter().map(|row| (row, false)).collect();
    }
    let hits = agents
        .iter()
        .filter(|row| matches!(&row.what, What::Agent(b) if called(b).to_lowercase().contains(&word)))
        .collect::<Vec<_>>();
    agents
        .iter()
        .filter_map(|row| {
            let What::Agent(branch) = &row.what else {
                return None;
            };
            let hit =
                hits.iter().any(|found| std::ptr::eq(**found, *row));
            let above = hits
                .iter()
                .any(|found| found.path.contains(&branch.key));
            (hit || above).then_some((*row, !hit))
        })
        .collect()
}

/// What an agent is called: its name, or its address.
pub(super) fn called(branch: &Branch) -> String {
    branch
        .name
        .clone()
        .unwrap_or_else(|| branch.address.clone())
}

fn hamlet_row(title: String) -> AnyView {
    with_cx(move |cx| {
        row((
            glyph(Glyph::Hamlet, ICON).tone(Tone::Dim),
            label(title.clone()).wrap(false),
        ))
        .gap(cx.theme().space.menu_gap)
        .align(AlignItems::Center)
        .padding(UiRect::axes(px(8.0), px(5.0)))
    })
    .boxed()
}

/// Where an agent stands in its hamlet's tree.
struct Tree {
    depth: usize,
    rails: Vec<bool>,
    last: bool,
}

/// How tall a row of the menu is, for its tree lines.
const ROW: f32 = 28.0;

/// One agent in its tree, with its log's pin.
#[expect(
    clippy::fn_params_excessive_bools,
    reason = "dimmed by the search, and pinned: two plain facts of \
              a row"
)]
fn agent_row(
    branch: Branch,
    tree: Tree,
    dim: bool,
    pinned: bool,
) -> AnyView {
    with_cx(move |cx| {
        let who = match branch.kind {
            AgentKind::Hand => Glyph::Shield,
            AgentKind::Hamlet if branch.lead => Glyph::Lead,
            AgentKind::Hamlet => Glyph::Robot,
            AgentKind::Worker => Glyph::Chip,
        };
        let tone = if dim || branch.log.is_none() {
            Tone::Faint
        } else {
            Tone::Body
        };
        let mut parts = Vec::<AnyView>::new();
        if tree.depth > 0 {
            parts.push(guides(tree.rails, tree.last, ROW).boxed());
        }
        parts.extend([
            glyph(who, ICON).tone(Tone::Dim).boxed(),
            label(called(&branch)).tone(tone).wrap(false).boxed(),
            row(()).grow(1.0).boxed(),
        ]);
        if branch.log.is_some() {
            let key = branch.key.clone();
            parts.push(
                button(glyph(
                    if pinned { Glyph::Pinned } else { Glyph::Pin },
                    ICON,
                ))
                .padding(UiRect::all(px(3.0)))
                .rules(link_row)
                .tooltip(move || {
                    note(if pinned {
                        "Unpin the bash"
                    } else {
                        "Pin the bash"
                    })
                })
                .on_activate(move |world| pin(world, &key))
                .boxed(),
            );
        }
        row(parts)
            .gap(cx.theme().space.menu_gap)
            .align(AlignItems::Center)
            .width(percent(100.0))
            .height(px(ROW))
            .padding(UiRect::new(px(26.0), px(4.0), px(0.0), px(0.0)))
    })
    .boxed()
}

/// Pins an agent's command log to the Terminal list, or releases it,
/// from the agent's menu.
fn pin_bash(world: &World, thing: Thing) -> Option<ThingItem> {
    let (Thing::Agent(agent) | Thing::House(agent)) = thing else {
        return None;
    };
    let id = world.get::<Identity>(agent)?.0;
    let logged =
        world.try_query::<&Terminal>()?.iter(world).any(|t| {
            t.0.kind == TerminalKind::Commands
                && t.0.agent == Some(id)
        });
    let key = format!("agent#{}", id.0);
    let pinned = world.get_resource::<Pins>()?.0.contains(&key);
    logged.then(|| {
        let (glyph, text) = match pinned {
            true => (Glyph::Pinned, "Unpin Bash"),
            false => (Glyph::Pin, "Pin Bash"),
        };
        ThingItem {
            glyph,
            tone: Tone::Info,
            text,
            act: Arc::new(move |world| pin(world, &key)),
        }
    })
}

/// Pins the bash of the agent of `key`, or releases it.
pub fn pin(world: &mut World, key: &str) {
    let mut pins = world.resource_mut::<Pins>();
    if !pins.0.remove(key) {
        pins.0.insert(key.to_owned());
    }
}
