use bevy::app::App;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::state::state::OnEnter;
use hamlet_core::panels::Mount;
use hamlet_core::ui::theme::ThemeState;

use crate::{chief, hover, sky, world_view};

/// The realm in the window: its panel, the card over its things, the
/// chief's own page and the Sight page.
pub fn plugin(app: &mut App) {
    app.add_plugins((
        world_view::plugin,
        hover::plugin,
        chief::player::plugin,
        sky::page::plugin,
    ))
    // The world has spawned its camera by now.
    .add_systems(
        OnEnter(ThemeState::Ready),
        world_view::attach.before(Mount),
    );
}
