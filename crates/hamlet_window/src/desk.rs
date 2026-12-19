//! Desks: named arrangements of the dock's panels, kept with the
//! view. One is shown at a time, and what is changed in the dock by
//! hand is kept in it.

mod switcher;

use std::collections::HashSet;
use std::mem;

use bevy::app::{App, Update};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_changed;
use bevy::ecs::system::{Res, ResMut};
use bevy::platform::collections::HashMap;
use hamlet_core::fynix::dock::{
    DockAreaStyle, DockLeaf, DockNode, DockRegistry, DockSplit,
    DockTree, NodeId, SplitAxis,
};
use hamlet_core::panels::{DeskCapture, FollowingHub, Starts};
use hamlet_core::remember::RememberAppExt;
use hamlet_core::ui::theme::HamletTheme;
use serde::{Deserialize, Serialize};

pub(crate) use self::switcher::switcher;
use crate::dock;

/// The name of the first desk.
const FIRST: &str = "Main";

/// The most characters a desk's name may have.
const LONGEST_NAME: usize = 40;

pub fn plugin(app: &mut App) {
    app.init_resource::<DeskSettings>()
        .remember_as::<Desks, Desks>(
            "desks",
            Desks::clone,
            |desks, kept| {
                *desks = kept.cleaned();
            },
        )
        .init_resource::<Shown>()
        .add_plugins(switcher::plugin)
        .add_systems(
            Update,
            (
                keep_following
                    .run_if(resource_changed::<FollowingHub>),
                show.run_if(resource_changed::<Desks>),
                tell_following.run_if(resource_changed::<Desks>),
                capture
                    .run_if(resource_changed::<DockTree>)
                    .in_set(DeskCapture),
            )
                .chain(),
        );
}

/// The desk switcher over one desk, for a still drawn without a
/// window: the dock is left as it was laid out.
pub fn still(app: &mut App) {
    app.init_resource::<DeskSettings>()
        .init_resource::<Desks>()
        .init_resource::<Shown>()
        .add_plugins(switcher::plugin);
}

/// The tuning of the desk switcher.
#[derive(Resource, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DeskSettings {
    /// The strength, 0 to 1, of the glow about the shown desk's
    /// underline, and its blur in pixels.
    pub underline_glow: f32,
    pub underline_glow_blur: f32,
    /// How far, in pixels, a desk's tab is dragged before it moves.
    pub drag_start: f32,
}

/// Which way to go round the desks.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Turn {
    Next,
    Previous,
}

/// One node of a dock, with its children named by their place in
/// the list.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub(crate) enum Part {
    Tabs {
        area: String,
        tabs: Vec<String>,
        /// The place of the tab in front.
        front: usize,
        headless: bool,
        /// It stays when its last tab is closed.
        kept: bool,
    },
    Split {
        /// `a` is above `b`. Beside it otherwise.
        stacked: bool,
        /// The share of the split that `a` takes.
        share: f32,
        a: usize,
        b: usize,
    },
}

/// A named arrangement of the dock. The first part of `dock` is its
/// root; a dock of no parts is the one the window starts with.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub(crate) struct Desk {
    pub(crate) name: String,
    pub(crate) dock: Vec<Part>,
    /// The panel id of its Hub that follows the selection; its first
    /// Hub when none is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) following: Option<String>,
}

/// The chief's desks, and the one shown. There is always at least
/// one.
#[derive(
    Resource, Serialize, Deserialize, Clone, PartialEq, Debug,
)]
pub(crate) struct Desks {
    shown: usize,
    list: Vec<Desk>,
}

impl Default for Desks {
    fn default() -> Self {
        Self::first(Vec::new())
    }
}

impl Desks {
    /// One desk, holding `dock`.
    pub(crate) fn first(dock: Vec<Part>) -> Self {
        Self {
            shown: 0,
            list: vec![Desk {
                name: FIRST.into(),
                dock,
                following: None,
            }],
        }
    }

    pub(crate) fn list(&self) -> &[Desk] {
        &self.list
    }

    /// The index of the desk shown.
    pub(crate) fn shown(&self) -> usize {
        self.shown
    }

    /// The panel id of the shown desk's Hub that follows the
    /// selection, if one is chosen.
    pub(crate) fn following(&self) -> Option<&str> {
        self.list.get(self.shown)?.following.as_deref()
    }

    /// Makes the shown desk's Hub `id` the one that follows the
    /// selection.
    pub(crate) fn follow(&mut self, id: &str) {
        if let Some(desk) = self.list.get_mut(self.shown)
            && desk.following.as_deref() != Some(id)
        {
            desk.following = Some(id.to_owned());
        }
    }

    /// Shows the desk at `at`, if there is one.
    pub(crate) fn show(&mut self, at: usize) {
        if at < self.list.len() && at != self.shown {
            self.shown = at;
        }
    }

    /// Shows the next or the previous desk, going round.
    pub(crate) fn cycle(&mut self, turn: Turn) {
        let count = self.list.len();
        let step = match turn {
            Turn::Next => 1,
            Turn::Previous => count - 1,
        };
        self.show((self.shown + step) % count);
    }

    /// Adds a desk with the first free numbered name, from "Desk 1",
    /// and the dock the window starts with, and shows it.
    pub(crate) fn add(&mut self) {
        let name = (1..)
            .map(|n| format!("Desk {n}"))
            .find(|name| !self.is_taken(name, None))
            .unwrap_or_default();
        self.shown = self.list.len();
        self.list.push(Desk {
            name,
            dock: Vec::new(),
            following: None,
        });
    }

    /// Adds a copy of the desk at `at` after it, numbered, and shows
    /// it.
    pub(crate) fn duplicate(&mut self, at: usize) {
        let Some(desk) = self.list.get(at).cloned() else {
            return;
        };
        let name = self.free_name(&desk.name);
        self.list.insert(at + 1, Desk { name, ..desk });
        self.shown = at + 1;
    }

    /// Moves the desk at `from` to `to`, the shown one still shown.
    pub(crate) fn move_to(&mut self, from: usize, to: usize) {
        let count = self.list.len();
        if from >= count || to >= count || from == to {
            return;
        }
        let shown = self.shown;
        let desk = self.list.remove(from);
        self.list.insert(to, desk);
        self.shown = match shown {
            _ if shown == from => to,
            _ if from < shown && shown <= to => shown - 1,
            _ if to <= shown && shown < from => shown + 1,
            _ => shown,
        };
    }

    /// Names the desk at `at` `name`, trimmed, unless that is empty,
    /// too long or another's.
    pub(crate) fn rename(&mut self, at: usize, name: &str) {
        let name = name.trim();
        let fits = !name.is_empty()
            && name.chars().count() <= LONGEST_NAME
            && !self.is_taken(name, Some(at));
        if let Some(desk) = self.list.get_mut(at)
            && fits
        {
            desk.name = name.to_owned();
        }
    }

    /// Closes the desk at `at`, unless it is the last one.
    pub(crate) fn close(&mut self, at: usize) {
        if self.list.len() < 2 || at >= self.list.len() {
            return;
        }
        self.list.remove(at);
        if self.shown > at || self.shown == self.list.len() {
            self.shown -= 1;
        }
    }

    /// `name`, trimmed and numbered when another desk has it.
    fn free_name(&self, name: &str) -> String {
        let name = name
            .trim()
            .chars()
            .take(LONGEST_NAME - 3)
            .collect::<String>();
        (1..)
            .map(|n| match n {
                1 => name.clone(),
                n => format!("{name} {n}"),
            })
            .find(|name| {
                !name.is_empty() && !self.is_taken(name, None)
            })
            .unwrap_or_default()
    }

    /// Whether a desk other than the one at `besides` is called
    /// `name`.
    fn is_taken(&self, name: &str, besides: Option<usize>) -> bool {
        self.list.iter().enumerate().any(|(at, desk)| {
            Some(at) != besides
                && desk.name.eq_ignore_ascii_case(name)
        })
    }

    /// These, with at least one desk, one of them shown, and every
    /// one named. A desk that names a panel the window no longer has
    /// starts again from the dock the window starts with.
    pub(crate) fn cleaned(mut self) -> Self {
        if self.list.is_empty() {
            return Self::default();
        }
        self.shown = self.shown.min(self.list.len() - 1);
        for (at, desk) in self.list.iter_mut().enumerate() {
            if desk.name.trim().is_empty() {
                desk.name = format!("Desk {}", at + 1);
            }
            let tabs = desk.dock.iter().flat_map(|part| match part {
                Part::Tabs { tabs, .. } => tabs.clone(),
                Part::Split { .. } => Vec::new(),
            });
            if dock::is_stale(tabs) {
                desk.dock = Vec::new();
            }
        }
        self
    }
}

/// What the dock was last given, to tell a change made by hand from
/// one made here.
#[derive(Resource, Default)]
pub(crate) struct Shown {
    desk: Option<usize>,
    /// The desk's dock as it was laid out.
    saved: Vec<Part>,
    /// The dock as the tree had it then, without the panels it does
    /// not know.
    drawn: Vec<Part>,
}

/// Lays the shown desk out in the dock when another is shown: the
/// dock the window starts with when it lays out nothing.
pub(crate) fn show(
    mut desks: ResMut<Desks>,
    registry: Res<DockRegistry<HamletTheme>>,
    starts: Option<Res<Starts>>,
    mut tree: ResMut<DockTree>,
    mut shown: ResMut<Shown>,
) {
    let at = desks.shown;
    let Some(desk) = desks.list.get(at) else {
        return;
    };
    if shown.desk == Some(at) && shown.saved == desk.dock {
        return;
    }
    let known = |id: &str| registry.get(id).is_some();
    if !lay_out(&mut tree, &desk.dock, &known) {
        let starts = starts.map(|starts| starts.clone());
        dock::designed(&mut tree, &starts.unwrap_or_default());
        desks.list[at].dock = noted(&tree);
    }
    *shown = Shown {
        desk: Some(at),
        saved: desks.list[at].dock.clone(),
        drawn: noted(&tree),
    };
}

/// Keeps in the shown desk the Hub that started to follow.
fn keep_following(
    following: Res<FollowingHub>,
    mut desks: ResMut<Desks>,
) {
    if let Some(id) = &following.0
        && desks.following() != Some(id.as_str())
    {
        desks.follow(id);
    }
}

/// Tells the Hubs which of them the shown desk has follow.
fn tell_following(
    desks: Res<Desks>,
    mut following: ResMut<FollowingHub>,
) {
    let now = desks.following().map(str::to_owned);
    if following.0 != now {
        following.0 = now;
    }
}

/// Stores in the shown desk what was changed in the dock by hand.
pub(crate) fn capture(
    tree: Res<DockTree>,
    mut shown: ResMut<Shown>,
    mut desks: ResMut<Desks>,
) {
    let now = noted(&tree);
    if shown.drawn == now {
        return;
    }
    let Some(at) = shown.desk else {
        return;
    };
    shown.drawn.clone_from(&now);
    shown.saved.clone_from(&now);
    if let Some(desk) = desks.list.get_mut(at) {
        desk.dock = now;
    }
}

/// Writes the node `id` and all under it to `parts`, and returns its
/// place there.
fn note(
    tree: &DockTree,
    id: NodeId,
    parts: &mut Vec<Part>,
) -> Option<usize> {
    let at = parts.len();
    match tree.get(id)? {
        DockNode::Leaf(leaf) => {
            let front = leaf
                .active
                .and_then(|tab| leaf.tab_index(tab))
                .unwrap_or_default();
            parts.push(Part::Tabs {
                area: leaf.area_id.clone(),
                tabs: leaf
                    .tabs()
                    .map(|(window, _)| window.to_string())
                    .collect(),
                front,
                headless: leaf.style == DockAreaStyle::Headless,
                kept: leaf.is_persistent(),
            });
        }
        DockNode::Split(split) => {
            let (stacked, share) =
                (split.axis == SplitAxis::Vertical, split.fraction);
            let (first, second) = (split.a, split.b);
            // Held open until its children have their places.
            parts.push(Part::Split {
                stacked,
                share,
                a: 0,
                b: 0,
            });
            let a = note(tree, first, parts)?;
            let b = note(tree, second, parts)?;
            parts[at] = Part::Split {
                stacked,
                share,
                a,
                b,
            };
        }
    }
    Some(at)
}

/// The dock `tree` holds, as parts.
pub(crate) fn noted(tree: &DockTree) -> Vec<Part> {
    let mut parts = Vec::new();
    match tree.root.and_then(|root| note(tree, root, &mut parts)) {
        Some(_) => parts,
        None => Vec::new(),
    }
}

/// Lays `parts` out in `tree`, leaving out the panels not `known`.
/// An area keeps its id while it holds a panel it held, a panel its
/// tab's id, and a split its id while it splits the same two, so
/// their views are kept. Whether `parts` laid anything out; the tree
/// is left empty when not.
pub(crate) fn lay_out(
    tree: &mut DockTree,
    parts: &[Part],
    known: &impl Fn(&str) -> bool,
) -> bool {
    let old = mem::take(&mut tree.nodes);
    tree.root = None;
    let mut laying = Laying {
        tree,
        known,
        old: &old,
        kept: HashSet::new(),
    };
    let root = laying.build(parts, 0, 0);
    tree.root = root;
    root.is_some()
}

/// Parts being laid out in `tree`, with the panels `known`, the
/// nodes the tree had before and those of them kept.
struct Laying<'a, F> {
    tree: &'a mut DockTree,
    known: &'a F,
    old: &'a HashMap<NodeId, DockNode>,
    kept: HashSet<NodeId>,
}

impl<F: Fn(&str) -> bool> Laying<'_, F> {
    /// Builds the part at `at`. A tab whose panel is not known is
    /// left out, a tab bar left empty is dropped, and a split that
    /// loses a side becomes its other side. `depth` stops a list that
    /// names itself.
    fn build(
        &mut self,
        parts: &[Part],
        at: usize,
        depth: usize,
    ) -> Option<NodeId> {
        if depth > parts.len() {
            return None;
        }
        match parts.get(at)? {
            Part::Tabs {
                area,
                tabs,
                front,
                headless,
                kept,
            } => {
                let front =
                    tabs.get(*front).filter(|tab| (self.known)(tab));
                let open = tabs
                    .iter()
                    .filter(|tab| (self.known)(tab))
                    .cloned()
                    .collect::<Vec<_>>();
                if open.is_empty() && !kept {
                    return None;
                }
                let shown = front
                    .and_then(|tab| {
                        open.iter().position(|t| t == tab)
                    })
                    .unwrap_or_default();
                let style = if *headless {
                    DockAreaStyle::Headless
                } else {
                    DockAreaStyle::TabBar
                };
                let mut leaf = DockLeaf::new(area.clone(), style)
                    .with_windows(open);
                if *kept {
                    leaf = leaf.persistent();
                }
                // The first area not yet kept that held one of these
                // panels.
                let was = self
                    .old
                    .iter()
                    .filter(|(id, _)| !self.kept.contains(id))
                    .filter_map(|(id, node)| {
                        Some((*id, node.as_leaf()?))
                    })
                    .filter(|(_, old)| {
                        leaf.windows
                            .iter()
                            .any(|tab| old.has_window(&tab.window_id))
                    })
                    .min_by_key(|(id, _)| id.0);
                if let Some((_, old)) = was {
                    let mut left = old.windows.clone();
                    for tab in &mut leaf.windows {
                        let held = left.iter().position(|old| {
                            old.window_id == tab.window_id
                        });
                        if let Some(at) = held {
                            tab.id = left.remove(at).id;
                        }
                    }
                }
                let id = self.place(
                    DockNode::Leaf(leaf),
                    was.map(|(id, _)| id),
                );
                if let Some(DockNode::Leaf(leaf)) =
                    self.tree.get_mut(id)
                {
                    leaf.active =
                        leaf.windows.get(shown).map(|tab| tab.id);
                }
                Some(id)
            }
            Part::Split {
                stacked,
                share,
                a,
                b,
            } => {
                let first = self.build(parts, *a, depth + 1);
                let second = self.build(parts, *b, depth + 1);
                let (Some(a), Some(b)) = (first, second) else {
                    return first.or(second);
                };
                let axis = if *stacked {
                    SplitAxis::Vertical
                } else {
                    SplitAxis::Horizontal
                };
                let was = self
                    .old
                    .iter()
                    .find(|(_, node)| {
                        node.as_split().is_some_and(|split| {
                            (split.axis, split.a, split.b)
                                == (axis, a, b)
                        })
                    })
                    .map(|(id, _)| *id);
                let id = self.place(
                    DockNode::Split(DockSplit {
                        axis,
                        fraction: 0.5,
                        a,
                        b,
                    }),
                    was,
                );
                self.tree.set_fraction(id, *share);
                Some(id)
            }
        }
    }

    /// Puts `node` in the tree, under the id `was` had when given
    /// one.
    fn place(
        &mut self,
        node: DockNode,
        was: Option<NodeId>,
    ) -> NodeId {
        let made = self.tree.insert(node);
        let Some(was) = was else {
            return made;
        };
        if let Some(node) = self.tree.nodes.remove(&made) {
            self.tree.nodes.insert(was, node);
        }
        self.kept.insert(was);
        was
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dock() -> DockTree {
        use hamlet_core::panels::Start;

        let mut tree = DockTree::new();
        let starts = Starts(vec![
            ("world".into(), Start::Centre),
            ("hub".into(), Start::Right),
        ]);
        dock::designed(&mut tree, &starts);
        let side = tree.find_leaf_with_window("hub").unwrap();
        let hub = tree.active(side).unwrap();
        tree.add_tab(side, "settings");
        tree.set_active(side, hub);
        tree
    }

    #[test]
    fn a_dock_comes_back_as_it_was_noted_and_keeps_its_tabs() {
        let parts = noted(&dock());
        let mut tree = dock();
        let hub = tree.find_leaf_with_window("hub").unwrap();
        let tabs = tree.leaf(hub).unwrap().windows.clone();
        assert!(lay_out(&mut tree, &parts, &|_| true));
        assert_eq!(noted(&tree), parts);
        // The same area and tabs, so their views are kept.
        assert_eq!(tree.leaf(hub).unwrap().windows, tabs);
        let leaf = tree.leaf(hub).unwrap();
        assert_eq!(
            leaf.tab_index(tree.active(hub).unwrap()),
            Some(0)
        );
    }

    #[test]
    fn a_panel_that_is_gone_is_left_out() {
        let parts = noted(&dock());
        let mut tree = DockTree::new();
        assert!(lay_out(&mut tree, &parts, &|id| {
            id != "needs" && id != "hub"
        }));
        assert!(tree.find_leaf_with_window("needs").is_none());
        let side = tree.find_leaf_with_window("settings").unwrap();
        assert_eq!(tree.leaf(side).unwrap().tabs().count(), 1);
        assert!(tree.find_leaf_with_window("world").is_some());
        assert!(!lay_out(&mut tree, &parts, &|_| false));
    }

    #[test]
    fn a_list_that_names_itself_lays_out_nothing() {
        let parts = vec![Part::Split {
            stacked: false,
            share: 0.5,
            a: 0,
            b: 0,
        }];
        assert!(!lay_out(&mut DockTree::new(), &parts, &|_| true));
    }

    #[test]
    fn the_shown_desk_stays_shown_as_desks_move_and_close() {
        let mut desks = Desks::default();
        desks.add();
        desks.add();
        desks.show(1);
        desks.move_to(0, 2);
        assert_eq!(desks.list()[desks.shown()].name, "Desk 1");
        desks.close(2);
        assert_eq!(desks.list()[desks.shown()].name, "Desk 1");
        desks.close(desks.shown());
        assert_eq!(desks.list().len(), 1);
        desks.close(0);
        assert_eq!(desks.list().len(), 1);
    }
}
