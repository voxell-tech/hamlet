//! The root of the window: the top bar, the dock and the foot.

use bevy::app::{App, First, Startup};
use bevy::camera::Camera2d;
use bevy::ecs::entity::Entity;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::on_message;
use bevy::ecs::system::Commands;
use bevy::ecs::world::World;
use bevy::input_focus::tab_navigation::TabGroup;
use bevy::render::view::Msaa;
use bevy::ui::{
    AlignItems, IsDefaultUiCamera, PositionType, UiRect, percent, px,
};
use hamlet_core::fynix::dock::dock;
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, column, frame, row,
};
use hamlet_core::fynix::{ViewExt, derived, every_frame, keyed};
use hamlet_core::overlays::{desks_hidden, overlays, screens};
use hamlet_core::ui::styles::{Fills, hairline};
use hamlet_core::ui::theme::{HamletTheme, ThemeChanged};
use hamlet_core::ui::widgets::platform::Glow;
use hamlet_core::ui::{Cx, View, built};

use crate::{chrome, desk, menu};

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(
        Startup,
        (open, hamlet_settings::models::test_connection),
    )
    // Before anything queues work on the panels it despawns.
    .add_systems(First, rebuild.run_if(on_message::<ThemeChanged>));
}

/// The root the panels are mounted on.
#[derive(Resource)]
struct Panels(Entity);

/// Mounts the views as one tab group.
pub(crate) fn mount(world: &mut World) {
    let root = hamlet_core::ui::rules::mount(world, root());
    world.entity_mut(root).insert(TabGroup::default());
    world.insert_resource(Panels(root));
}

/// Builds the panels again for a new theme.
fn rebuild(world: &mut World) {
    let Some(Panels(root)) = world.remove_resource::<Panels>() else {
        return;
    };
    world.despawn(root);
    mount(world);
}

fn root() -> impl View {
    built(|cx| {
        // The layout, then what floats over it, in the overlays'
        // order.
        let mut parts = vec![layout(cx).boxed()];
        parts.extend(overlays(cx));
        cx.build(
            column(parts)
                // Bevy lays a root out in a grid cell fitted to its
                // content, which measures every text at its narrowest
                // and its widest. An absolute one is as large as the
                // window.
                .position(PositionType::Absolute)
                .width(percent(100.0))
                .height(percent(100.0))
                .min_width(px(0.0))
                .min_height(px(0.0))
                .fill(cx.theme().background())
                .gap(0.0),
        )
    })
}

/// The window's bars and dock, with the parts' screens over the dock.
pub fn layout(cx: &Cx) -> impl View {
    let mut over_dock = vec![dock::<HamletTheme>().boxed()];
    over_dock.extend(screens(cx));
    column((toolbar(cx), column(over_dock).fills_height().gap(0.0)))
        .fills_height()
        .gap(0.0)
}

/// The bar across the top: the menus and the desks.
fn toolbar(cx: &Cx) -> impl View {
    let palette = &cx.theme().palette;
    column((
        row((
            chrome::system_room(),
            menu::titles(),
            keyed(
                derived(desks_hidden).when(every_frame()),
                |shown| {
                    if *shown {
                        frame().boxed()
                    } else {
                        desk::switcher().boxed()
                    }
                },
            )
            .within(
                row(())
                    .gap(0.0)
                    .min_width(px(0.0))
                    .shrink(1.0)
                    .height(percent(100.0)),
            ),
            // The rest of the bar is where the window is held.
            frame()
                .grow(1.0)
                .height(percent(100.0))
                .tagged(chrome::Grip),
            chrome::buttons(),
        ))
        .gap(0.0)
        .align(AlignItems::Center)
        .padding(UiRect::axes(
            px(cx.theme().space.bar_padding),
            px(0.0),
        ))
        .fill(palette.surface)
        .tagged(Glow)
        .tagged(chrome::Grip),
        hairline(palette.border),
    ))
    .gap(0.0)
}

/// The window's own camera. It draws only the panels, which smooth
/// their own edges, so it takes no more samples of them.
fn open(mut commands: Commands) {
    commands.spawn((Camera2d, IsDefaultUiCamera, Msaa::Off));
}
