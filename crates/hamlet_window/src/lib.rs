//! The window's own frame, which the parts plug into: its desks and
//! dock, top bar and menus, pointer, appearance, closing and updates.

pub mod appearance;
pub mod chrome;
pub mod cursor;
pub mod desk;
pub mod dock;
pub mod menu;
pub mod pages;
pub mod root;
mod saving;
mod sounds;
#[cfg(test)]
mod testing;
mod tuning;
mod updates;
pub mod window;

use bevy::app::App;
use bevy::ecs::schedule::{IntoScheduleConfigs, SystemSet};
use bevy::state::state::OnEnter;
use hamlet_core::fynix::FynixPlugin;
use hamlet_core::fynix::dock::DockPlugin;
use hamlet_core::ui::theme::{HamletTheme, ThemeState};

/// Lays the desk shown out and mounts the panels, once the theme is
/// ready.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct Mount;

pub fn plugin(app: &mut App) {
    app.add_plugins((
        FynixPlugin::<HamletTheme>::default(),
        DockPlugin::<HamletTheme>::default(),
        hamlet_core::ui::plugin,
        (
            root::plugin,
            dock::plugin,
            window::plugin,
            saving::plugin,
            chrome::plugin,
            menu::plugin,
            desk::plugin,
        ),
        (
            pages::plugin,
            updates::plugin,
            appearance::plugin,
            tuning::plugin,
            cursor::plugin,
            sounds::plugin,
        ),
    ))
    .add_systems(
        OnEnter(ThemeState::Ready),
        (dock::seed, root::mount).chain().in_set(Mount),
    );
}
