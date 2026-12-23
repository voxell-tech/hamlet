//! Bevy's own plugins, set for a window that stays open all day.

use bevy::render::RenderPlugin;
use bevy::render::settings::{
    InstanceFlags, MemoryHints, WgpuSettings,
};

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
