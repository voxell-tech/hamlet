//! The hamlets and their agents as rows of the Hub's lists.

use bevy::ecs::entity::Entity;
use bevy::ecs::name::Name;
use bevy::ecs::query::Has;
use bevy::ecs::world::World;
use bevy::ui::{AlignItems, px};
use hamlet_core::client::realm::{
    Account, HamletId, Identity, Kind, Lead, Left, LivesIn,
    MergedInto, OwnModel, Parent, Treasury,
};
use hamlet_core::fynix::ScopedExt;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, button, column, row,
};
use hamlet_core::protocol::client::{AgentId, AgentKind};
use hamlet_core::roll::Roll;
use hamlet_core::ui::styles::{
    ICON, card_button, card_name, status_icon,
};
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::effects::Variant;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::{AnyView, View, with_cx};
use hamlet_society::pick::Thing;
use hamlet_society::standing::{Standing, need_you};

use crate::naming::Naming;
use crate::profile_tag::ProfileTag;
use crate::world_menu;

/// A check that fires when the agents, hamlets or waits changed.
pub(crate) fn stale()
-> impl FnMut(&World) -> bool + Send + Sync + 'static {
    let mut seen = None::<(Option<Roll>, Option<Entity>)>;
    move |world: &World| {
        let roll = world.get_resource::<Roll>().copied();
        let naming = world.get_resource::<Naming>().and_then(|n| n.0);
        let now = (roll, naming);
        let same = seen == Some(now);
        seen = Some(now);
        !same
    }
}

/// A hamlet in the overview.
#[derive(Clone, PartialEq)]
pub(super) struct HamletRow {
    pub hamlet: Entity,
    /// The id commands name it by.
    pub id: String,
    pub title: String,
    pub account: String,
    /// What its budget's meter shows, when it has a budget.
    pub spent: Option<Meter>,
}

/// What a hamlet's budget meter shows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Meter {
    /// How much of its cap is spent, from 0 to 1.
    Share(f32),
    /// It may spend without a limit.
    Unlimited,
}

/// The state of a hamlet in a word.
pub fn standing(
    living: usize,
    working: usize,
    waiting: usize,
) -> (Glyph, String, StatusKind) {
    let count = match living {
        1 => "1 agent".to_string(),
        n => format!("{n} agents"),
    };
    let (state, words) = match (waiting, working) {
        (0, 0) => (Standing::Rests, format!("{count}, all at rest")),
        (0, n) => (Standing::Works, format!("{count}, {n} at work")),
        (w, _) => {
            let words = format!("{count}, {w} {}", need_you(w));
            (Standing::Waits, words)
        }
    };
    (state.glyph(), words, state.kind())
}

/// Someone of a hamlet, living or gone: an agent, or a worker.
#[derive(Clone, PartialEq)]
pub(super) struct AgentRow {
    pub agent: Entity,
    pub id: AgentId,
    /// What it is shown by.
    pub name: String,
    /// The profile of the city it is of.
    pub tag: Option<ProfileTag>,
    pub lead: bool,
    pub worker: bool,
    /// What its row says under its name, or the way it left.
    pub under: String,
    pub standing: Standing,
    pub gone: bool,
    /// Its own model and what it spent, where it has either.
    pub account: String,
    /// How many parents are above it in its hamlet's tree.
    pub depth: usize,
}

type Told<'a> = (
    Entity,
    &'a LivesIn,
    Option<&'a OwnModel>,
    Option<&'a Account>,
    Option<&'a MergedInto>,
    (Has<Lead>, Has<Left>),
    &'a Identity,
    Option<&'a Parent>,
    &'a Kind,
);

/// `rows` in tree order, the living before the gone.
fn in_tree(
    rows: Vec<AgentRow>,
    parents: &[(AgentId, Option<AgentId>)],
    ids: &[(Entity, AgentId)],
) -> Vec<AgentRow> {
    let id_of = |row: &AgentRow| {
        ids.iter()
            .find(|(entity, _)| *entity == row.agent)
            .map(|(_, id)| *id)
    };
    let parent_of = |id: AgentId| {
        parents
            .iter()
            .find(|(of, _)| *of == id)
            .and_then(|(_, parent)| *parent)
    };
    let here =
        |id: AgentId| rows.iter().any(|row| id_of(row) == Some(id));
    let mut ordered = Vec::new();
    let mut pending = rows
        .iter()
        .filter(|row| {
            id_of(row)
                .and_then(parent_of)
                .is_none_or(|parent| !here(parent))
        })
        .cloned()
        .map(|row| (row, 0))
        .collect::<Vec<_>>();
    pending.reverse();
    while let Some((mut row, depth)) = pending.pop() {
        let id = id_of(&row);
        row.depth = depth;
        ordered.push(row);
        let mut below = rows
            .iter()
            .filter(|other| {
                id.is_some()
                    && id_of(other).and_then(parent_of) == id
                    && !ordered
                        .iter()
                        .any(|done| done.agent == other.agent)
            })
            .cloned()
            .map(|row| (row, depth + 1))
            .collect::<Vec<_>>();
        below.reverse();
        pending.extend(below);
    }
    // Whatever no parent reaches goes last.
    for row in rows {
        if !ordered.iter().any(|done| done.agent == row.agent) {
            ordered.push(row);
        }
    }
    ordered
}

/// Everyone of `hamlet`, or of every hamlet.
pub(super) fn agent_rows(
    world: &World,
    hamlet: Option<Entity>,
) -> Vec<AgentRow> {
    let Some(mut agents) = world.try_query::<Told>() else {
        return Vec::new();
    };
    let named = |agent: Entity| {
        hamlet_core::client::realm::shown_of(world, agent)
    };
    let mut ids = Vec::new();
    let mut parents = Vec::new();
    let mut rows = agents
        .iter(world)
        .filter(|told| hamlet.is_none_or(|h| told.1.0 == h))
        .map(
            |(
                agent,
                _,
                own,
                account,
                into,
                (lead, gone),
                id,
                parent,
                kind,
            )| {
                ids.push((agent, id.0));
                parents.push((id.0, parent.map(|parent| parent.0)));
                let under = match (gone, into) {
                    (true, Some(host)) => {
                        format!("Merged into {}", named(host.0))
                    }
                    (true, None) => "Removed".to_string(),
                    _ => crate::hub::under_name(world, agent).0,
                };
                // The hamlet's model and nothing spent go unsaid.
                let account = account
                    .map(|account| {
                        let model = own.map(|_| {
                            hamlet_settings::models::model_name(
                                &account.model,
                            )
                        });
                        let spent = (account.spent.micros > 0)
                            .then_some(account.cost.as_str());
                        model
                            .into_iter()
                            .chain(spent)
                            .collect::<Vec<_>>()
                            .join(" · ")
                    })
                    .unwrap_or_default();
                AgentRow {
                    agent,
                    id: id.0,
                    name: named(agent),
                    tag: ProfileTag::of(world, agent),
                    lead,
                    worker: kind.0 == AgentKind::Worker,
                    under,
                    standing: Standing::of(world, agent),
                    gone,
                    account,
                    depth: 0,
                }
            },
        )
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| (row.gone, !row.lead, row.worker, row.id));
    let (gone, living) = rows.into_iter().partition(|row| row.gone);
    let mut rows = in_tree(living, &parents, &ids);
    rows.extend(in_tree(gone, &parents, &ids));
    rows
}

pub(super) fn hamlet_rows(world: &World) -> Vec<HamletRow> {
    let Some(mut hamlets) = world.try_query::<(
        Entity,
        &HamletId,
        &Name,
        Option<&Treasury>,
    )>() else {
        return Vec::new();
    };
    let mut rows = hamlets
        .iter(world)
        .map(|(hamlet, id, name, treasury)| HamletRow {
            hamlet,
            id: id.0.clone(),
            title: name.as_str().to_string(),
            account: treasury
                .map(|t| t.0.summary.clone())
                .unwrap_or_default(),
            spent: treasury.map(|t| {
                match t.0.caps.micros.filter(|cap| *cap > 0) {
                    Some(cap) => Meter::Share(
                        (t.0.spent.micros as f32 / cap as f32)
                            .clamp(0.0, 1.0),
                    ),
                    None => Meter::Unlimited,
                }
            }),
        })
        .collect::<Vec<_>>();
    rows.sort_by_key(|row| row.title.to_lowercase());
    rows
}

/// A pressable row: a title and status over `lines`.
pub(super) fn pressable(
    thing: Thing,
    title: String,
    beside: (Glyph, String, StatusKind),
    lines: Vec<AnyView>,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> impl View {
    with_cx(move |cx| {
        let gap = cx.theme().space.gap;
        button(
            row((
                column((
                    row((
                        card_name(title, Tone::Body),
                        status_icon(beside.0, beside.1, beside.2),
                    ))
                    .gap(gap)
                    .align(AlignItems::Center),
                    column(lines).gap(0.0),
                ))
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
        .tagged(world_menu::Asks(thing))
        .on_activate(act)
    })
}
