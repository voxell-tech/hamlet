//! Bevy's own plugins, set for a window that stays open all day.

use bevy::app::{App, Plugin, TaskPoolOptions, TaskPoolPlugin};
use bevy::core_pipeline::{Core2d, Core3d};
use bevy::ecs::schedule::{
    ScheduleLabel, Schedules, SingleThreadedExecutor,
};
use bevy::render::renderer::RenderGraph;
use bevy::render::settings::{
    InstanceFlags, MemoryHints, WgpuSettings,
};
use bevy::render::{ExtractSchedule, RenderApp, RenderPlugin};

/// The renderer, without wgpu's check of each indirect draw: only the
/// app's own shaders write their arguments, and each check is a pass
/// of its own.
pub fn render_plugin() -> RenderPlugin {
    let mut settings = WgpuSettings {
        memory_hints: MemoryHints::MemoryUsage,
        ..WgpuSettings::default()
    };
    // On DX12 wgpu gives a draw its first vertex and instance in the
    // same pass, so there it stays.
    if cfg!(not(windows)) {
        settings
            .instance_flags
            .remove(InstanceFlags::VALIDATION_INDIRECT_CALL);
    }
    RenderPlugin {
        render_creation: settings.into(),
        ..RenderPlugin::default()
    }
}

/// Bevy's task pools, with one thread for what a frame runs beside
/// the main and the render thread. The pools of the world's building
/// and of files keep their size.
pub fn task_pools() -> TaskPoolPlugin {
    let mut options = TaskPoolOptions::default();
    options.compute.max_threads = 1;
    TaskPoolPlugin {
        task_pool_options: options,
    }
}

/// Runs the systems of a frame one after another. Most take
/// microseconds, far less than it takes to wake a thread for each,
/// and the main world and the renderer still run beside each other.
pub struct InTurn;

impl Plugin for InTurn {
    fn build(&self, _: &mut App) {}

    // Once every plugin has added its schedules.
    fn finish(&self, app: &mut App) {
        for (_, schedule) in
            app.world_mut().resource_mut::<Schedules>().iter_mut()
        {
            schedule.set_executor(SingleThreadedExecutor::new());
        }
        let Some(render) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        // `Render` is left as it is: from the render thread it hands
        // the main thread the making of a window's surface.
        for label in [
            ExtractSchedule.intern(),
            RenderGraph.intern(),
            Core2d.intern(),
            Core3d.intern(),
        ] {
            render.edit_schedule(label, |schedule| {
                schedule.set_executor(SingleThreadedExecutor::new());
            });
        }
    }
}
