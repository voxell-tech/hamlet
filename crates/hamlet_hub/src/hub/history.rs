//! A profile's history as the Hubs read it: the graph of its commits
//! on a profile's page and on a page of its own, and their diffs.

mod graph;
mod lanes;
mod page;

use std::collections::{HashMap, HashSet};

use bevy::app::{App, Update};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::observer::On;
use bevy::ecs::query::{Changed, With};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Query, ResMut};
use bevy::ecs::world::World;
use bevy::ui::ComputedNode;
use hamlet_core::client::messages::{
    JobFinished, Reconnected, Response,
};
use hamlet_core::client::outbox::{Outbox, RequestId};
use hamlet_core::client::realm::{OfProfile, Profile};
use hamlet_core::protocol::client as protocol;

use self::lanes::Owner;
pub(super) use self::page::{
    Branch, ahead_of, branch_section, file_note, page, section,
    standing_chip,
};
use super::{Hub, Showing};

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Histories>()
        .add_observer(response)
        .add_observer(on_job)
        .add_observer(reconnected)
        .add_systems(
            Update,
            (moved, measure, keep_histories).chain(),
        );
}

/// Each profile's history and the diffs the Hubs asked for.
#[derive(Resource, Default)]
pub(super) struct Histories {
    histories: HashMap<protocol::ProfileId, Read<protocol::History>>,
    diffs: HashMap<
        (protocol::ProfileId, protocol::DiffOf),
        Read<protocol::Diff>,
    >,
    pending: HashMap<RequestId, Asked>,
    /// The profiles whose history may have moved since it was read.
    stale: HashSet<protocol::ProfileId>,
}

impl Histories {
    pub(super) fn history(
        &self,
        profile: protocol::ProfileId,
    ) -> Option<&Read<protocol::History>> {
        self.histories.get(&profile)
    }

    pub(super) fn diff(
        &self,
        profile: protocol::ProfileId,
        of: &protocol::DiffOf,
    ) -> Option<&Read<protocol::Diff>> {
        self.diffs.get(&(profile, of.clone()))
    }

    fn is_asking(&self, asked: &Asked) -> bool {
        self.pending.values().any(|pending| pending == asked)
    }
}

/// A read of the server's, while it is on its way and once it came.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Read<T> {
    Waiting,
    Got(T),
    Failed(String),
}

#[derive(Clone, PartialEq, Eq)]
enum Asked {
    History(protocol::ProfileId),
    Diff(protocol::ProfileId, protocol::DiffOf),
}

/// What kind of author a commit has, as the filters group them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Author {
    Chief,
    Agent,
    Hand,
    Dream,
    Realm,
}

/// Which commits the History section of a profile's page lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Quick {
    #[default]
    All,
    Versions,
    Ahead,
}

/// How a Hub's History shows: its filters, the commit or branch whose
/// diff is open, and whether the page is wide enough to show the diff
/// beside the graph.
#[derive(Component, Clone, PartialEq, Default, Debug)]
pub(super) struct HistoryView {
    pub quick: Quick,
    pub hidden_authors: Vec<Author>,
    pub hidden_lines: Vec<Owner>,
    pub versions_only: bool,
    /// Part of a path that a commit's changes must include.
    pub file: String,
    pub picked: Option<protocol::DiffOf>,
    pub wide: bool,
}

/// The node of a Hub's History page that its width is read from.
#[derive(Component, Clone, Copy)]
struct Measured(Entity);

/// The width a History page needs to show the diff beside the graph.
const WIDE: f32 = 860.0;

/// The profile whose history `hub` shows, on its page or on the
/// History page.
pub(super) fn profile_shown(
    world: &World,
    hub: Entity,
) -> Option<Entity> {
    match super::showing(world, hub)? {
        Showing::Profile(profile) | Showing::History(profile) => {
            Some(profile)
        }
        _ => None,
    }
}

fn wire_id(
    world: &World,
    profile: Entity,
) -> Option<protocol::ProfileId> {
    world.get::<Profile>(profile).map(|profile| profile.0.id)
}

/// Opens the History page of `profile` in `hub`, its diff of `picked`
/// open and its file filter `file`.
pub(super) fn open(
    world: &mut World,
    hub: Entity,
    profile: Entity,
    picked: Option<protocol::DiffOf>,
    file: Option<String>,
) {
    super::show(world, hub, Showing::History(profile));
    let mut view =
        world.get::<HistoryView>(hub).cloned().unwrap_or_default();
    view.picked = picked;
    if let Some(file) = file {
        view.file = file;
    }
    world.entity_mut(hub).insert(view);
}

/// Changes `hub`'s History view by `change`.
pub(super) fn change_view(
    world: &mut World,
    hub: Entity,
    change: impl FnOnce(&mut HistoryView),
) {
    let mut view =
        world.get::<HistoryView>(hub).cloned().unwrap_or_default();
    change(&mut view);
    if world.get::<HistoryView>(hub) != Some(&view) {
        world.entity_mut(hub).insert(view);
    }
}

/// Marks the history of each profile whose state moved.
fn moved(
    profiles: Query<&Profile, Changed<Profile>>,
    mut histories: ResMut<Histories>,
) {
    for profile in &profiles {
        if histories.histories.contains_key(&profile.0.id) {
            histories.stale.insert(profile.0.id);
        }
    }
}

/// Marks every history read when an agent's turn ends, as it may have
/// committed.
fn on_job(_: On<JobFinished>, mut histories: ResMut<Histories>) {
    let read =
        histories.histories.keys().copied().collect::<Vec<_>>();
    histories.stale.extend(read);
}

/// Asks again for what a lost connection left unanswered, and reads
/// every history again, as it may have moved meanwhile.
fn reconnected(_: On<Reconnected>, mut histories: ResMut<Histories>) {
    histories.pending.clear();
    histories
        .diffs
        .retain(|_, read| !matches!(read, Read::Waiting));
    let read =
        histories.histories.keys().copied().collect::<Vec<_>>();
    histories.stale.extend(read);
}

/// Notes whether each History page is wide enough for the diff
/// beside its graph.
fn measure(
    pages: Query<(&Measured, &ComputedNode)>,
    mut views: Query<&mut HistoryView, With<Hub>>,
) {
    for (measured, node) in &pages {
        let width = node.size().x * node.inverse_scale_factor();
        if width <= 0.0 {
            continue;
        }
        if let Ok(mut view) = views.get_mut(measured.0) {
            let wide = width >= WIDE;
            if view.wide != wide {
                view.wide = wide;
            }
        }
    }
}

/// Reads the history each Hub shows, and the diff it has open, when
/// it is not read or has moved.
fn keep_histories(world: &mut World) {
    let hubs = world
        .query_filtered::<Entity, With<Hub>>()
        .iter(world)
        .collect::<Vec<_>>();
    for hub in hubs {
        // A profile's page, else the profile of the agent its chat is
        // with, whose sheet shows its branch.
        let id = match profile_shown(world, hub) {
            Some(profile) => wire_id(world, profile),
            None => world
                .get::<OfProfile>(crate::convo::agent_of(world, hub))
                .map(|of| of.0),
        };
        let Some(id) = id else {
            continue;
        };
        if world.get::<HistoryView>(hub).is_none() {
            world.entity_mut(hub).insert(HistoryView::default());
        }
        let histories = world.resource::<Histories>();
        let wanted = !histories.histories.contains_key(&id)
            || histories.stale.contains(&id);
        if wanted && !histories.is_asking(&Asked::History(id)) {
            ask_history(world, id);
        }
        let picked = world
            .get::<HistoryView>(hub)
            .and_then(|view| view.picked.clone());
        if let Some(of) = picked {
            let histories = world.resource::<Histories>();
            let asked = Asked::Diff(id, of.clone());
            if !histories.diffs.contains_key(&(id, of.clone()))
                && !histories.is_asking(&asked)
            {
                ask_diff(world, id, of);
            }
        }
    }
}

fn ask_history(world: &mut World, profile: protocol::ProfileId) {
    let id = world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Read(protocol::Read::History {
            profile,
            id,
        })
    });
    let mut histories = world.resource_mut::<Histories>();
    histories.stale.remove(&profile);
    histories.histories.entry(profile).or_insert(Read::Waiting);
    histories.pending.insert(id, Asked::History(profile));
}

fn ask_diff(
    world: &mut World,
    profile: protocol::ProfileId,
    of: protocol::DiffOf,
) {
    let wire = of.clone();
    let id = world.resource_mut::<Outbox>().send(|id| {
        protocol::ClientMessage::Read(protocol::Read::Diff {
            profile,
            of: wire,
            id,
        })
    });
    let mut histories = world.resource_mut::<Histories>();
    histories.diffs.insert((profile, of.clone()), Read::Waiting);
    histories.pending.insert(id, Asked::Diff(profile, of));
}

fn response(reply: On<Response>, mut histories: ResMut<Histories>) {
    let Some(asked) = histories.pending.remove(&reply.to) else {
        return;
    };
    let failed = reply.message.rejection().map(String::from);
    match (asked, &reply.message) {
        (
            Asked::History(profile),
            protocol::ServerMessage::Read(
                protocol::ReadResult::History { history, .. },
            ),
        ) => {
            // A branch's diff moves with its history.
            histories.diffs.retain(|(of, diff), _| {
                *of != profile
                    || matches!(diff, protocol::DiffOf::Commit(_))
            });
            histories
                .histories
                .insert(profile, Read::Got(history.clone()));
        }
        (
            Asked::Diff(profile, of),
            protocol::ServerMessage::Read(
                protocol::ReadResult::Diff { diff, .. },
            ),
        ) => {
            histories
                .diffs
                .insert((profile, of), Read::Got(diff.clone()));
        }
        (Asked::History(profile), _) => {
            let why = failed.unwrap_or_default();
            histories.histories.insert(profile, Read::Failed(why));
        }
        (Asked::Diff(profile, of), _) => {
            let why = failed.unwrap_or_default();
            histories.diffs.insert((profile, of), Read::Failed(why));
        }
    }
}

/// The kind of author `by` is, the Hand being `hand`.
pub(super) fn author_of(
    by: &protocol::CommitBy,
    hand: Option<protocol::AgentId>,
) -> Author {
    match by {
        protocol::CommitBy::Chief { .. } => Author::Chief,
        protocol::CommitBy::Agent { agent }
            if Some(*agent) == hand =>
        {
            Author::Hand
        }
        protocol::CommitBy::Agent { .. } => Author::Agent,
        protocol::CommitBy::Dream => Author::Dream,
        protocol::CommitBy::Realm => Author::Realm,
    }
}
