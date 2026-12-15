//! The dock of the gallery: the panels around a picture of the world.

use bevy::ecs::world::World;
use bevy::ui::widget::{ImageNode, NodeImageMode};
use bevy::ui::{percent, px};
use bevy_fynix::AnyView;
use bevy_fynix::dock::{
    DockAreaStyle, DockLeaf, DockRegistry, DockTree, DockWindowKind,
    Edge,
};
use bevy_fynix::views::{FrameProps, column};
use hamlet_app::{hub, layout, menu, panel, settings, terminal};
use hamlet_ui::styles::ICON;
use hamlet_ui::theme::HamletTheme;
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::{Cx, View};

use super::{Scene, Side, Stand, Ui};

/// The picture of the world.
fn world_stand() -> Ui {
    AnyView::new(|cx: &mut Cx| {
        let picture =
            cx.world.get_resource::<Stand>().map(|stand| ImageNode {
                image: stand.0.clone(),
                rect: Some(stand.1),
                image_mode: NodeImageMode::Stretch,
                ..ImageNode::default()
            });
        cx.build(
            column(())
                .grow(1.0)
                .min_width(px(0.0))
                .min_height(px(0.0))
                .width(percent(100.0))
                .with(picture.unwrap_or_default()),
        )
    })
}

pub(super) fn seed_dock(world: &mut World) {
    let scene = *world.resource::<Scene>();
    let mut registry =
        world.resource_mut::<DockRegistry<HamletTheme>>();
    registry.register(
        "world",
        DockWindowKind::new("Realm", world_stand)
            .icon(Glyph::Globe.image(ICON)),
    );
    registry.register("hub", hub::window("hub"));
    registry.register(
        "settings",
        DockWindowKind::new("Settings", || panel(settings::screen()))
            .icon(Glyph::Sliders.image(ICON)),
    );
    if matches!(scene, Scene::Market(_, trade, _) if trade.is_alone())
    {
        // The bazaar's panel alone, or beside the world.
        let side =
            world.get_resource::<Side>().and_then(|side| side.0);
        let window = if side.is_some() { "world" } else { "bazaar" };
        {
            let mut tree = world.resource_mut::<DockTree>();
            let centre = tree.set_root_leaf(
                DockLeaf::new("centre", DockAreaStyle::TabBar)
                    .with_windows(vec![window.into()]),
            );
            if let Some(share) = side
                && let Some((added, _)) =
                    tree.split(centre, Edge::Right, "bazaar".into())
                && let Some(parent) = tree.parent_of(added)
            {
                tree.set_fraction(parent, share);
            }
        }
        return hamlet_app::register_numbered(world);
    }
    let mut tree = world.resource_mut::<DockTree>();
    let centre = tree.set_root_leaf(
        DockLeaf::new("centre", DockAreaStyle::TabBar)
            .with_windows(vec!["world".into()]),
    );
    if let Some((side, _)) =
        tree.split(centre, Edge::Right, "hub".into())
        && let Some(parent) = tree.parent_of(side)
    {
        tree.set_fraction(parent, 0.5);
    }
    if matches!(
        scene,
        Scene::Terminal
            | Scene::TerminalShell
            | Scene::TerminalPanels
            | Scene::TerminalPick
    ) && let Some((low, _)) =
        tree.split(centre, Edge::Bottom, "terminal".into())
        && let Some(parent) = tree.parent_of(low)
    {
        tree.set_fraction(parent, 0.4);
        if scene == Scene::TerminalPanels {
            tree.split(low, Edge::Right, "terminal-2".into());
        }
    }
    hamlet_app::register_numbered(world);
}

/// Opens the Settings tab, or the Agent Bazaar's in its scenes,
/// beside the Hub.
/// After the first update, as the desk lays its own dock out over the
/// seeded one then.
pub(super) fn open_settings(
    world: &mut World,
    mut opened: bevy::ecs::system::Local<bool>,
) {
    let scene = *world.resource::<Scene>();
    let alone = matches!(scene, Scene::Market(_, trade, _) if trade.is_alone());
    if *opened
        || alone
        || !matches!(
            scene,
            Scene::Settings
                | Scene::SettingsModels
                | Scene::SettingsEndpoints
                | Scene::Charter
                | Scene::Workspace
                | Scene::Mcp
                | Scene::Sight
                | Scene::Appearance(_)
                | Scene::Stall(..)
                | Scene::Market(..)
        )
    {
        return;
    }
    *opened = true;
    let mut tree = world.resource_mut::<DockTree>();
    if let Some(side) = tree.find_leaf_with_window("hub") {
        let tab = match scene {
            Scene::Stall(..) | Scene::Market(..) => "bazaar",
            _ => "settings",
        };
        tree.add_tab(side, tab);
    }
}

pub(super) fn panels() -> Ui {
    AnyView::new(|cx: &mut Cx| {
        let panels = shown(cx);
        cx.build(panels)
    })
}

/// The window's panels as the app lays them out.
fn shown(cx: &Cx) -> impl View {
    column((
        layout(cx),
        hamlet_app::toasts::stack(),
        menu::open_menu(),
        terminal::open_menu(),
    ))
    .width(percent(100.0))
    .height(percent(100.0))
    .min_height(px(0.0))
    .fill(cx.theme().background())
    .gap(0.0)
}
