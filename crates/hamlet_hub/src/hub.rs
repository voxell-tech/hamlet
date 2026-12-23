//! The Hubs: each a rail of the realm's agents and the page beside
//! it, one of them following the world's selection.

mod details;
pub(crate) mod erasure;
mod gone;
mod history;
mod memory;
mod papers;
mod rail;

mod profile;
pub mod thread;
mod visits;

use std::collections::{BTreeMap, BTreeSet};

use bevy::app::{App, PreUpdate, Update};
use bevy::ecs::change_detection::{DetectChanges, DetectChangesMut};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::ChildOf;
use bevy::ecs::observer::On;
use bevy::ecs::query::{Changed, Has, With};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::common_conditions::{
    resource_changed, resource_exists_and_changed,
};
use bevy::ecs::schedule::{IntoScheduleConfigs, SystemCondition};
use bevy::ecs::system::{Commands, Local, Query, Res, ResMut};
use bevy::ecs::world::World;
use bevy::picking::events::PointerPress;
use bevy::ui::{percent, px};
use hamlet_core::client::Connection;
use hamlet_core::client::realm::{HamletId, Left, Profile, Seen};
use hamlet_core::fynix::dock::{DockTree, DockWindowKind};
use hamlet_core::fynix::shortcut::Scope;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, column, frame, row,
};
use hamlet_core::fynix::{ViewExt, derived, every_frame, keyed};
use hamlet_core::overlays::OverlayAppExt;
use hamlet_core::panels::{
    DeskCapture, FollowingHub, OnDesks, PanelAppExt, PanelSystems,
    ShowPanel, Start, highlight_panel, number, on_a_desk,
};
use hamlet_core::remember::RememberAppExt;
use hamlet_core::ui::styles::{Fills, ICON, filling};
use hamlet_core::ui::theme::HamletTheme;
use hamlet_core::ui::widgets::effects::{Highlight, Updated};
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::widgets::tabs;
use hamlet_core::ui::{View, built, with_cx};
use hamlet_society::chat::{ActiveChat, AddToChat, ChatWith};
use hamlet_society::chief::{ChiefPage, Talking};
use hamlet_society::pick::{
    BringIntoView, Selected, Staged, Thing, select,
};

pub use self::memory::Opened;
pub use self::papers::{Papers, keep_papers};
pub use self::rail::Tab as RailTab;
pub(crate) use self::rail::under_name;
pub use self::thread::{Briefing, Sheet, open_context};
use crate::convo::{Convo, seat};
use crate::overview;

/// The dock window of the first Hub.
pub const HUB: &str = "hub";

pub fn plugin(app: &mut App) {
    app.add_numbered_panel(HUB, window)
        .start_panel(HUB, Start::Right)
        .add_plugins((
            rail::plugin,
            visits::plugin,
            thread::plugin,
            erasure::plugin,
            history::plugin,
        ))
        .remember_as::<CollapsedRails, _>(
            "collapsed_rails",
            |rails| rails.0.clone(),
            |rails, kept| rails.0 = kept,
        )
        .remember_as::<HiddenHamlets, _>(
            "hidden_hamlets",
            |hidden| hidden.0.clone(),
            |hidden, kept| hidden.0 = kept,
        )
        .add_overlay(35, || rail::filter_menu().boxed())
        .init_resource::<Active>()
        .init_resource::<PressedIn>()
        .add_observer(pressed)
        .add_observer(add_to_chat)
        .add_systems(Update, tabs::mark_on::<Sheet>)
        .add_systems(
            PreUpdate,
            ask_limits.in_set(PanelSystems::Follow),
        )
        .init_resource::<papers::Requests>()
        .add_observer(papers::response)
        .add_observer(papers::edited)
        .add_observer(papers::papers_on_job)
        .add_observer(papers::reconnected)
        .add_systems(
            Update,
            (
                keep_hubs
                    .run_if(
                        resource_changed::<DockTree>
                            .or_else(
                                resource_exists_and_changed::<OnDesks>,
                            )
                            .or_else(
                                resource_exists_and_changed::<
                                    FollowingHub,
                                >,
                            ),
                    )
                    .after(DeskCapture),
                note_collapsed,
                thread::leave_prompt,
                // Cheap when nothing changed, and it follows the
                // following Hub wherever that moves.
                keep_papers,
                stage,
            ),
        );
}

/// Sets the profile whose page the following Hub shows as the one
/// on the stage before the Hall.
fn stage(
    hubs: Query<&Showing, With<Following>>,
    profiles: Query<&Profile>,
    staged: Option<ResMut<Staged>>,
) {
    let Some(mut staged) = staged else {
        return;
    };
    let shown = hubs.iter().find_map(|showing| match showing {
        Showing::Profile(profile) | Showing::History(profile) => {
            profiles.get(*profile).ok()
        }
        _ => None,
    });
    staged.set_if_neq(Staged(shown.map(|profile| profile.0.id)));
}

/// A Hub, by the id of its dock window.
#[derive(Component, Clone, PartialEq, Eq, Debug)]
pub struct Hub(pub String);

/// On the one Hub that follows the world's selection.
#[derive(Component)]
pub struct Following;

/// What a Hub's page shows.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Showing {
    /// Every hamlet, and the Hand.
    #[default]
    Realm,
    /// The chat with the agent the Hub is seated at.
    Thread,
    /// The whole of that agent's prompt.
    Prompt,
    Profile(Entity),
    /// The whole history of a profile.
    History(Entity),
    Hamlet(Entity),
    /// An agent that is gone.
    Gone(Entity),
    Chief(Entity),
    /// The library's shelves.
    Library,
}

/// Asks the server for the limits when a Hub's realm page opens, or
/// the connection comes back while one is open.
pub fn ask_limits(
    turned: Query<(), Changed<Showing>>,
    hubs: Query<&Showing>,
    connection: Res<Connection>,
    mut commands: Commands,
) {
    let moved = connection.is_changed() || !turned.is_empty();
    if moved && hubs.iter().any(|showing| *showing == Showing::Realm)
    {
        commands.queue(hamlet_settings::plans::check);
    }
}

/// The panel ids of the Hubs whose rails are collapsed, as the view
/// keeps them.
#[derive(Resource, Default, PartialEq, Clone)]
pub struct CollapsedRails(pub BTreeSet<String>);

/// The ids of the hamlets each Hub's rail hides, by the Hub's panel
/// id, as the view keeps them. A closed Hub's are dropped, so a new
/// Hub given its id shows every hamlet.
#[derive(Resource, Default, PartialEq, Clone)]
pub(crate) struct HiddenHamlets(
    pub(crate) BTreeMap<String, BTreeSet<String>>,
);

/// The dock window of the Hub `id`.
pub fn window(id: &str) -> DockWindowKind<HamletTheme> {
    let id = id.to_owned();
    let tab = id.clone();
    DockWindowKind::new("Hub", move || panel(id.clone()).boxed())
        .icon(Glyph::Tree.image(ICON))
        .subtitle(move || crate::unread::tab_mark(tab.clone()))
}

fn is_hub(id: &str) -> bool {
    id == HUB || number(HUB, id).is_some()
}

/// The first Hub is 1, the others their number.
fn rank(id: &str) -> u32 {
    number(HUB, id).unwrap_or(1)
}

/// The Hub of the panel `id`.
pub(crate) fn hub_of(world: &World, id: &str) -> Option<Entity> {
    let mut hubs = world.try_query::<(Entity, &Hub)>()?;
    hubs.iter(world)
        .find(|(_, hub)| hub.0 == id)
        .map(|(entity, _)| entity)
}

/// The Hub that follows the world's selection.
pub(crate) fn following(world: &World) -> Option<Entity> {
    let mut hubs =
        world.try_query_filtered::<Entity, With<Following>>()?;
    hubs.iter(world).next()
}

pub(crate) fn is_following(world: &World, hub: Entity) -> bool {
    world.get::<Following>(hub).is_some()
}

/// The Hub the chief last pressed or typed in, which what comes from
/// outside any Hub goes to: a dropped file, a paste, a fault.
#[derive(Resource, Default)]
pub(crate) struct Active(Option<Entity>);

/// The Hub the chief last pressed or typed in, else the following
/// one.
pub(crate) fn active(world: &World) -> Option<Entity> {
    world
        .get_resource::<Active>()
        .and_then(|active| active.0)
        .filter(|hub| world.get::<Hub>(*hub).is_some())
        .or_else(|| following(world))
}

/// Makes `hub` the one the chief works in.
pub(crate) fn activate(world: &mut World, hub: Entity) {
    if let Some(mut active) = world.get_resource_mut::<Active>()
        && active.0 != Some(hub)
    {
        active.0 = Some(hub);
    }
}

/// The Hub the chief's last press landed in, none for a press in the
/// world, a toast or anywhere else outside every Hub.
#[derive(Resource, Default)]
struct PressedIn(Option<Entity>);

/// The Hub that what the chief just pressed opens in, when that is
/// not the following one: a chip, a name or a link in a Hub turns
/// that Hub. Anything pressed outside every Hub goes to the
/// following Hub, which keeps step with the world.
pub(crate) fn opening_in(world: &World) -> Option<Entity> {
    world
        .get_resource::<PressedIn>()
        .and_then(|pressed| pressed.0)
        .filter(|hub| {
            world.get::<Hub>(*hub).is_some()
                && !is_following(world, *hub)
        })
}

/// A press inside a Hub makes it the one the chief works in.
fn pressed(
    press: On<PointerPress>,
    frames: Query<&rail::Frame>,
    parents: Query<&ChildOf>,
    mut active: ResMut<Active>,
    mut pressed_in: ResMut<PressedIn>,
) {
    let hub = std::iter::once(press.entity)
        .chain(parents.iter_ancestors(press.entity))
        .find_map(|node| frames.get(node).ok().map(|frame| frame.0));
    if pressed_in.0 != hub {
        pressed_in.0 = hub;
    }
    if let Some(hub) = hub
        && active.0 != Some(hub)
    {
        active.0 = Some(hub);
    }
}

/// The Hub that `node` is drawn in.
pub(crate) fn holding(world: &World, node: Entity) -> Option<Entity> {
    let mut at = Some(node);
    while let Some(node) = at {
        if let Some(frame) = world.get::<rail::Frame>(node) {
            return Some(frame.0);
        }
        at = world.get::<ChildOf>(node).map(ChildOf::parent);
    }
    None
}

/// The Hub under the mouse's pointer.
pub(crate) fn under_pointer(world: &World) -> Option<Entity> {
    let node = hamlet_core::ui::widgets::trail::under_pointer(
        world,
        |node| world.get::<rail::Frame>(node).is_some(),
    )?;
    Some(world.get::<rail::Frame>(node)?.0)
}

/// Brings the following Hub's tab forward, opening the first Hub
/// when the dock holds none.
pub(crate) fn bring_following(world: &mut World) -> Option<Entity> {
    match following(world) {
        Some(hub) => {
            let id = world.get::<Hub>(hub)?.0.clone();
            world.trigger(ShowPanel(id));
        }
        None => {
            world.trigger(ShowPanel(HUB.into()));
            let _ = world.run_system_cached(keep_hubs);
        }
    }
    following(world)
}

/// Makes `hub` the one of the shown desk that follows the world's
/// selection.
pub(crate) fn follow(world: &mut World, hub: Entity) {
    // Taken mutably only to change it, as a change runs `keep_hubs`
    // again.
    if let Some(id) = world.get::<Hub>(hub).map(|hub| hub.0.clone())
        && world.get_resource::<FollowingHub>().is_some_and(
            |following| following.0.as_ref() != Some(&id),
        )
        && let Some(mut following) =
            world.get_resource_mut::<FollowingHub>()
    {
        following.0 = Some(id);
    }
    if is_following(world, hub) {
        return;
    }
    if let Some(was) = following(world) {
        world.entity_mut(was).remove::<Following>();
    }
    world.entity_mut(hub).insert(Following);
    // It shows what is selected now.
    if let Some(mut selected) = world.get_resource_mut::<Selected>() {
        selected.set_changed();
    }
}

/// Keeps a Hub for each Hub panel the dock holds, the one the shown
/// desk chose following, else its first. A Hub another desk holds is
/// kept while that desk is hidden, as it was left.
fn keep_hubs(world: &mut World) {
    let Some(tree) = world.get_resource::<DockTree>() else {
        return;
    };
    let docked = tree.root.map_or_else(Vec::new, |root| {
        tree.leaves_under(root)
            .into_iter()
            .flat_map(|(_, leaf)| {
                leaf.tabs().map(|(id, _)| id.to_owned())
            })
            .filter(|id| is_hub(id))
            .collect::<Vec<_>>()
    });
    let had = world
        .query::<(Entity, &Hub)>()
        .iter(world)
        .map(|(entity, hub)| (entity, hub.0.clone()))
        .collect::<Vec<_>>();
    let gone = had
        .iter()
        .filter(|(_, id)| {
            !docked.contains(id) && !on_a_desk(world, id)
        })
        .cloned()
        .collect::<Vec<_>>();
    for (hub, _) in gone {
        crate::chat::close_merged(world, hub);
        world.despawn(hub);
    }
    // A closed Hub's choices go too, with or without an entity: after
    // a relaunch a hidden desk's Hub has none until it is shown.
    let stale = world
        .resource::<HiddenHamlets>()
        .0
        .keys()
        .filter(|id| !docked.contains(id) && !on_a_desk(world, id))
        .cloned()
        .collect::<Vec<_>>();
    for id in stale {
        world.resource_mut::<HiddenHamlets>().0.remove(&id);
    }
    let collapsed = world
        .get_resource::<CollapsedRails>()
        .cloned()
        .unwrap_or_default();
    for id in &docked {
        if had.iter().any(|(_, had)| had == id) {
            continue;
        }
        let rail = match collapsed.0.contains(id) {
            true => RailState::Collapsed,
            false => RailState::Expanded,
        };
        spawn(world, id.clone(), rail);
    }
    let chosen = world
        .get_resource::<FollowingHub>()
        .and_then(|following| following.0.clone())
        .filter(|id| docked.contains(id));
    let first = docked.iter().min_by_key(|id| rank(id)).cloned();
    if let Some(hub) =
        chosen.or(first).and_then(|id| hub_of(world, &id))
    {
        follow(world, hub);
    } else if let Some(was) = following(world) {
        // A hidden desk's Hub does not follow on a desk without one.
        world.entity_mut(was).remove::<Following>();
    }
}

/// Whether a Hub's rail is collapsed to a strip.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum RailState {
    Expanded,
    Collapsed,
}

/// Spawns the Hub of the panel `id`, on the realm's page.
pub(crate) fn spawn(
    world: &mut World,
    id: String,
    rail: RailState,
) -> Entity {
    let hub = world
        .spawn((
            Hub(id),
            Showing::default(),
            Sheet::default(),
            visits::Visits::default(),
            Convo::default(),
            profile::Form::default(),
            overview::Page::default(),
        ))
        .id();
    rail::equip(world, hub, rail);
    papers::equip(world, hub);
    crate::chat::equip(world, hub);
    // On the Hand, once the realm names it.
    if let Some(hand) = hamlet_core::client::realm::hand(world) {
        seat(world, hub, hand);
    }
    hub
}

/// The first Hub, made following the selection when there is none.
pub fn first(world: &mut World) -> Entity {
    if let Some(hub) = hub_of(world, HUB) {
        return hub;
    }
    let hub = spawn(world, HUB.into(), RailState::Expanded);
    world.entity_mut(hub).insert(Following);
    hub
}

/// Notes whose rails are collapsed, for the view to keep. Hubs of
/// other desks stay as they were.
fn note_collapsed(world: &mut World) {
    let shown = world
        .query::<&Hub>()
        .iter(world)
        .map(|hub| hub.0.clone())
        .collect::<BTreeSet<_>>();
    let mut now = world.resource::<CollapsedRails>().clone();
    now.0.retain(|id| !shown.contains(id));
    now.0.extend(rail::collapsed(world));
    if *world.resource::<CollapsedRails>() != now {
        *world.resource_mut::<CollapsedRails>() = now;
    }
}

/// What `hub` shows.
pub(crate) fn showing(world: &World, hub: Entity) -> Option<Showing> {
    world.get::<Showing>(hub).copied()
}

/// Turns `hub`'s page to `showing`, and its rail to the tab.
pub(crate) fn show(world: &mut World, hub: Entity, showing: Showing) {
    if let Some(mut now) = world.get_mut::<Showing>(hub)
        && *now != showing
    {
        *now = showing;
    }
    let tab = match showing {
        Showing::Hamlet(_) => rail::Tab::Hamlets,
        Showing::Profile(_) | Showing::History(_) => rail::Tab::Hall,
        _ => return,
    };
    rail::turn(world, hub, tab);
}

/// Selects `thing` in the world and brings it into view, when `hub`
/// is the one following the selection.
pub(crate) fn look_at(world: &mut World, hub: Entity, thing: Thing) {
    if is_following(world, hub)
        && world.contains_resource::<Selected>()
    {
        select(world, Some(thing));
        world.trigger(BringIntoView(thing));
    }
}

/// Turns `hub` to the thread with `agent`, as the following Hub does
/// with its house chosen in the world.
pub(crate) fn talk_in(world: &mut World, hub: Entity, agent: Entity) {
    if is_following(world, hub) {
        crate::convo::talk_to(world, agent);
    } else if seat(world, hub, agent) == crate::convo::Seating::Seated
    {
        show(world, hub, Showing::Thread);
    }
}

/// Turns the Hub just pressed in, else the following Hub, to
/// `profile`'s page; the following Hub chooses its house in the
/// world.
pub(crate) fn open_profile(world: &mut World, profile: Entity) {
    open(world, Showing::Profile(profile), Thing::Profile(profile));
}

/// Turns the Hub just pressed in, else the following Hub, to
/// `hamlet`'s page; the following Hub chooses its common in the
/// world.
pub(crate) fn open_hamlet(world: &mut World, hamlet: Entity) {
    open(world, Showing::Hamlet(hamlet), Thing::Common(hamlet));
}

fn open(world: &mut World, showing: Showing, thing: Thing) {
    if let Some(hub) = opening_in(world) {
        show(world, hub, showing);
        return;
    }
    let Some(hub) = bring_following(world) else {
        return;
    };
    show(world, hub, showing);
    look_at(world, hub, thing);
}

/// `hub`'s page.
fn page(hub: Entity) -> impl View {
    keyed(
        hamlet_core::fynix::component::<Showing, _>(hub, |showing| {
            showing.copied().unwrap_or_default()
        }),
        move |showing| match showing {
            Showing::Realm => overview::overview(hub).boxed(),
            Showing::Profile(profile) => {
                profile::page(hub, *profile).boxed()
            }
            Showing::History(profile) => history::page(hub, *profile),
            Showing::Thread => thread::living(hub).boxed(),
            Showing::Prompt => thread::prompt_page(hub).boxed(),
            Showing::Hamlet(hamlet) => {
                overview::hamlet(hub, *hamlet).boxed()
            }
            Showing::Gone(agent) => gone::ruin(hub, *agent).boxed(),
            Showing::Chief(chief) => chief_page(*chief).boxed(),
            Showing::Library => gone::library(hub).boxed(),
        },
    )
    .within(filling())
}

/// The page of `chief`, as the part that draws the chiefs makes it.
fn chief_page(chief: Entity) -> impl View {
    built(move |cx| {
        match cx.world.get_resource::<ChiefPage>().copied() {
            Some(ChiefPage(page)) => cx.build(page(chief)),
            None => cx.build(column(())),
        }
    })
}

/// The Hub panel `id`, once its Hub is kept.
fn panel(id: String) -> impl View {
    keyed(
        derived(move |world: &World| {
            hub_of(world, &id)
                .map(|hub| (hub, is_following(world, hub)))
        })
        .when(every_frame()),
        |hub| match *hub {
            // Its tab glows while anything waits for the chief, and
            // only the following Hub flashes as its page changes.
            Some((hub, following)) => highlight_panel(
                screen(hub),
                Highlight {
                    attention: true,
                    flash: following,
                },
            ),
            None => frame().boxed(),
        },
    )
    .within(filling())
}

/// `hub`'s contents: the rail beside the page.
fn screen(hub: Entity) -> impl View {
    with_cx(move |cx| {
        let gap = cx.theme().space.section;
        row((
            rail::view(hub),
            rail::divider(hub),
            column((page(hub),)).grow(1.0).min_width(px(0.0)),
        ))
        .gap(gap)
        .fills_height()
        .width(percent(100.0))
        .tagged(rail::Frame(hub))
        .tagged(Scope(visits::KEYS))
    })
}

/// Turns the following Hub to what is selected in the world.
pub(crate) fn follow_selection(world: &mut World) {
    let selected = world.resource_ref::<Selected>();
    if !selected.is_changed() {
        return;
    }
    let Some(hub) = following(world) else {
        return;
    };
    let showing = match selected.0 {
        Some(Thing::Keeper | Thing::Cottage) => {
            let Some(lead) =
                hamlet_core::client::realm::first_lead(world)
            else {
                return;
            };
            seat(world, hub, lead);
            Showing::Thread
        }
        Some(Thing::Agent(agent) | Thing::House(agent)) => {
            seat(world, hub, agent);
            Showing::Thread
        }
        // The Hall opens on the rail's tab that lists its profiles.
        Some(Thing::Hall) => {
            show(world, hub, Showing::Realm);
            rail::turn(world, hub, rail::Tab::Hall);
            return;
        }
        // The Lighthouse is the Hand's.
        Some(Thing::Hand) => {
            let Some(hand) = hamlet_core::client::realm::hand(world)
            else {
                return;
            };
            seat(world, hub, hand);
            Showing::Thread
        }
        Some(Thing::Common(hamlet))
            if world.get_entity(hamlet).is_ok() =>
        {
            Showing::Hamlet(hamlet)
        }
        // One that came back is shown as itself again.
        Some(Thing::Ruin(agent))
            if world.get::<Left>(agent).is_some() =>
        {
            Showing::Gone(agent)
        }
        Some(Thing::Chief(chief) | Thing::ChiefPlace(chief))
            if world.get_entity(chief).is_ok() =>
        {
            Showing::Chief(chief)
        }
        Some(Thing::Library) => Showing::Library,
        Some(Thing::Profile(profile))
            if world.get_entity(profile).is_ok() =>
        {
            Showing::Profile(profile)
        }
        // Nothing, or what has no page of its own.
        _ => return,
    };
    show(world, hub, showing);
    if let Some(thing) = world.resource::<Selected>().0 {
        rail::follow(world, hub, thing);
    }
}

/// Opens the following Hub on the Hand's chat in a realm with no
/// hamlet, else on the realm.
pub(crate) fn open_first(
    world: &mut World,
    mut decided: Local<bool>,
) {
    if *decided || !world.contains_resource::<Seen>() {
        return;
    }
    let Some(hand) = hamlet_core::client::realm::hand(world) else {
        return;
    };
    let Some(hub) = following(world) else {
        return;
    };
    *decided = true;
    let any = world
        .try_query_filtered::<(), With<HamletId>>()
        .is_some_and(|mut hamlets| {
            hamlets.iter(world).next().is_some()
        });
    if !any {
        seat(world, hub, hand);
        show(world, hub, Showing::Thread);
    }
}

/// Tells the following Hub's panel that it shows something else.
pub fn tell_page(
    world: &mut World,
    mut seen: Local<Option<(Entity, Showing, Option<Entity>)>>,
) {
    let Some(hub) = following(world) else {
        return;
    };
    let Some(page) = showing(world, hub) else {
        return;
    };
    let agent = (page == Showing::Thread)
        .then(|| crate::convo::agent_of(world, hub));
    let now = (hub, page, agent);
    // A Hub's first page, or another Hub following, is not a change.
    if seen
        .replace(now)
        .is_some_and(|was| was.0 == hub && was != now)
    {
        world.write_message(Updated);
    }
}

/// Writes who the following Hub's chat is with.
pub fn tell_talking(
    convo: Query<&Convo, With<Following>>,
    mut talking: ResMut<Talking>,
) {
    let with = convo.single().ok().map(|convo| convo.agent);
    talking.set_if_neq(Talking(with));
}

/// Writes who the chat of the Hub the chief works in is with.
pub(crate) fn tell_active_chat(
    active: Res<Active>,
    hubs: Query<(&Convo, Has<Following>), With<Hub>>,
    mut chat: ResMut<ActiveChat>,
) {
    let with = active
        .0
        .and_then(|hub| hubs.get(hub).ok())
        .or_else(|| hubs.iter().find(|(_, following)| *following))
        .map(|(convo, _)| ChatWith {
            agent: convo.agent,
            name: convo.with.clone(),
        });
    chat.set_if_neq(ActiveChat(with));
}

/// Shows the chat of the Hub the chief works in, bringing the
/// following Hub forward when there is none, and adds to its field.
fn add_to_chat(add: On<AddToChat>, mut commands: Commands) {
    let AddToChat { words, pictures } = add.event().clone();
    commands.queue(move |world: &mut World| {
        let Some(hub) =
            active(world).or_else(|| bring_following(world))
        else {
            return;
        };
        if let Some(id) =
            world.get::<Hub>(hub).map(|hub| hub.0.clone())
        {
            world.trigger(ShowPanel(id));
        }
        show(world, hub, Showing::Thread);
        crate::chat::add_to_field(world, hub, &words, pictures);
    });
}

#[cfg(test)]
mod tests {
    use hamlet_core::client::connection::Contact;
    use hamlet_core::client::realm::Providers;
    use hamlet_core::fynix::mount;
    use hamlet_core::protocol::client as protocol;
    use hamlet_core::testing::{all_words, sent, settle};
    use hamlet_core::toasts::Toast;
    use hamlet_settings::plans::{part, plugin};
    use jiff::Timestamp;
    use serde_json::json;

    use super::*;
    use crate::testing::panel_app;

    /// The window on the realm's page, connected, with the provider
    /// `claude` signed in.
    fn realm_page() -> App {
        let mut app = panel_app();
        app.init_resource::<Toasted>()
            .add_observer(
                |_: On<Toast>, mut toasted: ResMut<Toasted>| {
                    toasted.0 += 1;
                },
            )
            .add_plugins(plugin)
            .add_systems(
                PreUpdate,
                ask_limits.in_set(PanelSystems::Follow),
            );
        app.world_mut().spawn(Showing::Realm);
        app.world_mut().resource_mut::<Connection>().state =
            Contact::Connected;
        app.world_mut().resource_mut::<Providers>().0 =
            vec![protocol::ProviderView {
                configured: true,
                id: "claude".into(),
                label: "Sign in to Claude".into(),
                limits: None,
                methods: vec![protocol::LoginMethod::Subscription],
                name: "Claude".into(),
            }];
        settle(&mut app);
        app
    }

    fn told(app: &mut App, limits: serde_json::Value) {
        let limits = serde_json::from_value(limits).unwrap();
        app.world_mut().resource_mut::<Providers>().0[0].limits =
            Some(limits);
        settle(app);
    }

    /// The toasts raised.
    #[derive(Resource, Default)]
    struct Toasted(usize);

    fn toasted(app: &App) -> usize {
        app.world().resource::<Toasted>().0
    }

    #[test]
    fn the_realm_page_asks_for_the_limits_and_toasts_a_refusal_once()
    {
        let mut app = realm_page();
        // Mounted before any plan reported its limits, as the page
        // opens.
        mount::<HamletTheme>(app.world_mut(), part());
        let asked = sent(&mut app)
            .into_iter()
            .filter(|m| m["type"] == "check")
            .collect::<Vec<_>>();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert_eq!(asked[0]["what"], "limits");

        let now = Timestamp::now().as_millisecond();
        let window = |used: f64| {
            json!({"id": "five_hour", "name": "Session", "length": 300,
                   "used": used, "resets": now + 3_600_000})
        };
        told(
            &mut app,
            json!({"checked": now, "plan": "Max", "state": "ok",
                   "windows": [window(46.0)]}),
        );
        let shown = all_words(&mut app);
        for text in ["Plans", "Claude · Max", "Session", "54% left"]
        {
            assert!(shown.contains(text), "{shown}");
        }
        assert_eq!(toasted(&app), 0);

        // A refusal is toasted once, however often it is reported
        // again.
        let refused = json!({"checked": now, "plan": "Max",
            "state": "refused", "windows": [window(100.0)]});
        told(&mut app, refused.clone());
        assert_eq!(toasted(&app), 1);
        told(
            &mut app,
            json!({"checked": now + 1, "plan": "Max",
            "state": "refused", "windows": [window(100.0)]}),
        );
        assert_eq!(toasted(&app), 1);
        assert!(all_words(&mut app).contains("0% left"));
    }
}
