//! The draft's description: a field of at least three lines that
//! wraps its words, grows with them, and takes a new line on
//! Shift+Enter.

use bevy::ecs::world::World;
use bevy::ui::px;
use bevy_fynix::views::{Enter, FrameProps, Piece, rich_field};
use hamlet_ui::{AnyView, Cx};

use super::Desk;
use crate::bazaar::view::parts::wide;

/// The most lines the field grows to before it scrolls.
const MOST_LINES: usize = 10;

/// The height of three lines and the room about them.
const FEWEST: f32 = 66.0;

/// The description's field, holding what the form has now.
pub(super) fn description() -> AnyView {
    AnyView::new(|cx: &mut Cx| {
        let text = cx
            .world
            .resource::<Desk>()
            .form
            .as_ref()
            .map(|form| form.description.clone())
            .unwrap_or_default();
        let field = rich_field()
            .content([Piece::Text(text)])
            // Enter keeps what is typed; Shift+Enter breaks the line.
            .enter(Enter::Submit)
            .on_submit(|_, _| {})
            .on_change(typed)
            .max_lines(MOST_LINES)
            .min_height(px(FEWEST));
        let view = wide(field);
        cx.build(view)
    })
}

/// Takes in the words the field holds.
fn typed(world: &mut World, pieces: Vec<Piece>) {
    let text = pieces
        .into_iter()
        .filter_map(|piece| match piece {
            Piece::Text(text) => Some(text),
            Piece::Atom(_) => None,
        })
        .collect::<String>();
    if let Some(form) = &mut world.resource_mut::<Desk>().form
        && form.description != text
    {
        form.description = text;
    }
}
