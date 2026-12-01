//! What the realm and the Hub both show: what is picked, the chief's
//! orders, each agent's paint and standing, the chief, the chat the
//! chief works in, and the words for them.

pub mod chat;
pub mod chief;
pub mod orders;
pub mod paints;
pub mod pick;
pub mod selection;
pub mod standing;
pub mod thing_items;
pub mod words;

use bevy::app::App;

/// What the realm and the Hub need before they are added.
pub fn plugin(app: &mut App) {
    app.init_resource::<chief::Talking>()
        .init_resource::<chat::ActiveChat>()
        .add_plugins((
            paints::plugin,
            pick::plugin,
            selection::plugin,
            thing_items::plugin,
        ));
}
