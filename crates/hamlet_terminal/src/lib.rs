//! The Terminal panel: terminals of the realm's machines and agents'
//! command logs, each panel showing one terminal beside a list of
//! them.

mod carry;
mod input;
pub mod keys;
mod list;
mod mouse;
mod pick;
mod resize;
mod screen;

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::app::{App, Startup, Update};
use bevy::color::{Alpha, Color};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::Children;
use bevy::ecs::observer::On;
use bevy::ecs::query::With;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_changed;
use bevy::ecs::system::{Commands, Query, Res, ResMut};
use bevy::ecs::world::World;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::picking::Pickable;
use bevy::ui::widget::Text;
use bevy::ui::{
    AlignItems, Outline, Overflow, PositionType, UiRect, percent, px,
};
use hamlet_core::client::devices::ThisDevice;
use hamlet_core::client::outbox::RequestId;
use hamlet_core::client::terminals::{
    self, TerminalId, TerminalOpened, Watched,
};
use hamlet_core::fynix::dock::{DockTab, DockTree, DockWindowKind};
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, TooltipExt, button, column, frame,
    label, row,
};
use hamlet_core::fynix::{
    ScopedExt, Theme, ViewExt, derived, every_frame, keyed,
};
use hamlet_core::overlays::OverlayAppExt;
use hamlet_core::panels::{
    DeskCapture, PanelAppExt, ShowPanel, flush_panel, number,
    on_a_desk,
};
use hamlet_core::remember::RememberAppExt;
use hamlet_core::ui::styles::{
    Fills, ICON, caption, description, link_row, note,
};
use hamlet_core::ui::theme::HamletTheme;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::{AnyView, View, with_cx};

use self::list::Listed;
pub use self::pick::{open_menu, pin, show_menu};
pub use self::screen::Canvas;

/// The size a terminal opens at before its canvas has been measured.
const FIRST_SIZE: (u16, u16) = (80, 24);

/// The id of the first Terminal panel.
pub const PANEL: &str = "terminal";

pub fn plugin(app: &mut App) {
    app.add_numbered_panel(PANEL, window)
        .add_overlay(30, || open_menu().boxed())
        .init_resource::<Panels>()
        .init_resource::<Handing>()
        .init_resource::<Opening>()
        .remember_as::<Shown, _>(
            "terminals",
            |shown| shown.0.clone(),
            |shown, kept| shown.0 = kept,
        )
        .init_resource::<Restoring>()
        .add_systems(Startup, restore)
        .remember_as::<Folds, _>(
            "terminal_folds",
            |folds| folds.0.clone(),
            |folds, kept| folds.0 = kept,
        )
        .remember_as::<Pins, _>(
            "terminal_pins",
            |pins| pins.0.clone(),
            |pins, kept| pins.0 = kept,
        )
        .add_observer(opened)
        .add_systems(
            Update,
            (
                (
                    forget_closed
                        .run_if(resource_changed::<DockTree>)
                        .after(DeskCapture),
                    hand_keys,
                    keep_watching,
                    screen::draw,
                    screen::fit,
                )
                    .chain(),
                light_edge,
                name_tabs,
            ),
        )
        .add_plugins((
            input::plugin,
            list::plugin,
            carry::plugin,
            pick::plugin,
            resize::plugin,
        ));
}

/// The dock window of the Terminal panel `id`.
fn window(id: &str) -> DockWindowKind<HamletTheme> {
    let panel = PanelId(id.to_owned());
    DockWindowKind::new(TITLE, move || flush_panel(contents(&panel)))
        .icon(Glyph::Terminal.image(ICON))
}

/// The name of a Terminal panel, and of its tab while it shows none.
const TITLE: &str = "Terminal";

/// The most letters of a terminal's name a tab shows.
const TAB_LETTERS: usize = 20;

/// The most letters of a terminal's last command its panel's heading
/// shows.
const PREVIEW_LETTERS: usize = 48;

fn is_panel(id: &str) -> bool {
    id == PANEL || number(PANEL, id).is_some()
}

/// The Terminal panels the dock holds, each once, in a lasting order.
fn in_dock(world: &World) -> Vec<PanelId> {
    let Some((tree, root)) = world
        .get_resource::<DockTree>()
        .and_then(|tree| Some((tree, tree.root?)))
    else {
        return Vec::new();
    };
    let mut found = tree
        .leaves_under(root)
        .into_iter()
        .flat_map(|(_, leaf)| {
            leaf.tabs().map(|(id, _)| id.to_owned())
        })
        .filter(|id| is_panel(id))
        .map(PanelId)
        .collect::<Vec<_>>();
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found.dedup();
    found
}

/// What each Terminal panel shows, as the view keeps it.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct Shown(pub BTreeMap<String, String>);

/// What each Terminal panel's list has folded away.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct Folds(pub BTreeMap<String, BTreeSet<String>>);

/// The agents whose bash logs the lists show, as `agent#<id>`.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct Pins(pub BTreeSet<String>);

/// What Terminal panels are to show again once they and it are there.
#[derive(Resource, Default, Clone, PartialEq, Debug)]
pub struct Restoring(pub BTreeMap<String, String>);

/// Shows again what each Terminal panel showed at the last launch.
fn restore(shown: Res<Shown>, mut restoring: ResMut<Restoring>) {
    restoring.0.clone_from(&shown.0);
}

/// Names each Terminal panel's tab after the terminal it shows.
fn name_tabs(
    tabs: Query<(Entity, &DockTab)>,
    tree: Option<Res<DockTree>>,
    panels: Res<Panels>,
    listed: Res<Listed>,
    children: Query<&Children>,
    mut texts: Query<&mut Text>,
) {
    let Some(tree) = tree else {
        return;
    };
    for (node, tab) in &tabs {
        let Some(window) = tree.leaf(tab.leaf).and_then(|leaf| {
            leaf.tabs()
                .find(|(_, id)| *id == tab.tab)
                .map(|(window, _)| window)
        }) else {
            continue;
        };
        if !is_panel(window) {
            continue;
        }
        let item = panels
            .active(&PanelId(window.to_owned()))
            .and_then(|terminal| listed.find(terminal));
        let name = tab_name(item);
        let Some(label) = children
            .iter_descendants_depth_first(node)
            .find(|kid| texts.contains(*kid))
        else {
            continue;
        };
        let Ok(mut text) = texts.get_mut(label) else {
            continue;
        };
        if text.0 != name {
            text.0 = name;
        }
    }
}

/// The name of the tab of a panel showing `item`.
fn tab_name(item: Option<&list::Item>) -> String {
    match item {
        None => TITLE.to_owned(),
        Some(item) => list::elided(&item.name, TAB_LETTERS),
    }
}

/// Forgets the panels neither the dock nor a desk holds.
fn forget_closed(world: &mut World) {
    let docked = in_dock(world);
    let gone = world
        .resource::<Panels>()
        .0
        .keys()
        .filter(|panel| !docked.contains(panel))
        .cloned()
        .collect::<Vec<_>>();
    for panel in gone {
        let shown = world
            .resource_mut::<Panels>()
            .0
            .remove(&panel)
            .and_then(|kept| kept.active)
            .and_then(|terminal| world.get::<TerminalId>(terminal))
            .map(|id| id.0.clone());
        if let Some(terminal) = shown
            && on_a_desk(world, &panel.0)
        {
            world
                .resource_mut::<Restoring>()
                .0
                .insert(panel.0, terminal);
        }
    }
    let kept = world
        .resource::<Restoring>()
        .0
        .keys()
        .filter(|panel| {
            docked.contains(&PanelId((*panel).clone()))
                || on_a_desk(world, panel)
        })
        .cloned()
        .collect::<BTreeSet<_>>();
    world
        .resource_mut::<Restoring>()
        .0
        .retain(|panel, _| kept.contains(panel));
    let folded = world
        .resource::<Folds>()
        .0
        .keys()
        .filter(|panel| {
            docked.contains(&PanelId((*panel).clone()))
                || on_a_desk(world, panel)
        })
        .cloned()
        .collect::<BTreeSet<_>>();
    if world.resource::<Folds>().0.len() != folded.len() {
        world
            .resource_mut::<Folds>()
            .0
            .retain(|panel, _| folded.contains(panel));
    }
}

/// A Terminal panel's dock window id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct PanelId(pub String);

impl PanelId {
    /// The first Terminal panel.
    pub fn first() -> Self {
        Self(PANEL.to_owned())
    }
}

/// What each Terminal panel shows and keeps.
#[derive(Resource, Default)]
pub struct Panels(HashMap<PanelId, Panel>);

#[derive(Clone, Default)]
pub(crate) struct Panel {
    /// The terminal it shows.
    pub(crate) active: Option<Entity>,
    /// The columns and rows its screen has room for.
    pub(crate) room: Option<(u16, u16)>,
    /// Its list is out of sight.
    pub(crate) list_hidden: bool,
    /// The width its list was dragged to, in logical pixels.
    pub(crate) list_width: Option<f32>,
}

impl Panels {
    /// The terminal `panel` shows.
    pub fn active(&self, panel: &PanelId) -> Option<Entity> {
        self.0.get(panel).and_then(|panel| panel.active)
    }

    pub(crate) fn get(&self, panel: &PanelId) -> Option<&Panel> {
        self.0.get(panel)
    }

    pub(crate) fn edit(&mut self, panel: &PanelId) -> &mut Panel {
        self.0.entry(panel.clone()).or_default()
    }

    /// The width of the list of `panel`, `first` until it is dragged.
    pub(crate) fn list_width(
        &self,
        panel: &PanelId,
        first: f32,
    ) -> f32 {
        self.get(panel)
            .and_then(|panel| panel.list_width)
            .unwrap_or(first)
    }

    /// Hides the list of `panel`.
    pub fn hide_list(&mut self, panel: &PanelId) {
        self.edit(panel).list_hidden = true;
    }
}

/// A line inside the panel's edge, shown while its screen has the
/// keys.
#[derive(Component)]
#[require(Pickable = Pickable::IGNORE)]
struct Edge(PanelId);

/// How strongly the [`Edge`] shows the accent.
const EDGE_ALPHA: f32 = 0.45;

/// Shows a panel's [`Edge`] while its screen has the keys.
fn light_edge(
    focus: Option<Res<InputFocus>>,
    canvases: Query<&Canvas>,
    theme: Option<Res<Theme<HamletTheme>>>,
    edges: Query<(Entity, &Edge, Option<&Outline>)>,
    mut commands: Commands,
) {
    let focused = focus
        .and_then(|focus| focus.get())
        .and_then(|node| canvases.get(node).ok());
    let lit = theme.map_or(Color::NONE, |theme| {
        theme.0.palette.accent_fill.with_alpha(EDGE_ALPHA)
    });
    for (edge, Edge(panel), outline) in &edges {
        let color = if focused.is_some_and(|c| c.0 == *panel) {
            lit
        } else {
            Color::NONE
        };
        if outline.is_none_or(|outline| outline.color != color) {
            commands.entity(edge).try_insert(Outline::new(
                px(1.0),
                px(-1.0),
                color,
            ));
        }
    }
}

/// The panel whose screen is to be given the keys once it is there.
#[derive(Resource, Default)]
struct Handing(Option<PanelId>);

/// The open a panel waits on, to show what it opens.
#[derive(Resource, Default)]
struct Opening(Option<(RequestId, PanelId)>);

/// What each of `panels` shows, no terminal in two panels.
fn claims(
    panels: &[PanelId],
    had: impl Fn(&PanelId) -> Option<Entity>,
    there: impl Fn(Entity) -> bool,
    again: impl Fn(&PanelId) -> Option<Entity>,
) -> Vec<(PanelId, Option<Entity>)> {
    let mut taken = Vec::new();
    let mut kept = panels
        .iter()
        .map(|panel| {
            let active = had(panel)
                .filter(|terminal| there(*terminal))
                .filter(|terminal| !taken.contains(terminal));
            taken.extend(active);
            (panel.clone(), active)
        })
        .collect::<Vec<_>>();
    for (panel, active) in &mut kept {
        if active.is_none() {
            *active = again(panel)
                .filter(|terminal| there(*terminal))
                .filter(|terminal| !taken.contains(terminal));
            taken.extend(*active);
        }
    }
    kept
}

/// Keeps what each panel shows and watches only those terminals.
fn keep_watching(world: &mut World) {
    let panels = in_dock(world);
    let again = world
        .resource::<Restoring>()
        .0
        .iter()
        .filter_map(|(panel, id)| {
            terminals::find(world, id)
                .map(|terminal| (PanelId(panel.clone()), terminal))
        })
        .collect::<HashMap<_, _>>();
    let shown = {
        let kept = world.resource::<Panels>();
        claims(
            &panels,
            |panel| kept.active(panel),
            |terminal| world.get::<TerminalId>(terminal).is_some(),
            |panel| again.get(panel).copied(),
        )
    };
    for (panel, active) in &shown {
        if world.resource::<Panels>().active(panel) != *active {
            world.resource_mut::<Panels>().edit(panel).active =
                *active;
        }
        if active.is_some()
            && world.resource::<Restoring>().0.contains_key(&panel.0)
        {
            world.resource_mut::<Restoring>().0.remove(&panel.0);
        }
    }
    let keep = shown
        .iter()
        .filter_map(|(_, active)| *active)
        .collect::<Vec<_>>();
    let watched = world
        .try_query_filtered::<Entity, With<Watched>>()
        .map(|mut query| query.iter(world).collect::<Vec<_>>())
        .unwrap_or_default();
    for terminal in watched {
        if !keep.contains(&terminal) {
            terminals::unwatch(world, terminal);
        }
    }
    for terminal in &keep {
        terminals::watch(world, *terminal);
    }
    let mut noted = world.resource::<Restoring>().0.clone();
    for (panel, active) in shown {
        if let Some(id) = active
            .and_then(|terminal| world.get::<TerminalId>(terminal))
        {
            noted.insert(panel.0, id.0.clone());
        }
    }
    if world.resource::<Shown>().0 != noted {
        world.resource_mut::<Shown>().0 = noted;
    }
}

/// Shows a terminal a panel opened, and gives it the keys.
fn opened(opened: On<TerminalOpened>, mut commands: Commands) {
    let (request, terminal) =
        (opened.request.clone(), opened.terminal);
    commands.queue(move |world: &mut World| {
        let panel = match &world.resource::<Opening>().0 {
            Some((waited, panel)) if *waited == request => {
                panel.clone()
            }
            _ => return,
        };
        world.resource_mut::<Opening>().0 = None;
        world.trigger(ShowPanel(panel.0.clone()));
        activate(world, &panel, terminal);
    });
}

/// Gives the keys to the handed panel's screen once it is built.
fn hand_keys(world: &mut World) {
    let Some(panel) = world.resource::<Handing>().0.clone() else {
        return;
    };
    let canvas = world.try_query::<(Entity, &Canvas)>().and_then(
        |mut query| {
            query
                .iter(world)
                .find(|(_, canvas)| canvas.0 == panel)
                .map(|(entity, _)| entity)
        },
    );
    if let Some(canvas) = canvas {
        world.resource_mut::<Handing>().0 = None;
        if let Some(mut focus) =
            world.get_resource_mut::<InputFocus>()
        {
            focus.set(canvas, FocusCause::Pressed);
        }
    }
}

/// Opens the chief's own shell sized to `panel`'s screen.
fn open(world: &mut World, panel: &PanelId) {
    let (cols, rows) = world
        .resource::<Panels>()
        .get(panel)
        .and_then(|panel| panel.room)
        .unwrap_or(FIRST_SIZE);
    let request = terminals::open(world, cols, rows);
    world.resource_mut::<Opening>().0 =
        Some((request, panel.clone()));
}

/// Shows `terminal` in `panel`, or where it shows, and gives it the
/// keys.
fn activate(world: &mut World, panel: &PanelId, terminal: Entity) {
    let elsewhere = in_dock(world).into_iter().find(|other| {
        other != panel
            && world.resource::<Panels>().active(other)
                == Some(terminal)
    });
    let panel = match elsewhere {
        Some(other) => {
            world.trigger(ShowPanel(other.0.clone()));
            other
        }
        None => {
            world.resource_mut::<Panels>().edit(panel).active =
                Some(terminal);
            panel.clone()
        }
    };
    world.resource_mut::<Handing>().0 = Some(panel);
}

/// Shows `terminal` in `panel`, without giving it the keys.
pub fn show(world: &mut World, panel: &PanelId, terminal: Entity) {
    world.resource_mut::<Panels>().edit(panel).active =
        Some(terminal);
}

/// The contents of `panel`.
fn contents(panel: &PanelId) -> impl View + use<> {
    let panel = panel.clone();
    with_cx(move |cx| {
        let look = &cx.theme().terminal;
        row((
            column((heading(&panel), body(&panel)))
                .grow(1.0)
                .min_width(px(0.0))
                .fills_height()
                .gap(0.0)
                .fill(look.background),
            side(&panel),
            frame()
                .position(PositionType::Absolute)
                .inset(UiRect::all(px(0.0)))
                .tagged(Edge(panel.clone())),
        ))
        .fills_width()
        .fills_height()
        .gap(0.0)
    })
}

/// The list beside the screen, behind its line, unless hidden.
fn side(panel: &PanelId) -> impl View + use<> {
    let shown = panel.clone();
    let panel = panel.clone();
    keyed(
        derived(move |world: &World| {
            world
                .resource::<Panels>()
                .get(&shown)
                .is_some_and(|shown| shown.list_hidden)
        })
        .when(every_frame()),
        move |hidden| {
            if *hidden {
                frame().boxed()
            } else {
                let panel = panel.clone();
                row((resize::line(&panel), list::side(&panel)))
                    .gap(0.0)
                    .height(percent(100.0))
                    .boxed()
            }
        },
    )
    // `fills_height` would grow into the screen's width in a row.
    .within(row(()).gap(0.0).shrink(0.0).height(percent(100.0)))
}

/// The shown terminal's name and the press that hides the list.
fn heading(panel: &PanelId) -> impl View + use<> {
    let shown = panel.clone();
    let panel = panel.clone();
    keyed(
        derived(move |world: &World| {
            let panels = world.resource::<Panels>();
            let hidden = panels
                .get(&shown)
                .is_some_and(|shown| shown.list_hidden);
            let listed = world.resource::<Listed>();
            let item = panels
                .active(&shown)
                .and_then(|active| listed.find(active).cloned());
            (item, hidden)
        })
        .when(every_frame()),
        move |(item, hidden)| {
            let (item, hidden) = (item.clone(), *hidden);
            let panel = panel.clone();
            with_cx(move |cx| {
                let space = &cx.theme().space;
                let mut parts = Vec::<AnyView>::new();
                match &item {
                    Some(item) => {
                        parts.push(
                            glyph(Glyph::Terminal, ICON)
                                .tone(Tone::Dim)
                                .boxed(),
                        );
                        parts.push(
                            row((list::crumbs(item, 0, true),))
                                .min_width(px(0.0))
                                .overflow(Overflow::clip())
                                .boxed(),
                        );
                        if let Some(last) = &item.last {
                            parts.push(
                                label(list::elided(
                                    last,
                                    PREVIEW_LETTERS,
                                ))
                                .size(cx.theme().text.small)
                                .tone(Tone::Dim)
                                .wrap(false)
                                .boxed(),
                            );
                        }
                        parts.push(frame().grow(1.0).boxed());
                        parts.push(
                            row(hints(item))
                                .gap(space.gap)
                                .min_width(px(0.0))
                                .overflow(Overflow::clip())
                                .boxed(),
                        );
                    }
                    None => {
                        parts.push(frame().grow(1.0).boxed());
                    }
                }
                let list =
                    match (hidden, ThisDevice::can_full(cx.world)) {
                        (false, _) => List::Shown,
                        (true, false) => List::Hidden,
                        (true, true) => List::HiddenWithNew,
                    };
                parts.push(
                    row(actions(&panel, list))
                        .gap(0.0)
                        .shrink(0.0)
                        .boxed(),
                );
                row(parts)
                    .gap(space.gap)
                    .align(AlignItems::Center)
                    .padding(UiRect::new(
                        px(space.section),
                        px(space.gap),
                        px(4.0),
                        px(4.0),
                    ))
            })
            .boxed()
        },
    )
    .within(column(()).gap(0.0))
}

/// What the heading says of `item`: read-only or ended.
fn hints(item: &list::Item) -> Vec<AnyView> {
    let mut hints = Vec::<AnyView>::new();
    if item.commands {
        hints.push(badge("Read-Only", Tone::Accent).boxed());
    }
    if let Some(code) = item.exit {
        hints.push(badge(format!("Exit {code}"), Tone::Dim).boxed());
    }
    hints
}

/// What the list of terminals shows, as far as the heading's presses
/// go.
#[derive(Clone, Copy)]
enum List {
    Shown,
    Hidden,
    /// Hidden, on a device that may start a terminal.
    HiddenWithNew,
}

/// The heading's presses.
fn actions(panel: &PanelId, list: List) -> Vec<AnyView> {
    let hidden = !matches!(list, List::Shown);
    let mut presses = Vec::<AnyView>::new();
    if matches!(list, List::HiddenWithNew) {
        presses.push(press(
            Glyph::Plus,
            "New terminal or pin a bash",
            {
                let panel = panel.clone();
                move |world, node| pick::toggle(world, node, &panel)
            },
        ));
    }
    let words = if hidden {
        "Show the list"
    } else {
        "Hide the list"
    };
    presses.push(press(Glyph::Sidebar, words, {
        let panel = panel.clone();
        move |world, _| {
            let mut panels = world.resource_mut::<Panels>();
            let shown = panels.edit(&panel);
            shown.list_hidden = !shown.list_hidden;
        }
    }));
    presses
}

/// A small press of `which`, named by a tooltip.
fn press(
    which: Glyph,
    words: &'static str,
    act: impl Fn(&mut World, Entity) + Send + Sync + 'static,
) -> AnyView {
    button(glyph(which, ICON).tone(Tone::Dim))
        .padding(UiRect::all(px(4.0)))
        .rules(link_row)
        .on_activate_with(act)
        .tooltip(move || note(words))
        .boxed()
}

/// Small bold words in `tone`.
fn badge(text: impl Into<String>, tone: Tone) -> impl View {
    caption(text.into(), tone)
}

/// What a panel's body holds.
#[derive(Clone, Copy, PartialEq)]
enum Body {
    /// There are no terminals.
    Empty,
    /// The panel shows none of them.
    Unshown,
    Screen,
}

/// The screen, or the words of a panel that shows no terminal.
fn body(panel: &PanelId) -> impl View + use<> {
    let shown = panel.clone();
    let panel = panel.clone();
    keyed(
        derived(move |world: &World| {
            if world.resource::<Listed>().0.is_empty() {
                Body::Empty
            } else if world
                .resource::<Panels>()
                .active(&shown)
                .is_none()
            {
                Body::Unshown
            } else {
                Body::Screen
            }
        })
        .when(every_frame()),
        move |body| {
            let words = match body {
                Body::Empty => Some(
                    "No terminals yet. Press + to open a shell in a \
                     hamlet, or an unbounded one. An agent's \
                     commands show here as they run.",
                ),
                Body::Unshown => Some(
                    "Choose a terminal in the list to show it here, \
                     or press + to open one. Drag one from the list \
                     onto the dock to open it in a panel of its own.",
                ),
                Body::Screen => None,
            };
            if let Some(words) = words {
                with_cx(move |cx| {
                    let section = cx.theme().space.section;
                    column((description(words),))
                        .padding(UiRect::all(px(section * 2.0)))
                        .fills_width()
                })
                .boxed()
            } else {
                frame()
                    .grow(1.0)
                    .fills_width()
                    .min_height(px(0.0))
                    .overflow(Overflow::clip())
                    .tagged(Canvas(panel.clone()))
                    .boxed()
            }
        },
    )
    .within(
        column(())
            .gap(0.0)
            .grow(1.0)
            .fills_width()
            .min_height(px(0.0)),
    )
}

#[cfg(test)]
mod tests {
    use hamlet_core::protocol::client as protocol;
    use serde_json::json;

    use super::*;

    fn view(
        id: &str,
        hamlet: Option<&str>,
        agent: Option<u64>,
        kind: &str,
    ) -> terminals::TerminalView {
        serde_json::from_value(json!({
            "agent": agent,
            "cols": 80, "rows": 24, "cwd": "/", "exit": null,
            "hamlet": hamlet, "id": id, "kind": kind, "name": id,
            "title": ""
        }))
        .unwrap()
    }

    #[test]
    fn a_terminal_shown_from_the_list_or_opened_gets_the_keys_once_its_screen_is_there()
     {
        let mut app = App::new();
        app.add_plugins(bevy::input_focus::InputFocusPlugin)
            .init_resource::<Panels>()
            .init_resource::<Handing>()
            .add_systems(Update, hand_keys);
        let panel = PanelId::first();
        let terminal = app.world_mut().spawn_empty().id();
        activate(app.world_mut(), &panel, terminal);
        app.update();
        assert!(app.world().resource::<Handing>().0.is_some());
        app.world_mut().spawn(Canvas(PanelId("terminal-2".into())));
        let canvas = app.world_mut().spawn(Canvas(panel)).id();
        app.update();
        assert_eq!(
            app.world().resource::<InputFocus>().get(),
            Some(canvas)
        );
        assert!(app.world().resource::<Handing>().0.is_none());
    }

    /// A dock of one area holding the Terminal panels `ids`.
    fn dock(app: &mut App, ids: &[&str]) {
        use hamlet_core::fynix::dock::{DockAreaStyle, DockLeaf};

        app.world_mut().resource_mut::<DockTree>().set_root_leaf(
            DockLeaf::new("low", DockAreaStyle::TabBar).with_windows(
                ids.iter().map(|id| (*id).to_owned()).collect(),
            ),
        );
    }

    #[test]
    fn a_panel_shows_what_it_had_or_is_to_show_again_and_never_takes_one_of_itself()
     {
        let mut app = hamlet_core::testing::panel_app();
        let terminals = |ids: &[&str]| {
            let mut state = hamlet_core::testing::realm::state();
            state.revision = 1;
            state.terminals = ids
                .iter()
                .map(|id| view(id, None, None, "shell"))
                .collect();
            protocol::ServerMessage::State(state)
        };
        hamlet_core::client::receive(
            app.world_mut(),
            terminals(&["t1", "t2", "t3"]),
        );
        app.init_resource::<DockTree>()
            .init_resource::<Panels>()
            .init_resource::<Shown>()
            .init_resource::<Folds>()
            .init_resource::<Pins>()
            .insert_resource(Restoring(BTreeMap::from([
                ("terminal-2".to_owned(), "t2".to_owned()),
                ("terminal-3".to_owned(), "t9".to_owned()),
            ])));
        dock(&mut app, &["terminal", "terminal-2", "terminal-3"]);
        let find = |app: &App, id| terminals::find(app.world(), id);
        let [first, second, third] =
            ["terminal", "terminal-2", "terminal-3"]
                .map(|id| PanelId(id.to_owned()));
        // Both had t1, which the first keeps.
        for panel in [&first, &second] {
            app.world_mut()
                .resource_mut::<Panels>()
                .edit(panel)
                .active = find(&app, "t1");
        }
        keep_watching(app.world_mut());
        let active = |app: &App, panel| {
            app.world().resource::<Panels>().active(panel)
        };
        assert_eq!(active(&app, &first), find(&app, "t1"));
        assert_eq!(active(&app, &second), find(&app, "t2"));
        // The third is to show t9, which is not there.
        assert_eq!(active(&app, &third), None);
        let noted =
            |app: &App| app.world().resource::<Shown>().0.clone();
        let pairs = |pairs: &[(&str, &str)]| {
            pairs
                .iter()
                .map(|(panel, id)| {
                    ((*panel).to_owned(), (*id).to_owned())
                })
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(
            noted(&app),
            pairs(&[
                ("terminal", "t1"),
                ("terminal-2", "t2"),
                ("terminal-3", "t9")
            ])
        );
        // A terminal closed leaves its panel showing none.
        hamlet_core::client::receive(
            app.world_mut(),
            terminals(&["t1", "t3"]),
        );
        keep_watching(app.world_mut());
        assert_eq!(active(&app, &second), None);
        // A panel closed, which no desk holds, is forgotten.
        dock(&mut app, &["terminal", "terminal-2"]);
        forget_closed(app.world_mut());
        keep_watching(app.world_mut());
        assert_eq!(noted(&app), pairs(&[("terminal", "t1")]));
    }

    #[test]
    fn a_tab_shows_only_its_terminal_s_name_cut_short() {
        let item = |name: &str| list::Item {
            terminal: Entity::PLACEHOLDER,
            name: name.into(),
            owner: "chief".into(),
            exit: None,
            commands: false,
            key: None,
            last: Some("cat notes/today.md".into()),
            running: false,
            call: None,
            crumbs: Vec::new(),
        };
        assert_eq!(tab_name(None), "Terminal");
        assert_eq!(tab_name(Some(&item("zsh 3"))), "zsh 3");
        assert_eq!(
            tab_name(Some(&item("a-terminal-with-a-long-name"))),
            "a-terminal-with-a..."
        );
    }
}
