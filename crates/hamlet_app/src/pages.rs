//! The window's own pages of Settings.

pub mod sight;

use bevy::app::App;

pub fn plugin(app: &mut App) {
    app.add_plugins(sight::plugin);
}
