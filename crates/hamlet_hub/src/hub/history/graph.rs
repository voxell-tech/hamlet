//! The graph's cells and the marks beside a commit: its versions, the
//! branches at it and the agents pinned there.

use bevy::color::Color;
use bevy::ui::{
    AlignItems, BorderRadius, Overflow, PositionType, UiRect, Val, px,
};
use hamlet_core::fynix::ViewExt;
use hamlet_core::fynix::tokens::Tone;
use hamlet_core::fynix::views::{
    FrameProps, Span, column, frame, label, rich, row,
};
use hamlet_core::ui::theme::HamletTheme;
use hamlet_core::ui::widgets::icons::{Glyph, glyph};
use hamlet_core::ui::{AnyView, View, with_cx};

use super::lanes::{Cell, Dot, GraphRow, Owner, Piece};

/// The width of a column of the graph, and the height of its rows.
const CELL: f32 = 14.0;
pub(super) const ROW: f32 = 28.0;

/// The width of a line, the radius of its turns, and the sides of a
/// commit's dot and of a merge's ring.
const STROKE: f32 = 2.0;
const TURN: f32 = 6.0;
const DOT: f32 = 9.0;
const RING: f32 = 11.0;

/// The colour of `owner`'s line, the agents of the profile being
/// `agents` in their order.
pub(super) fn line_colour(
    theme: &HamletTheme,
    owner: Owner,
    agents: &[hamlet_core::protocol::client::AgentId],
) -> Color {
    match owner {
        Owner::Main => theme.palette.text,
        Owner::Agent(agent) => agents
            .iter()
            .position(|of| *of == agent)
            .map_or(theme.palette.mark, |at| theme.lane(at)),
        Owner::Gone => theme.palette.mark,
    }
}

/// The cells of `row`, coloured by whose lines they are.
pub(super) fn cells(
    row_of: GraphRow,
    agents: Vec<hamlet_core::protocol::client::AgentId>,
) -> AnyView {
    with_cx(move |cx| {
        let theme = cx.theme();
        let colour = |owner| line_colour(theme, owner, &agents);
        let cells = row_of
            .cells
            .iter()
            .map(|cell| one_cell(theme, cell, &colour))
            .collect::<Vec<_>>();
        row(cells).gap(0.0).shrink(0.0)
    })
    .boxed()
}

fn one_cell(
    theme: &HamletTheme,
    cell: &Cell,
    colour: &impl Fn(Owner) -> Color,
) -> AnyView {
    let mut parts = cell
        .pieces
        .iter()
        .map(|(piece, owner)| stroke(*piece, colour(*owner)))
        .collect::<Vec<_>>();
    if let Some((dot, owner)) = cell.dot {
        parts.push(match dot {
            Dot::Commit => placed(
                (CELL - DOT) / 2.0,
                (ROW - DOT) / 2.0,
                frame()
                    .width(px(DOT))
                    .height(px(DOT))
                    .radius(DOT / 2.0)
                    .fill(colour(owner)),
            ),
            Dot::Merge => placed(
                (CELL - RING) / 2.0,
                (ROW - RING) / 2.0,
                frame()
                    .width(px(RING))
                    .height(px(RING))
                    .radius(RING / 2.0)
                    .fill(theme.palette.surface)
                    .border(STROKE)
                    .border_color(theme.palette.status.merged.mark),
            ),
        });
    }
    column(parts)
        .width(px(CELL))
        .height(px(ROW))
        .shrink(0.0)
        .overflow(Overflow::clip())
        .boxed()
}

/// `view` placed at `left` and `top` in its cell.
fn placed(
    left: f32,
    top: f32,
    view: impl FrameProps + View,
) -> AnyView {
    view.position(PositionType::Absolute)
        .inset(UiRect {
            left: px(left),
            top: px(top),
            right: Val::Auto,
            bottom: Val::Auto,
        })
        .boxed()
}

/// `piece` in `colour`. A turn is a box with one rounded corner in
/// the cell, its other edges past the cell's and clipped.
fn stroke(piece: Piece, colour: Color) -> AnyView {
    let (middle_x, middle_y) = (CELL / 2.0, ROW / 2.0);
    let half = STROKE / 2.0;
    let bar = |left, top, width, height| {
        placed(
            left,
            top,
            frame().width(px(width)).height(px(height)).fill(colour),
        )
    };
    let turn = |left, top, corners| {
        placed(
            left,
            top,
            frame()
                .width(px(CELL))
                .height(px(ROW))
                .border(STROKE)
                .border_color(colour)
                .corners(corners),
        )
    };
    let corner = |at: fn(Val) -> BorderRadius| at(px(TURN));
    match piece {
        Piece::Up => bar(middle_x - half, 0.0, STROKE, middle_y),
        Piece::Down => {
            bar(middle_x - half, middle_y, STROKE, middle_y)
        }
        Piece::Across => bar(0.0, middle_y - half, CELL, STROKE),
        Piece::Left => bar(0.0, middle_y - half, middle_x, STROKE),
        Piece::Right => {
            bar(middle_x, middle_y - half, middle_x, STROKE)
        }
        Piece::LeftBottom => turn(
            middle_x + half - CELL,
            middle_y - half,
            corner(BorderRadius::top_right),
        ),
        Piece::RightBottom => turn(
            middle_x - half,
            middle_y - half,
            corner(BorderRadius::top_left),
        ),
        Piece::TopLeft => turn(
            middle_x + half - CELL,
            middle_y + half - ROW,
            corner(BorderRadius::bottom_right),
        ),
        Piece::TopRight => turn(
            middle_x - half,
            middle_y + half - ROW,
            corner(BorderRadius::bottom_left),
        ),
    }
}

/// A mark beside a commit's title.
#[derive(Clone, PartialEq, Debug)]
pub(super) enum Tag {
    Version(String),
    /// An agent pinned at the commit.
    Pin(String),
    Main,
    /// An agent's branch tip, and how many of its commits `main`
    /// lacks.
    Branch {
        name: String,
        owner: Owner,
        ahead: usize,
    },
}

/// `tag` as a small capsule, the profile's agents being `agents`.
pub(super) fn tag(
    tag: Tag,
    agents: Vec<hamlet_core::protocol::client::AgentId>,
) -> AnyView {
    with_cx(move |cx| {
        let theme = cx.theme();
        let size = theme.text.small;
        let info = theme.palette.status.info;
        let capsule =
            |parts: Vec<AnyView>, edge: Color, fill: Color| {
                row(parts)
                    .gap(3.0)
                    .align(AlignItems::Center)
                    .padding(UiRect::axes(px(5.0), px(0.0)))
                    .border(1.0)
                    .border_color(edge)
                    .fill(fill)
                    .radius(4.0)
                    .shrink(0.0)
                    .boxed()
            };
        let words = |text: String, tone: Tone| {
            label(text).size(size).tone(tone).wrap(false).boxed()
        };
        match &tag {
            Tag::Version(name) => capsule(
                vec![
                    glyph(Glyph::Tag, size).tone(Tone::Info).boxed(),
                    words(name.clone(), Tone::Info),
                ],
                info.mark,
                info.fill,
            ),
            Tag::Pin(name) => capsule(
                vec![
                    glyph(Glyph::Pinned, size)
                        .tone(Tone::Info)
                        .boxed(),
                    words(name.clone(), Tone::Info),
                ],
                info.mark,
                Color::NONE,
            ),
            Tag::Main => capsule(
                vec![words("main".into(), Tone::Dim)],
                theme.palette.mark,
                Color::NONE,
            ),
            Tag::Branch { name, owner, ahead } => {
                let colour = line_colour(theme, *owner, &agents);
                let mut parts = vec![
                    rich(vec![Span::new(name.clone()).color(colour)])
                        .size(size)
                        .wrap(false)
                        .boxed(),
                ];
                if *ahead > 0 {
                    parts.push(
                        glyph(Glyph::Ahead, size)
                            .tone(Tone::Attention)
                            .boxed(),
                    );
                    parts.push(words(
                        ahead.to_string(),
                        Tone::Attention,
                    ));
                }
                capsule(parts, colour, Color::NONE)
            }
        }
    })
    .boxed()
}
