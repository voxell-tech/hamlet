//! The window's own pages of Settings.

pub mod appearance;
mod updates;

use bevy::app::App;

pub fn plugin(app: &mut App) {
    app.add_plugins((appearance::plugin, updates::plugin));
}
