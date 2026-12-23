//! The right-click menu of a thing in the world, and its questions.

mod access;
mod action;
mod add_agent;
mod context;
mod founding;
mod items;
pub(crate) mod model;
mod new_profile;

use bevy::app::{App, Update};
use bevy::ecs::component::{Component, Mutable};
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::Children;
use bevy::ecs::observer::On;
use bevy::ecs::query::{Added, With};
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Commands, Query, Res, ResMut};
use bevy::ecs::world::World;
use bevy::input::keyboard::KeyCode;
use bevy::input_focus::{FocusCause, InputFocus};
use bevy::math::{Rect, Vec2};
use bevy::picking::events::PointerPress;
use bevy::picking::pointer::PointerButton;
use bevy::text::EditableText;
use bevy::ui::{AlignItems, JustifyContent, UiRect, UiScale, px};
use bevy::window::Window;
use hamlet_core::client::messages::Veto;
use hamlet_core::client::outbox::RequestId;
use hamlet_core::client::realm::{self as agents, Actions};
use hamlet_core::confirm::Confirm;
use hamlet_core::decree::decree;
use hamlet_core::fynix::shortcut::{
    Chord, CommandId, CommandSpec, ShortcutAppExt,
};
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    self, BehaviorExt, FrameProps, POPUP, button, column, frame,
    label, overlay, popup, row,
};
use hamlet_core::fynix::{
    ScopedExt, Signal, ViewExt, component, derived, every_frame,
    keyed, resource,
};
use hamlet_core::menus::{MenuAppExt, MenuItem};
use hamlet_core::overlays::OverlayAppExt;
use hamlet_core::ui::styles::{self, Looks, lettered};
use hamlet_core::ui::widgets::effects::Variant;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::widgets::keys::Keys;
use hamlet_core::ui::{AnyView, Cx, View, with_cx};
use hamlet_society::pick::{Asked, AskedGround, Thing};

pub(crate) use self::access::{glyph_of, label_of};
pub(crate) use self::action::{Action, question};
pub(crate) use self::context::{ContextUse, fill, track};
pub(crate) use self::founding::Founding;
pub(crate) use self::model::{ChipName, Hook, chip};
pub use self::model::{
    Favorites, LastSide, open as open_model, search as search_models,
};

/// The command that sends a popup's form or answers its question.
const SUBMIT: CommandId = CommandId("popup.submit");

pub fn plugin(app: &mut App) {
    let submit = CommandSpec {
        id: SUBMIT,
        label: "Send the form or answer yes",
        scope: POPUP,
        run: |world, _| submit(world),
        enabled: |world| world.resource::<Open>().submits(),
        repeat: false,
    };
    app.add_plugins(model::plugin)
        .add_overlay(70, view)
        .add_cover(|world| {
            world
                .get_resource::<Open>()
                .is_some_and(|open| *open != Open::Nothing)
        })
        .add_observer(|asked: On<Confirm>, mut commands: Commands| {
            let confirm = asked.event().clone();
            commands.queue(move |world: &mut World| {
                ask(world, Action::Confirm(confirm));
            });
        })
        .add_menu_item(
            MenuItem::new(
                Glyph::Hamlet,
                "Create a Hamlet",
                30,
                |commands| commands.queue(ask_found),
            )
            .shown(|world| {
                Actions::is_allowed(world, "create-hamlet")
            }),
        )
        .init_resource::<Open>()
        .init_resource::<Founding>()
        .init_resource::<founding::FolderAsker>()
        .init_resource::<founding::Awaited>()
        .add_observer(founding::chosen)
        .init_resource::<new_profile::Making>()
        .init_resource::<add_agent::AgentForm>()
        .init_resource::<action::Reason>()
        .add_command(submit, &SUBMIT_KEYS)
        .add_observer(ask_of_row)
        .add_systems(
            Update,
            (answer_ask, focus_new_fields, founding::open_founded),
        );
}

/// The keys that send a form: primary and Enter, and Control and
/// Enter.
pub(crate) const SUBMIT_KEYS: [Chord; 2] =
    [SEND_KEYS.chord(), Keys::new(KeyCode::Enter).ctrl().chord()];

/// The keys a form's sending button shows.
pub(crate) const SEND_KEYS: Keys =
    Keys::new(KeyCode::Enter).primary();

/// The keys that send a form, at the end of its buttons.
pub(crate) fn send_keys() -> AnyView {
    row((SEND_KEYS.view(),))
        .grow(1.0)
        .justify(JustifyContent::FlexEnd)
        .align(AlignItems::Center)
        .boxed()
}

/// A form in a popup at `at`, `width` wide: `title` over `fields`,
/// then the button named `done`, which runs `submit`, and Cancel.
fn form(
    at: Vec2,
    width: f32,
    title: String,
    fields: Vec<AnyView>,
    done: &'static str,
    submit: impl Fn(&mut World) + Send + Sync + 'static,
) -> impl View {
    with_cx(move |cx| {
        let theme = cx.theme();
        let space = &theme.space;
        let title =
            label(title).size(theme.text.heading).bold(true).boxed();
        let buttons = row((
            lettered(done)
                .variant(Variant::Primary)
                .on_activate(submit),
            lettered("Cancel")
                .rules(styles::button)
                .on_activate(close),
            send_keys(),
        ))
        .gap(space.gap)
        .align(AlignItems::Center)
        .boxed();
        let parts = std::iter::once(title)
            .chain(fields)
            .chain([buttons])
            .collect::<Vec<_>>();
        let body = column(parts).gap(space.section).width(px(width));
        popup(Rect::from_corners(at, at), (body,))
            .on_dismiss(|world, _| close(world))
            .padding(UiRect::all(px(space.overlay_padding)))
    })
}

/// The popup open over the world, and its place in the window.
#[derive(Resource, Default, Clone, PartialEq)]
pub enum Open {
    #[default]
    Nothing,
    Menu(Thing, Vec2),
    /// The question before an action, against what it was asked from.
    Question(Action, Rect),
    /// The menu of the bare ground.
    Ground(Vec2),
    /// The form a hamlet is founded with.
    Founding(Vec2),
    /// The form a profile of the Hall is made with.
    NewProfile(Vec2),
    /// The form an agent is added under a parent with.
    AddAgent(Entity, Vec2),
    /// The model an agent runs, its effort and its tier.
    Model(Entity),
    /// How much of the context the chat of a Hub holds, against what
    /// it was asked from.
    Context(Entity, Rect),
    /// The permissions of an agent, against what they were asked
    /// from.
    Permissions(Entity, Rect),
}

impl Open {
    /// Whether it is a form or a question the keys can send.
    fn submits(&self) -> bool {
        matches!(
            self,
            Open::Question(..)
                | Open::Founding(_)
                | Open::NewProfile(_)
                | Open::AddAgent(..)
        )
    }
}

/// Does what the open popup's first button does.
fn submit(world: &mut World) {
    match world.resource::<Open>().clone() {
        Open::Question(action, _) => action::answer(world, &action),
        Open::Founding(_) => founding::submit(world),
        Open::NewProfile(_) => new_profile::submit(world),
        Open::AddAgent(parent, _) => add_agent::submit(world, parent),
        _ => {}
    }
}

/// On a form's field that takes the focus when shown.
#[derive(Component)]
pub(crate) struct TakesFocus;

fn focus_new_fields(
    added: Query<Entity, Added<TakesFocus>>,
    children: Query<&Children>,
    texts: Query<(), With<EditableText>>,
    mut focus: ResMut<InputFocus>,
) {
    for root in &added {
        let field = std::iter::once(root)
            .chain(children.iter_descendants(root))
            .find(|node| texts.contains(*node));
        if let Some(field) = field {
            focus.set(field, FocusCause::Auto);
        }
    }
}

/// A form's optional parts, folded under a line that opens them.
pub(crate) fn optional<R: Resource<Mutability = Mutable>>(
    open: fn(&R) -> bool,
    flip: fn(&mut R),
    body: impl Fn() -> AnyView + Send + Sync + 'static,
) -> impl View {
    folded(
        resource::<R, _>(move |r| turn(open(r))),
        resource::<R, _>(open),
        move |world| flip(&mut world.resource_mut::<R>()),
        body,
    )
}

/// A form's optional parts, folded as `entity`'s `C` says.
pub(crate) fn optional_in<C: Component<Mutability = Mutable>>(
    entity: Entity,
    open: fn(&C) -> bool,
    flip: fn(&mut C),
    body: impl Fn() -> AnyView + Send + Sync + 'static,
) -> impl View {
    folded(
        component::<C, _>(entity, move |c| turn(c.is_some_and(open))),
        component::<C, _>(entity, move |c| c.is_some_and(open)),
        move |world| {
            if let Some(mut c) = world.get_mut::<C>(entity) {
                flip(&mut c);
            }
        },
        body,
    )
}

/// The turn of a fold's chevron, open or shut.
fn turn(open: bool) -> f32 {
    if open { 180.0 } else { 90.0 }
}

/// `body` under a line that `flip`s it open or shut, its chevron
/// turned by `turned` and the body shown while `open`.
fn folded(
    turned: Signal<f32>,
    open: Signal<bool>,
    flip: impl Fn(&mut World) + Send + Sync + 'static,
    body: impl Fn() -> AnyView + Send + Sync + 'static,
) -> impl View {
    // The line is built once and only its chevron turns.
    let line = row((button(
        row((
            glyph(Glyph::Chevron, 10.0)
                .tone(Tone::Faint)
                .rotation(turned),
            label("More Options").tone(Tone::Dim).wrap(false),
        ))
        .gap(6.0)
        .align(AlignItems::Center),
    )
    .padding(UiRect::all(px(0.0)))
    .justify(JustifyContent::FlexStart)
    .rules(views::tint)
    .on_activate(flip),));
    let body =
        keyed(
            open,
            move |open| {
                if *open { body() } else { frame().boxed() }
            },
        )
        .within(column(()));
    with_cx(move |cx| {
        column((line, body)).gap(cx.theme().space.section)
    })
}

/// On a panel's row: the thing whose menu a right click opens.
#[derive(Component)]
pub struct Asks(pub Thing);

pub(crate) fn ask_of_row(
    press: On<PointerPress>,
    rows: Query<&Asks>,
    window: Query<&Window>,
    mut asked: ResMut<Asked>,
) {
    if press.button != PointerButton::Secondary {
        return;
    }
    let Ok(row) = rows.get(press.entity) else {
        return;
    };
    let at = window
        .iter()
        .find_map(Window::cursor_position)
        .unwrap_or_default();
    asked.0 = Some((row.0, at));
}

/// Opens the menu of the thing asked about, or of the ground.
pub(crate) fn answer_ask(
    mut asked: ResMut<Asked>,
    mut ground: ResMut<AskedGround>,
    mut open: ResMut<Open>,
    scale: Option<Res<UiScale>>,
) {
    // Asked at a place in the window, opened at one in the panels.
    let scale = scale.map_or(1.0, |scale| scale.0);
    let ground = ground.0.take().map(|at| at / scale);
    if let Some((thing, at)) = asked.0.take() {
        *open = Open::Menu(thing, at / scale);
        return;
    }
    let Some(at) = ground else {
        return;
    };
    // The same click also reaches the ground a moment later.
    let same = match &*open {
        Open::Menu(_, was) => was.distance(at) < 2.0,
        Open::Question(_, was) => was.min.distance(at) < 2.0,
        _ => false,
    };
    if !same {
        *open = Open::Ground(at);
    }
}

fn close(world: &mut World) {
    *world.resource_mut::<Open>() = Open::Nothing;
}

/// One line of a popup's form: `what` over its field.
fn asks<R: Resource<Mutability = Mutable>>(
    what: &'static str,
    read: fn(&R) -> &String,
    write: fn(&mut R, String),
) -> impl View {
    styles::close((styles::section(what), field::<R>(read, write)))
}

/// [`asks`] whose field takes the focus when the form opens.
fn asks_first<R: Resource<Mutability = Mutable>>(
    what: &'static str,
    read: fn(&R) -> &String,
    write: fn(&mut R, String),
) -> impl View {
    styles::close((
        styles::section(what),
        field::<R>(read, write).tagged(TakesFocus),
    ))
}

/// A field of the text in resource `R` that `read` and `write` reach.
fn field<R: Resource<Mutability = Mutable>>(
    read: fn(&R) -> &String,
    write: fn(&mut R, String),
) -> impl View {
    views::text_field(hamlet_core::fynix::Binding::new(
        resource::<R, _>(move |r| read(r).clone()),
        move |world, text| {
            write(&mut world.resource_mut::<R>(), text);
        },
    ))
    .rules(styles::text_input)
}

/// Stops what `agent` is doing now, and returns the id of the
/// request.
pub(crate) fn stop(world: &mut World, agent: Entity) -> RequestId {
    let request = RequestId::new();
    world.trigger(Veto {
        request: request.clone(),
        agent: Some(agent),
    });
    world.flush();
    request
}

/// The place of the pointer, in the panels' pixels.
fn pointer(world: &mut World) -> Vec2 {
    let at = world
        .query::<&Window>()
        .iter(world)
        .find_map(Window::cursor_position)
        .unwrap_or_default();
    at / world.get_resource::<UiScale>().map_or(1.0, |scale| scale.0)
}

/// Opens the menu of `thing` at the pointer.
pub(crate) fn open_for(world: &mut World, thing: Thing) {
    let at = pointer(world);
    *world.resource_mut::<Open>() = Open::Menu(thing, at);
}

/// Opens the menu of `agent` at `at`, the lead's if it is the first.
pub fn open_agent(world: &mut World, agent: Entity, at: Vec2) {
    let thing = if hamlet_core::client::realm::first_lead(world)
        == Some(agent)
    {
        Thing::Keeper
    } else {
        Thing::Agent(agent)
    };
    *world.resource_mut::<Open>() = Open::Menu(thing, at);
}

/// Opens the form a hamlet is founded with, at the pointer.
pub(crate) fn ask_found(world: &mut World) {
    if !Actions::is_allowed(world, "create-hamlet") {
        return;
    }
    let at = pointer(world);
    *world.resource_mut::<Open>() = Open::Founding(at);
}

/// Opens the new profile form at the pointer.
pub(crate) fn ask_new_profile(world: &mut World) {
    if !Actions::is_allowed(world, "profile") {
        return;
    }
    let at = pointer(world);
    *world.resource_mut::<Open>() = Open::NewProfile(at);
}

/// Opens the form that adds an agent under `parent`, at the pointer.
pub(crate) fn ask_add_agent(world: &mut World, parent: Entity) {
    if !Actions::is_allowed(world, "add-agent") {
        return;
    }
    let at = pointer(world);
    *world.resource_mut::<Open>() = Open::AddAgent(parent, at);
}

/// Opens the popup of `agent`'s model, over its chip.
pub(crate) fn ask_model(world: &mut World, agent: Entity) {
    model::open(world, agent);
}

/// Shows the permissions of `agent`, against `anchor`.
pub(crate) fn show_permissions(
    world: &mut World,
    agent: Entity,
    anchor: Rect,
) {
    *world.resource_mut::<Open>() = Open::Permissions(agent, anchor);
}

/// The permissions `agent` has now.
pub(crate) fn permissions_of(
    world: &World,
    agent: Entity,
) -> hamlet_core::client::realm::Access {
    access::of(world, agent)
}

/// Shows how much of the context the chat of `hub` holds, against
/// `anchor`.
pub(crate) fn show_context(
    world: &mut World,
    hub: Entity,
    anchor: Rect,
) {
    *world.resource_mut::<Open>() = Open::Context(hub, anchor);
}

/// Asks before `action` is done, at the pointer.
pub(crate) fn ask(world: &mut World, action: Action) {
    let at = pointer(world);
    ask_against(world, action, Rect::from_corners(at, at));
}

/// Asks before `action` is done, against `anchor` in the window.
pub(crate) fn ask_against(
    world: &mut World,
    action: Action,
    anchor: Rect,
) {
    // A reason typed for an earlier question is not this one's.
    if let Some(mut reason) =
        world.get_resource_mut::<action::Reason>()
    {
        *reason = action::Reason::default();
    }
    *world.resource_mut::<Open>() = Open::Question(action, anchor);
}

/// Brings back `agent`, which was removed or merged away.
pub(super) fn restore(world: &mut World, agent: Entity) {
    if !Actions::is_allowed(world, "restore") {
        return;
    }
    let text = format!("/restore {}", agents::name_of(world, agent));
    decree(world, agent, text);
}

/// A menu of `items` at `at`.
fn menu(at: Vec2, items: Vec<AnyView>) -> impl View {
    with_cx(move |cx| {
        popup(Rect::from_corners(at, at), items)
            .on_dismiss(|world, _| close(world))
            .min_width(px(cx.theme().space.menu_width))
    })
}

/// The menu or the question that is open, over everything.
pub fn view() -> AnyView {
    overlay((menus(),)).boxed()
}

fn menus() -> AnyView {
    keyed(
        derived(|world| {
            (
                world.resource::<Open>().clone(),
                world
                    .get_resource::<Actions>()
                    .map(|actions| actions.0.clone()),
            )
        })
        .when(every_frame()),
        |(open, _)| match open.clone() {
            Open::Nothing => frame().boxed(),
            Open::Menu(thing, at) => {
                AnyView::new(move |cx: &mut Cx| {
                    let items = items::items(cx.world, thing, at);
                    if items.is_empty() {
                        return cx.build(frame());
                    }
                    cx.build(menu(at, items))
                })
            }
            Open::Question(action, anchor) => {
                question(action, anchor).boxed()
            }
            Open::Ground(at) => AnyView::new(move |cx: &mut Cx| {
                if !Actions::is_allowed(cx.world, "create-hamlet") {
                    return cx.build(frame());
                }
                let found = items::item(
                    Glyph::Hamlet,
                    Tone::Success,
                    "Create a Hamlet",
                    move |world| {
                        *world.resource_mut::<Open>() =
                            Open::Founding(at);
                    },
                );
                cx.build(menu(at, vec![found]))
            }),
            Open::Founding(at) => founding::founding(at).boxed(),
            Open::NewProfile(at) => {
                new_profile::new_profile(at).boxed()
            }
            Open::AddAgent(parent, at) => {
                add_agent::form(parent, at).boxed()
            }
            Open::Model(agent) => model::picker(agent).boxed(),
            Open::Context(hub, anchor) => {
                context::context(hub, anchor).boxed()
            }
            Open::Permissions(agent, anchor) => {
                access::permissions(agent, anchor).boxed()
            }
        },
    )
    .within(overlay(()))
    .boxed()
}
