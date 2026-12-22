//! The cursor of a page. The engine tells of a page's cursor only
//! when it changes, and the window draws its pointer from the cursor
//! it finds put on it each frame, so the last cursor of the page is
//! put again each frame the pointer is over a page.

use bevy::app::{App, PostUpdate};
use bevy::ecs::entity::Entity;
use bevy::ecs::query::With;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::system::{Commands, Query, Res, ResMut};
use bevy::picking::hover::HoverMap;
use bevy::picking::pointer::PointerId;
use bevy::window::{CursorIcon, PrimaryWindow, SystemCursorIcon};
use hamlet_core::pointer::AskedCursor;

use super::page::Page;

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Latch>()
        .add_systems(PostUpdate, hold.in_set(AskedCursor));
}

/// The last cursor the engine put on the window while the pointer was
/// over a page.
#[derive(Resource, Default)]
struct Latch(Option<SystemCursorIcon>);

/// What `hold` does: the new latch, and the cursor to put again.
fn settle(
    latch: Option<SystemCursorIcon>,
    over_page: bool,
    shown: Option<SystemCursorIcon>,
) -> (Option<SystemCursorIcon>, Option<SystemCursorIcon>) {
    if !over_page {
        return (None, None);
    }
    match shown {
        // A cursor of the system on the window is the engine's news,
        // as the panels put none over a page.
        Some(icon) => (Some(icon), None),
        None => (latch, latch),
    }
}

/// Puts the page's last cursor again while the pointer is over a
/// page, and lets go of it when the pointer leaves.
fn hold(
    hover: Option<Res<HoverMap>>,
    pages: Query<(), With<Page>>,
    windows: Query<
        (Entity, Option<&CursorIcon>),
        With<PrimaryWindow>,
    >,
    mut latch: ResMut<Latch>,
    mut commands: Commands,
) {
    let over_page = hover
        .as_deref()
        .and_then(|hover| hover.get(&PointerId::Mouse))
        .is_some_and(|hits| {
            hits.keys().any(|hit| pages.contains(*hit))
        });
    for (window, shown) in &windows {
        let shown = match shown {
            Some(CursorIcon::System(icon)) => Some(*icon),
            _ => None,
        };
        let (kept, again) = settle(latch.0, over_page, shown);
        latch.0 = kept;
        if let Some(icon) = again {
            commands
                .entity(window)
                .try_insert(CursorIcon::System(icon));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HAND: SystemCursorIcon = SystemCursorIcon::Pointer;
    const BAR: SystemCursorIcon = SystemCursorIcon::Text;

    #[test]
    fn the_engines_cursor_is_kept_and_put_again() {
        let (latch, again) = settle(None, true, Some(HAND));
        assert_eq!((latch, again), (Some(HAND), None));
        let (latch, again) = settle(latch, true, None);
        assert_eq!((latch, again), (Some(HAND), Some(HAND)));
    }

    #[test]
    fn a_new_cursor_of_the_engine_replaces_the_last() {
        assert_eq!(
            settle(Some(HAND), true, Some(BAR)),
            (Some(BAR), None)
        );
    }

    #[test]
    fn leaving_the_page_lets_go_of_the_cursor() {
        assert_eq!(settle(Some(HAND), false, None), (None, None));
        assert_eq!(
            settle(Some(HAND), false, Some(BAR)),
            (None, None)
        );
    }
}
