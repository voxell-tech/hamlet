//! What spares a frame in which no panel changed the work of laying
//! the panels out again. The world moves in every frame beside panels
//! that mostly stand still, and Bevy works them all out anew in each.
//!
//! Bevy's own systems do the work. Here they are only told when to
//! run: whenever anything they read has changed.

use bevy::app::{App, Plugin, PostUpdate};
use bevy::camera::Camera2d;
use bevy::core_pipeline::core_2d::{
    AlphaMask2d, Opaque2d, Transparent2d,
    prepare_core_2d_depth_textures,
};
use bevy::ecs::change_detection::DetectChanges;
use bevy::ecs::entity::{Entity, EntityHashMap};
use bevy::ecs::hierarchy::{ChildOf, Children};
use bevy::ecs::lifecycle::RemovedComponents;
use bevy::ecs::query::{Added, Changed, Or, With};
use bevy::ecs::schedule::common_conditions::not;
use bevy::ecs::schedule::{
    IntoScheduleConfigs, IntoSystemSet, ScheduleCleanupPolicy,
    ScheduleLabel,
};
use bevy::ecs::system::{Commands, Local, Query, Res};
use bevy::ecs::world::World;
use bevy::log::warn;
use bevy::math::Vec2;
use bevy::render::render_phase::{
    ViewBinnedRenderPhases, ViewSortedRenderPhases,
};
use bevy::render::view::ViewDepthStencilTexture;
use bevy::render::{Render, RenderApp, RenderSystems};
use bevy::text::{EmSize, RemSize};
use bevy::ui::update::update_clipping_system;
use bevy::ui::{
    CalculatedClip, ComputedNode, ComputedUiRenderTargetInfo,
    ContentSize, FixedNode, GlobalZIndex, IgnoreScroll, LayoutConfig,
    Node, Outline, OverrideClip, ScrollPosition, UiGlobalTransform,
    UiPlugin, UiSystems, UiTransform, ZIndex, ui_layout_system,
};
use bevy::ui_render::TransparentUi;

/// Has the panels laid out only in the frames that change them.
pub struct StillPlugin;

impl Plugin for StillPlugin {
    fn build(&self, _: &mut App) {}

    // Once Bevy's plugins have added the systems it takes over.
    fn finish(&self, app: &mut App) {
        if !app.is_plugin_added::<UiPlugin>() {
            return;
        }
        let world = app.world_mut();
        if take(world, PostUpdate, ui_layout_system) {
            app.add_systems(
                PostUpdate,
                ui_layout_system
                    .in_set(UiSystems::Layout)
                    .run_if(is_layout_stale),
            );
        }
        let world = app.world_mut();
        if take(world, PostUpdate, update_clipping_system) {
            app.add_systems(
                PostUpdate,
                update_clipping_system
                    .in_set(UiSystems::PostLayout)
                    .run_if(is_clipping_stale),
            );
        }
        app.configure_sets(
            PostUpdate,
            UiSystems::Stack.run_if(is_stack_stale),
        );
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        if take(
            render.world_mut(),
            Render,
            prepare_core_2d_depth_textures,
        ) {
            render.add_systems(
                Render,
                (
                    prepare_core_2d_depth_textures
                        .run_if(needs_depth),
                    drop_depth.run_if(not(needs_depth)),
                )
                    .in_set(RenderSystems::PrepareResources),
            );
        }
    }
}

/// Whether the flat cameras draw sprites, or not even a panel: only
/// the pass for sprites clears a picture that no panel is drawn in.
fn needs_depth(
    opaque: Res<ViewBinnedRenderPhases<Opaque2d>>,
    masked: Res<ViewBinnedRenderPhases<AlphaMask2d>>,
    transparent: Res<ViewSortedRenderPhases<Transparent2d>>,
    panels: Res<ViewSortedRenderPhases<TransparentUi>>,
) -> bool {
    opaque.values().any(|phase| !phase.is_empty())
        || masked.values().any(|phase| !phase.is_empty())
        || transparent.values().any(|phase| !phase.items.is_empty())
        || panels.values().all(|phase| phase.items.is_empty())
}

/// Leaves the flat cameras without a depth texture, which is as large
/// as the window and which panels do not read. Bevy then skips its
/// passes for sprites, and the panels' own pass clears the picture.
fn drop_depth(
    mut commands: Commands,
    cameras: Query<
        Entity,
        (With<Camera2d>, With<ViewDepthStencilTexture>),
    >,
) {
    for camera in &cameras {
        commands.entity(camera).remove::<ViewDepthStencilTexture>();
    }
}

/// Takes `system` out of `schedule`, and says whether it was there.
pub(crate) fn take<M>(
    world: &mut World,
    schedule: impl ScheduleLabel,
    system: impl IntoSystemSet<M>,
) -> bool {
    let taken =
        world.try_schedule_scope(schedule, |world, schedule| {
            // Only a schedule that is built can be taken from.
            schedule.initialize(world)?;
            schedule.remove_systems_in_set(
                system,
                world,
                ScheduleCleanupPolicy::RemoveSystemsOnly,
            )
        });
    match taken {
        Ok(Ok(taken)) => taken > 0,
        Ok(Err(error)) => {
            warn!("the panels are worked out each frame: {error}");
            false
        }
        Err(_) => false,
    }
}

/// Whether anything `ui_layout_system` reads has changed, or what it
/// wrote was written over.
fn is_layout_stale(
    changed: Query<
        (),
        (
            With<Node>,
            Or<(
                Changed<Node>,
                Changed<ContentSize>,
                Changed<EmSize>,
                Changed<ComputedUiRenderTargetInfo>,
                Changed<Children>,
                Changed<ChildOf>,
                Changed<UiTransform>,
                Changed<IgnoreScroll>,
                Changed<Outline>,
                Changed<LayoutConfig>,
                Changed<FixedNode>,
                Changed<ComputedNode>,
                Changed<UiGlobalTransform>,
            )>,
        ),
    >,
    scrolled: Query<
        (Entity, &ScrollPosition),
        (With<Node>, Changed<ScrollPosition>),
    >,
    mut scrolls: Local<EntityHashMap<Vec2>>,
    nodes: Query<(), With<Node>>,
    rem: Res<RemSize>,
    (mut node, mut children, mut parent): (
        RemovedComponents<Node>,
        RemovedComponents<Children>,
        RemovedComponents<ChildOf>,
    ),
    (mut scroll, mut ignore, mut outline, mut config, mut fixed): (
        RemovedComponents<ScrollPosition>,
        RemovedComponents<IgnoreScroll>,
        RemovedComponents<Outline>,
        RemovedComponents<LayoutConfig>,
        RemovedComponents<FixedNode>,
    ),
) -> bool {
    let mut is_scrolled = false;
    for area in scroll.read() {
        is_scrolled |= scrolls.remove(&area).is_some();
    }
    // A list writes where it is scrolled to each frame, moved or not.
    for (area, at) in &scrolled {
        is_scrolled |= scrolls.insert(area, at.0) != Some(at.0);
    }
    rem.is_changed()
        | !changed.is_empty()
        | is_scrolled
        | (node.read().count() > 0)
        // The world's own trees change too.
        | (children.read().filter(|&e| nodes.contains(e)).count() > 0)
        | (parent.read().filter(|&e| nodes.contains(e)).count() > 0)
        | (ignore.read().count() > 0)
        | (outline.read().count() > 0)
        | (config.read().count() > 0)
        | (fixed.read().count() > 0)
}

/// Whether anything `ui_stack_system` reads has changed.
fn is_stack_stale(
    changed: Query<
        (),
        (
            With<Node>,
            Or<(
                Added<Node>,
                Changed<Children>,
                Changed<ChildOf>,
                Changed<ZIndex>,
                Changed<GlobalZIndex>,
            )>,
        ),
    >,
    nodes: Query<(), With<Node>>,
    mut node: RemovedComponents<Node>,
    mut children: RemovedComponents<Children>,
    mut parent: RemovedComponents<ChildOf>,
    mut index: RemovedComponents<ZIndex>,
    mut global: RemovedComponents<GlobalZIndex>,
) -> bool {
    !changed.is_empty()
        | (node.read().count() > 0)
        | (children.read().filter(|&e| nodes.contains(e)).count() > 0)
        | (parent.read().filter(|&e| nodes.contains(e)).count() > 0)
        | (index.read().count() > 0)
        | (global.read().count() > 0)
}

/// Whether anything `update_clipping_system` reads has changed, or
/// what it wrote was written over.
fn is_clipping_stale(
    changed: Query<
        (),
        (
            With<Node>,
            Or<(
                Changed<Node>,
                Changed<ComputedNode>,
                Changed<UiGlobalTransform>,
                Changed<CalculatedClip>,
                Changed<Children>,
                Changed<ChildOf>,
                Changed<OverrideClip>,
                Changed<FixedNode>,
            )>,
        ),
    >,
    nodes: Query<(), With<Node>>,
    mut children: RemovedComponents<Children>,
    mut parent: RemovedComponents<ChildOf>,
    mut clip: RemovedComponents<CalculatedClip>,
    mut over: RemovedComponents<OverrideClip>,
    mut fixed: RemovedComponents<FixedNode>,
) -> bool {
    !changed.is_empty()
        | (children.read().filter(|&e| nodes.contains(e)).count() > 0)
        | (parent.read().filter(|&e| nodes.contains(e)).count() > 0)
        | (clip.read().count() > 0)
        | (over.read().count() > 0)
        | (fixed.read().count() > 0)
}

#[cfg(test)]
mod tests {
    use bevy::ui::{ComputedStackIndex, FlexDirection, Overflow, px};

    use super::*;
    use crate::testing;

    type Laid = Vec<(Vec2, Vec2, Option<CalculatedClip>, u32)>;

    /// A panel that scrolls, holding rows, in an app that works the
    /// panels out each frame or only when they change.
    fn panel(still: bool) -> (App, Entity, Vec<Entity>) {
        let mut app = testing::ui_app(200, 1.0);
        if still {
            app.add_plugins(StillPlugin);
        }
        app.finish();
        let world = app.world_mut();
        let rows = (0..4)
            .map(|_| {
                world
                    .spawn(Node {
                        width: px(40.0),
                        height: px(30.0),
                        flex_shrink: 0.0,
                        ..Node::default()
                    })
                    .id()
            })
            .collect::<Vec<_>>();
        let panel = world
            .spawn((
                Node {
                    width: px(100.0),
                    height: px(50.0),
                    overflow: Overflow::scroll_y(),
                    flex_direction: FlexDirection::Column,
                    ..Node::default()
                },
                ScrollPosition::default(),
            ))
            .add_children(&rows)
            .id();
        (app, panel, rows)
    }

    fn laid(app: &mut App) -> Laid {
        let world = app.world_mut();
        world
            .query::<(
                &ComputedNode,
                &UiGlobalTransform,
                Option<&CalculatedClip>,
                &ComputedStackIndex,
            )>()
            .iter(world)
            .map(|(node, at, clip, index)| {
                (node.size, at.translation, clip.cloned(), index.0)
            })
            .collect()
    }

    #[test]
    fn what_changes_is_laid_out_as_if_in_every_frame() {
        type Edit = fn(&mut World, Entity, &[Entity]);
        let edits: [(&str, Edit); 10] = [
            ("nothing", |_, _, _| {}),
            ("a width", |world, _, rows| {
                world.get_mut::<Node>(rows[1]).unwrap().width =
                    px(70.0);
            }),
            ("a scroll", |world, panel, _| {
                world.get_mut::<ScrollPosition>(panel).unwrap().y =
                    20.0;
            }),
            ("a row gone", |world, _, rows| {
                world.despawn(rows[0]);
            }),
            ("a row moved out", |world, _, rows| {
                world.entity_mut(rows[1]).remove::<ChildOf>();
            }),
            ("an order", |world, _, rows| {
                world.entity_mut(rows[2]).insert(ZIndex(-1));
            }),
            ("a clip lifted", |world, _, rows| {
                world.entity_mut(rows[3]).insert(OverrideClip);
            }),
            ("a clip back", |world, _, rows| {
                world.entity_mut(rows[3]).remove::<OverrideClip>();
            }),
            ("a node written over", |world, _, rows| {
                world
                    .get_mut::<ComputedNode>(rows[3])
                    .unwrap()
                    .size
                    .y = 5.0;
            }),
            ("a scroll gone", |world, panel, _| {
                world.entity_mut(panel).remove::<ScrollPosition>();
            }),
        ];
        let (mut each, panel_each, rows_each) = panel(false);
        let (mut still, panel_still, rows_still) = panel(true);
        for (name, edit) in edits {
            edit(each.world_mut(), panel_each, &rows_each);
            edit(still.world_mut(), panel_still, &rows_still);
            for _ in 0..3 {
                each.update();
                still.update();
            }
            let want = laid(&mut each);
            assert!(want.iter().any(|(size, ..)| size.x > 0.0));
            assert_eq!(want, laid(&mut still), "after {name}");
        }
    }
}
