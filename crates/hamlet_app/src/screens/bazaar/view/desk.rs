//! The seller's desk, in place of a stall's page: the chief's
//! listings, a new listing, and one listing's page with its versions.
//! Below [`NARROW`] the pages stack what they lay side by side.

mod actions;
mod description;
mod details;
mod files;
mod form;
mod items;
mod list;
mod listing;
mod look;
mod new_listing;
mod tag_field;
mod tags;

use std::collections::BTreeMap;

use bevy::app::{App, Update};
use bevy::ecs::change_detection::DetectChangesMut;
use bevy::ecs::component::Component;
use bevy::ecs::query::With;
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Query, ResMut};
use bevy::ecs::world::World;
use bevy::ui::ComputedNode;
use bevy_fynix::views::BehaviorExt;
use bevy_fynix::{ViewExt, keyed, resource};
use hamlet_ui::AnyView;
use hamlet_ui::styles::filling;

pub(crate) use self::form::Form;
use crate::bazaar::covers::Pick;
use crate::bazaar::market::drafts::{self, Which};
use crate::bazaar::market::lot::{Kind, Release, Sold, Stage};
use crate::bazaar::market::sell::Step;
use crate::bazaar::market::versions::{before, newest_first};
use crate::bazaar::market::{
    Market, Selling, ask_account, ask_rules, ask_tools,
};

/// The width, in the interface's pixels, below which the desk stacks
/// what it lays side by side.
const NARROW: f32 = 560.0;

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Desk>()
        .init_resource::<Room>()
        .add_systems(
            Update,
            (
                measure,
                follow,
                tag_field::typing,
                new_listing::searching,
            ),
        );
}

/// What the chief is doing at the seller's desk.
#[derive(Resource, Clone, PartialEq, Debug, Default)]
pub(crate) struct Desk {
    /// The desk's page open in place of the stall's, if one is.
    pub page: Option<Page>,
    pub new: Choosing,
    /// The version chosen on a listing's page; its newest when
    /// `None`.
    pub version: Option<String>,
    /// The details of the draft chosen, as they are typed.
    pub form: Option<Form>,
    /// The files opened or shut against how they start, by listing,
    /// version and path.
    pub flipped: Vec<(String, String, String)>,
    /// A sale started here, to be followed to its listing.
    pub selling: bool,
    /// What the sale started here is made of, by its key.
    pub making: Option<String>,
    /// What each listing made here was made of, by its id.
    pub sources: BTreeMap<String, String>,
    /// The cover's picture is being chosen.
    pub covering: bool,
    /// Why what was asked could not be done.
    pub problem: Option<String>,
}

/// A page of the desk.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum Page {
    List,
    New,
    /// The listing of this id.
    Listing(String),
}

/// What a new listing sells, as it is chosen.
#[derive(Clone, PartialEq, Debug, Default)]
pub(crate) struct Choosing {
    pub kind: Option<Kind>,
    pub search: String,
    /// The keys of the agent, the hamlet or the tools chosen.
    pub picked: Vec<String>,
}

/// Whether the desk is narrow.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Room {
    pub narrow: bool,
}

/// The node the desk's width is read from.
#[derive(Component)]
struct Measured;

/// Opens the chief's listings.
pub(crate) fn open_list(world: &mut World) {
    let mut desk = world.resource_mut::<Desk>();
    desk.page = Some(Page::List);
    desk.problem = None;
    settle_sale(world);
    ask_account(world);
    ask_rules(world);
}

/// Stops following a sale that is over, so that its end is not shown
/// on the next page.
fn settle_sale(world: &mut World) {
    let going = world
        .resource::<Selling>()
        .0
        .as_ref()
        .is_some_and(|sale| sale.step.is_going());
    if !going {
        world.resource_mut::<Desk>().selling = false;
    }
}

/// Opens a new listing, of `kind` if one is given and taken.
pub(crate) fn open_new(world: &mut World, kind: Option<Kind>) {
    let kind = kind.filter(|kind| takes(world, *kind));
    let mut desk = world.resource_mut::<Desk>();
    desk.page = Some(Page::New);
    desk.new = Choosing {
        kind,
        ..Choosing::default()
    };
    desk.problem = None;
    desk.making = None;
    world.resource_mut::<Selling>().0 = None;
    ask_account(world);
    ask_rules(world);
    if kind == Some(Kind::Tools) {
        ask_tools(world);
    }
}

/// Whether the bazaar takes listings of `kind`, as far as it said:
/// tools are not taken until it says they are.
fn takes(world: &World, kind: Kind) -> bool {
    world
        .resource::<Market>()
        .rules
        .as_ref()
        .and_then(|rules| {
            rules.kinds.iter().find(|one| one.kind == kind)
        })
        .map_or(kind != Kind::Tools, |one| one.is_open)
}

/// Opens the page of the chief's listing `id` at its newest version.
pub(crate) fn open_listing(world: &mut World, id: &str) {
    open_version(world, id, None);
}

fn open_version(
    world: &mut World,
    id: &str,
    version: Option<String>,
) {
    let mut desk = world.resource_mut::<Desk>();
    desk.page = Some(Page::Listing(id.to_string()));
    desk.version = version;
    desk.form = None;
    desk.covering = false;
    desk.problem = None;
    *world.resource_mut::<Pick>() = Pick::default();
    world.resource_mut::<drafts::Drafts>().said = None;
    drafts::forget_failed_files(world);
    settle_sale(world);
    ask_rules(world);
    let tools = world
        .resource::<Market>()
        .sold(id)
        .is_some_and(|sold| sold.listing.kind == Kind::Tools);
    if tools {
        ask_tools(world);
    }
}

/// Chooses `version` of the listing open.
pub(crate) fn choose(world: &mut World, version: &str) {
    let Some(Page::Listing(id)) =
        world.resource::<Desk>().page.clone()
    else {
        return;
    };
    open_version(world, &id, Some(version.to_string()));
}

pub(crate) fn close(world: &mut World) {
    world.resource_mut::<Desk>().page = None;
}

/// The listing open and its version chosen, as the world stands.
pub(crate) fn chosen(world: &World) -> Option<(Sold, Release)> {
    let desk = world.resource::<Desk>();
    let Some(Page::Listing(id)) = &desk.page else {
        return None;
    };
    let sold = world.resource::<Market>().sold(id)?.clone();
    let all = newest_first(&sold.versions);
    let version = desk
        .version
        .as_ref()
        .and_then(|version| {
            all.iter().find(|one| one.version == *version)
        })
        .or(all.first())?
        .clone();
    Some((sold, version))
}

/// The desk's page open, if one is, else the stall's page `stall`
/// makes. `back` names the stall on the way back to it.
pub(crate) fn or(
    back: &'static str,
    stall: impl Fn() -> AnyView + Send + Sync + 'static,
) -> AnyView {
    let open = resource::<Desk, _>(|desk| desk.page.is_some());
    keyed(open, move |open| match open {
        true => pages(back),
        false => stall(),
    })
    .within(filling().tagged(Measured))
    .boxed()
}

fn pages(back: &'static str) -> AnyView {
    let page = resource::<Desk, _>(|desk| desk.page.clone());
    keyed(page, move |page| match page {
        Some(Page::New) => new_listing::page(),
        Some(Page::Listing(id)) => listing::page(id.clone()),
        _ => list::page(back),
    })
    .within(filling())
    .boxed()
}

/// Reads how wide the desk is.
fn measure(
    nodes: Query<&ComputedNode, With<Measured>>,
    mut room: ResMut<Room>,
) {
    let Some(node) = nodes.iter().next() else {
        return;
    };
    let wide = node.size().x * node.inverse_scale_factor();
    if wide > 0.0 {
        room.set_if_neq(Room {
            narrow: wide < NARROW,
        });
    }
}

/// Keeps the listing's page in step with the world: the draft's form
/// filled from its details, its files asked for, and a sale started
/// here followed to its listing once it is uploaded and has come.
fn follow(world: &mut World) {
    if world.resource::<Desk>().selling {
        let step = world
            .resource::<Selling>()
            .0
            .as_ref()
            .map(|sale| sale.step.clone());
        if let Some(Step::Done(id, version)) = step
            && world.resource::<Market>().sold(&id).is_some_and(
                |sold| {
                    sold.versions
                        .iter()
                        .any(|one| one.version == version)
                },
            )
        {
            let mut desk = world.resource_mut::<Desk>();
            desk.selling = false;
            if let Some(key) = desk.making.take() {
                desk.sources.insert(id.clone(), key);
            }
            open_version(world, &id, Some(version));
        }
    }
    let Some((sold, version)) = chosen(world) else {
        return;
    };
    let which = Which {
        id: sold.listing.id.clone(),
        version: version.version.clone(),
    };
    let against = before(&sold.versions, &which.version)
        .map(|one| one.version.clone());
    drafts::ask_files(
        world,
        &which.id,
        &which.version,
        against.as_deref(),
    );
    let desk = world.resource::<Desk>();
    let stale =
        desk.form.as_ref().is_none_or(|form| form.which != which);
    if version.stage == Stage::Draft && stale {
        world.resource_mut::<Desk>().form =
            Some(Form::of(which, &version.shown));
    }
}
