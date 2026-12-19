//! Dictation in the composer: a microphone button that types what
//! the microphone hears, in the chat it was started in, through a
//! whisper model downloaded on first use. Without the `dictation`
//! feature there is no button.

use bevy::app::App;
use bevy::ecs::entity::Entity;
use hamlet_core::fynix::shortcut::ScopeId;
use hamlet_core::ui::AnyView;

#[cfg(feature = "dictation")]
mod engine;
#[cfg(feature = "dictation")]
mod live;
#[cfg(feature = "dictation")]
mod state;
#[cfg(feature = "dictation")]
pub(crate) mod view;

#[cfg(feature = "dictation")]
pub(crate) fn plugin(app: &mut App) {
    live::plugin(app);
}

#[cfg(not(feature = "dictation"))]
pub(crate) fn plugin(_: &mut App) {}

/// Binds the key that starts and stops dictating in `scope`, a
/// Hub's.
#[cfg(feature = "dictation")]
pub(crate) fn keys(app: &mut App, scope: ScopeId) {
    live::keys(app, scope);
}

#[cfg(not(feature = "dictation"))]
pub(crate) fn keys(_: &mut App, _: ScopeId) {}

/// The microphone's button of `hub`'s composer.
#[cfg(feature = "dictation")]
pub(crate) fn button(hub: Entity) -> Option<AnyView> {
    Some(view::microphone(hub))
}

#[cfg(not(feature = "dictation"))]
pub(crate) fn button(_: Entity) -> Option<AnyView> {
    None
}

/// The line above `hub`'s composer that tells what dictation waits
/// for.
#[cfg(feature = "dictation")]
pub(crate) fn strip(hub: Entity) -> Option<AnyView> {
    Some(view::strip(hub))
}

#[cfg(not(feature = "dictation"))]
pub(crate) fn strip(_: Entity) -> Option<AnyView> {
    None
}
