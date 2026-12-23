//! Hamlet's widget kit: the theme, the styles and the widgets the
//! panels are built from, on fynix. It holds no panels and reads no
//! client state; the window in `hamlet_app` does.

pub mod fields;
pub mod frames;
pub mod kinds;
pub mod markdown;
pub mod nodes;
pub mod points;
pub mod rules;
pub mod still;
pub mod styles;
pub mod theme;
pub mod widgets;

#[cfg(test)]
mod testing;

use bevy::app::App;
use bevy::ecs::entity::Entity;
use bevy_fynix::Bevy;

use self::theme::HamletTheme;

/// The theme, the widgets, the fields and Markdown.
pub fn plugin(app: &mut App) {
    app.add_plugins((
        frames::plugin,
        theme::plugin,
        widgets::plugin,
        fields::plugin,
        markdown::plugin,
        still::StillPlugin,
        points::PointsPlugin,
    ));
}

/// The context a view is built in.
pub type Cx<'a> = bevy_fynix::Cx<'a, Bevy, HamletTheme>;

/// A view, its type erased.
pub type AnyView = bevy_fynix::AnyView<Bevy, HamletTheme>;

/// A view. A trait of its own until Rust has trait aliases.
pub trait View:
    bevy_fynix::View<Bevy, HamletTheme> + 'static
{
}

impl<V: bevy_fynix::View<Bevy, HamletTheme> + 'static> View for V {}

/// A view built by a closure, with the context in hand.
pub struct Built<F>(F);

impl<F> bevy_fynix::View<Bevy, HamletTheme> for Built<F>
where
    F: FnOnce(&mut Cx) -> Entity,
{
    fn build(self, cx: &mut Cx<'_>) -> Entity {
        (self.0)(cx)
    }
}

/// The view `build` makes with the context in hand, written in
/// place.
pub fn built(
    build: impl FnOnce(&mut Cx) -> Entity + 'static,
) -> impl View {
    Built(build)
}

/// The view `make` returns with the context in hand, for one made
/// where there is none, as in a `keyed` view.
pub fn with_cx<V: View>(
    make: impl FnOnce(&Cx) -> V + 'static,
) -> impl View {
    built(move |cx| {
        let view = make(cx);
        cx.build(view)
    })
}
