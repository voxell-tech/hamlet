//! The menus in the top bar.

use bevy::app::{App, First, Update};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Commands, Query, Res};
use bevy::ecs::world::World;
use bevy::input::ButtonInput;
use bevy::input::keyboard::KeyCode;
use bevy::input::mouse::MouseButton;
use bevy::math::Rect;
use bevy::ui::{AlignItems, UiRect, UiScale, percent, px};
use bevy::window::Window;
use hamlet_core::fynix::shortcut::{
    Chord, CommandId, CommandSpec, GLOBAL, Scope, ShortcutAppExt,
};
use hamlet_core::fynix::tokens::{MotionTokens, Tone};
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, POPUP, button, frame, label, menu_item,
    overlay, popup, row,
};
use hamlet_core::fynix::{ScopedExt, ViewExt, keyed, style};
use hamlet_core::menus::{MenuItem, MenuItems};
use hamlet_core::overlays::{OverlayAppExt, covered};
use hamlet_core::ui::styles::{ICON, hairline, transparent};
use hamlet_core::ui::theme::HamletTheme;
use hamlet_core::ui::widgets::effects::Underglow;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::widgets::keys::Keys;
use hamlet_core::ui::widgets::platform::DisplayText;
use hamlet_core::ui::widgets::rect_of;
use hamlet_core::ui::{AnyView, Cx, View, with_cx};
use hamlet_society::pick::Taken;

use crate::updates::{self, Updates};
use crate::window;

/// The key that closes the window.
const CLOSE: Chord = Keys::new(KeyCode::KeyQ).primary().chord();

/// Where the item for updates stands among the parts' items.
const UPDATES: u32 = 20;

pub fn plugin(app: &mut App) {
    app.init_resource::<OpenMenu>()
        .init_resource::<Updates>()
        .add_overlay(20, || open_menu().boxed())
        .add_cover(|world| {
            world
                .get_resource::<OpenMenu>()
                .is_some_and(OpenMenu::is_open)
        })
        .add_command(
            CommandSpec {
                id: CommandId("app.close"),
                label: "Close Window",
                scope: GLOBAL,
                run: |world, _| window::quit(world),
                enabled: |_| true,
                repeat: false,
            },
            &[CLOSE],
        )
        .add_systems(Update, light_titles)
        // Before the toolkit closes a popup on Escape this frame.
        .add_systems(First, hold_escape);
}

/// A menu of the top bar. On a title, the menu it opens.
#[derive(Clone, Copy, PartialEq, Component)]
pub enum Menu {
    App,
}

/// The open menu and its title's rect in logical pixels.
#[derive(Resource, Default)]
pub struct OpenMenu(Option<(Menu, Rect)>);

impl OpenMenu {
    pub(crate) fn is_open(&self) -> bool {
        self.0.is_some()
    }

    /// `menu` open under a title at `title`.
    pub fn under(menu: Menu, title: Rect) -> Self {
        Self(Some((menu, title)))
    }
}

/// Holds the world's Escape while a popup is open, or a part has
/// something open over the panels.
pub(crate) fn hold_escape(world: &World, mut commands: Commands) {
    let popup =
        world.try_query::<&Scope>().is_some_and(|mut open| {
            open.iter(world).any(|scope| scope.0 == POPUP)
        });
    let over = popup || covered(world);
    if world
        .get_resource::<Taken>()
        .is_some_and(|taken| taken.over != over)
    {
        commands.queue(move |world: &mut World| {
            world.resource_mut::<Taken>().over = over;
        });
    }
}

/// Closes the open menu, or opens the one whose title is pressed.
fn dismiss(world: &mut World) {
    let was = world.resource_mut::<OpenMenu>().0.take();
    let by_key = world
        .get_resource::<ButtonInput<MouseButton>>()
        .is_some_and(|buttons| !buttons.pressed(MouseButton::Left));
    if by_key {
        return;
    }
    let pointer =
        world.try_query::<&Window>().and_then(|mut windows| {
            windows.iter(world).find_map(Window::cursor_position)
        });
    // In the panels' pixels, as the titles' rects are.
    let Some(pointer) = pointer.map(|at| {
        at / world.get_resource::<UiScale>().map_or(1.0, |s| s.0)
    }) else {
        return;
    };
    let pressed = world
        .try_query::<(Entity, &Menu)>()
        .map(|mut titles| {
            titles
                .iter(world)
                .map(|(title, menu)| (title, *menu))
                .collect::<Vec<_>>()
        })
        .unwrap_or_default()
        .into_iter()
        .find(|(title, _)| {
            rect_of(world, *title)
                .is_some_and(|rect| rect.contains(pointer))
        });
    if let Some((title, menu)) = pressed
        && was.is_none_or(|(open, _)| open != menu)
    {
        open(world, menu, title);
    }
}

fn open(world: &mut World, menu: Menu, title: Entity) {
    let Some(rect) = rect_of(world, title) else {
        return;
    };
    world.resource_mut::<OpenMenu>().0 = Some((menu, rect));
}

/// A menu's title: lettering alone, that brightens under the pointer.
pub fn nav(cx: &mut Cx) {
    style::<HamletTheme>()
        .frame(|f, t| {
            // Clear of its hover fill, so that fades in rather than
            // passing through black.
            f.fill(transparent(t.palette.button_hover))
                .height(percent(100.0))
                .radius(t.space.round)
                .padding(UiRect::axes(
                    px(t.space.title_padding),
                    px(0.0),
                ))
        })
        .label(|l, t| {
            l.tone(Tone::Faint).size(t.text.heading).bold(true)
        })
        .hovered(|s| {
            s.fill(|t: &HamletTheme| t.palette.button_hover)
                .tone(Tone::Body)
        })
        .pressed(|s| {
            s.fill(|t: &HamletTheme| t.palette.selected)
                .tone(Tone::Dim)
        })
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// Highlights a title while its menu is open.
pub(crate) fn light_titles(
    open: Res<OpenMenu>,
    mut titles: Query<(&Menu, &mut Underglow)>,
) {
    for (menu, mut light) in &mut titles {
        let held = open.0.is_some_and(|(shown, _)| shown == *menu);
        if light.held != held {
            light.held = held;
        }
    }
}

/// A menu's title and chevron.
fn title(name: &'static str, menu: Menu) -> impl View {
    button(
        row((
            label(name).wrap(false).tagged(DisplayText),
            glyph(Glyph::Chevron, 10.0).rotation(180.0),
        ))
        .gap(6.0)
        .align(AlignItems::Center),
    )
    .rules(nav)
    .tagged(menu)
    .tagged(Underglow::new(false))
    .on_activate_with(move |world, node| open(world, menu, node))
}

/// The menu titles, for the top bar.
pub fn titles() -> impl View {
    with_cx(|cx| {
        row((title("Hamlet", Menu::App),))
            .gap(0.0)
            .height(px(cx.theme().space.bar))
            .align(AlignItems::Center)
    })
}

/// A menu item: its icon, name and keys.
fn item(
    which: Glyph,
    name: impl Into<String>,
    keys: Option<Chord>,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    let name = name.into();
    with_cx(move |cx| {
        let keys = match keys {
            Some(keys) => Keys::from(keys).view().boxed(),
            None => frame().boxed(),
        };
        menu_item(
            row((
                glyph(which, ICON).tone(Tone::Faint),
                label(name.clone()).wrap(false),
                frame().grow(1.0).min_width(px(16.0)),
                keys,
            ))
            .gap(cx.theme().space.menu_gap)
            .align(AlignItems::Center)
            .width(percent(100.0)),
        )
        .on_activate(move |world| {
            world.resource_mut::<OpenMenu>().0 = None;
            act(world);
        })
    })
    .boxed()
}

/// What the Hamlet menu offers for updates.
#[derive(Clone, PartialEq, Debug)]
enum Updating {
    /// Nothing: this copy does not look for updates.
    Off,
    /// A look for one.
    Check,
    /// A look the chief asked for is on its way.
    Checking,
    /// A release on its way, this whole percent of it fetched.
    Downloading(hamlet_update::Version, u8),
    /// The release found, to take.
    Ready(hamlet_update::Version),
}

impl Updating {
    fn of(world: &World) -> Self {
        let updates = world.resource::<Updates>();
        match (&updates.offer, &updates.fetching) {
            _ if !updates.looking => Self::Off,
            (_, Some((version, percent))) => {
                Self::Downloading(version.clone(), *percent)
            }
            _ if updates.checking || updates.busy => Self::Checking,
            (Some(offer), _) => Self::Ready(offer.version.clone()),
            (None, _) => Self::Check,
        }
    }

    fn item(&self) -> Option<AnyView> {
        Some(match self {
            Self::Off => return None,
            Self::Check => item(
                Glyph::Restore,
                "Check for Updates",
                None,
                updates::check,
            ),
            Self::Checking => item(
                Glyph::Restore,
                "Checking for Updates...",
                None,
                |_| {},
            ),
            Self::Downloading(version, percent) => item(
                Glyph::Restore,
                format!("Downloading {version}: {percent}%"),
                None,
                |_| {},
            ),
            Self::Ready(version) => item(
                Glyph::Rise,
                format!("Update to {version}"),
                None,
                updates::update,
            ),
        })
    }
}

/// The view of an item a part added.
fn added(added: &MenuItem) -> AnyView {
    let act = added.act;
    item(added.glyph, added.name, added.keys, move |world| {
        act(&mut world.commands());
        world.flush();
    })
}

/// The items of `menu`: of the parts' items, those at `shown`.
fn items(
    added_items: &MenuItems,
    menu: Menu,
    shown: &[usize],
    updating: &Updating,
) -> Vec<AnyView> {
    match menu {
        Menu::App => {
            let mut ordered = added_items
                .iter()
                .enumerate()
                .filter(|(at, _)| shown.contains(at))
                .map(|(_, one)| (one.order, added(one)))
                .collect::<Vec<_>>();
            ordered.extend(updating.item().map(|one| (UPDATES, one)));
            ordered.sort_by_key(|(order, _)| *order);
            let mut items = ordered
                .into_iter()
                .map(|(_, one)| one)
                .collect::<Vec<_>>();
            items.push(
                with_cx(|cx| {
                    hairline(cx.theme().palette.hairline)
                        .margin(UiRect::vertical(px(4.0)))
                })
                .boxed(),
            );
            // The server and its agents carry on without the window.
            items.push(item(
                Glyph::Leave,
                "Close Window",
                Some(CLOSE),
                window::quit,
            ));
            items
        }
    }
}

/// The open menu's list, or nothing while none is open.
pub fn open_menu() -> impl View {
    keyed(
        hamlet_core::fynix::derived(|world: &World| {
            (
                world.resource::<OpenMenu>().0,
                world
                    .resource::<MenuItems>()
                    .iter()
                    .enumerate()
                    .filter(|(_, item)| (item.shown)(world))
                    .map(|(at, _)| at)
                    .collect::<Vec<_>>(),
                Updating::of(world),
            )
        })
        .when(hamlet_core::roll::either(
            hamlet_core::roll::either(
                hamlet_core::roll::moved::<OpenMenu>(),
                hamlet_core::roll::moved::<
                    hamlet_core::client::realm::Actions,
                >(),
            ),
            hamlet_core::roll::moved::<Updates>(),
        )),
        |(open, shown, updating)| match open {
            Some((menu, anchor)) => {
                let (anchor, menu, shown, updating) =
                    (*anchor, *menu, shown.clone(), updating.clone());
                with_cx(move |cx| {
                    let items = items(
                        cx.world.resource::<MenuItems>(),
                        menu,
                        &shown,
                        &updating,
                    );
                    popup(anchor, items)
                        .on_dismiss(|world, _| dismiss(world))
                        .min_width(px(cx.theme().space.menu_width))
                })
                .boxed()
            }
            None => frame().boxed(),
        },
    )
    .within(overlay(()))
}
