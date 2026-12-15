//! The pieces the desk's pages are made of: a state's pill, a box
//! with its head, a line of a box, a listing's initial and a button
//! that cannot be pressed.

use bevy::ui::{AlignItems, JustifyContent, UiRect, px};
use bevy_fynix::ViewExt;
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{
    BehaviorExt, FrameProps, column, label, row,
};
use hamlet_ui::styles::{
    CONTROL, Fills, hairline, note, pad, pill, status_pill,
};
use hamlet_ui::theme::StatusKind;
use hamlet_ui::widgets::icons::Glyph;
use hamlet_ui::widgets::platform::DisplayText;
use hamlet_ui::{AnyView, Cx};

use crate::bazaar::market::lot::Stage;

/// `stage` as a pill in the hue of what it says.
pub(super) fn state_pill(stage: Stage) -> AnyView {
    let (glyph, kind) = match stage {
        Stage::Draft => (Glyph::Notes, StatusKind::Rest),
        Stage::Unverified => (Glyph::Globe, StatusKind::Info),
        Stage::Checking => (Glyph::Progress, StatusKind::Warning),
        Stage::Verified => (Glyph::Check, StatusKind::Success),
        Stage::Rejected => (Glyph::Cross, StatusKind::Danger),
    };
    status_pill(glyph, stage.words().to_string(), kind).boxed()
}

/// A plain pill, such as a listing's kind.
pub(super) fn plain_pill(words: impl Into<String>) -> AnyView {
    pill(words.into()).boxed()
}

/// A box: its `name` and `aside` in its head, over `body`.
pub(super) fn boxed(
    name: String,
    aside: AnyView,
    body: AnyView,
) -> AnyView {
    AnyView::new(move |cx: &mut Cx| {
        let theme = cx.theme();
        let (edge, fill, round) = (
            theme.palette.hairline,
            theme.palette.card,
            theme.space.round,
        );
        let head = row((
            label(name)
                .size(12.0)
                .bold(true)
                .tone(Tone::Faint)
                .wrap(false)
                .tagged(DisplayText),
            column((aside,)).fills_width().align(AlignItems::FlexEnd),
        ))
        .gap(12.0)
        .align(AlignItems::Center)
        .padding(UiRect::axes(px(12.0), px(9.0)));
        cx.build(
            column((head, hairline(edge), body))
                .gap(0.0)
                .border(1.0)
                .border_color(edge)
                .radius(round)
                .fill(fill)
                .min_width(px(0.0)),
        )
    })
}

/// A box with no head about `body`.
pub(super) fn plain_box(body: AnyView) -> AnyView {
    AnyView::new(move |cx: &mut Cx| {
        let theme = cx.theme();
        let (edge, fill, round) = (
            theme.palette.hairline,
            theme.palette.card,
            theme.space.round,
        );
        cx.build(
            column((body,))
                .border(1.0)
                .border_color(edge)
                .radius(round)
                .fill(fill)
                .min_width(px(0.0)),
        )
    })
}

/// Dim words for the end of a box's head, such as why it is locked.
pub(super) fn aside(words: impl Into<String>) -> AnyView {
    label(words.into())
        .size(11.0)
        .tone(Tone::Faint)
        .tagged(DisplayText)
        .boxed()
}

/// A line of a box: `name`, and `value` at the end of it.
pub(super) fn line(name: &str, value: AnyView) -> AnyView {
    row((
        label(name.to_string()).size(13.0).tone(Tone::Dim),
        column((value,)).fills_width().align(AlignItems::FlexEnd),
    ))
    .gap(16.0)
    .align(AlignItems::Center)
    .padding(UiRect::axes(px(12.0), px(8.0)))
    .boxed()
}

/// `lines` one under another, a hairline between each.
pub(super) fn lines(lines: Vec<AnyView>) -> AnyView {
    AnyView::new(move |cx: &mut Cx| {
        let edge = cx.theme().palette.hairline;
        let mut all = Vec::new();
        for one in lines {
            if !all.is_empty() {
                all.push(hairline(edge).boxed());
            }
            all.push(one);
        }
        cx.build(column(all).gap(0.0))
    })
}

/// Words that may run long, at the end of a line.
pub(super) fn value(words: impl Into<String>) -> AnyView {
    label(words.into()).size(13.0).boxed()
}

/// A tile with the first letter of `name`, `side` pixels a side.
pub(super) fn initial(name: &str, side: f32) -> AnyView {
    let letter = name
        .chars()
        .find(|c| c.is_alphanumeric())
        .map_or('?', |c| c.to_ascii_uppercase())
        .to_string();
    AnyView::new(move |cx: &mut Cx| {
        let theme = cx.theme();
        let (fill, edge, round) = (
            theme.palette.primary_low,
            theme.palette.hairline,
            theme.space.round,
        );
        cx.build(
            column((label(letter)
                .size(side * 0.45)
                .bold(true)
                .tone(Tone::Accent)
                .tagged(DisplayText),))
            .width(px(side))
            .height(px(side))
            .min_width(px(side))
            .justify(JustifyContent::Center)
            .align(AlignItems::Center)
            .fill(fill)
            .border(1.0)
            .border_color(edge)
            .radius(round),
        )
    })
}

/// A button's words in its frame, faint, that does nothing when
/// pressed, with why beside it.
pub(super) fn idle(
    words: &'static str,
    why: Option<&'static str>,
) -> AnyView {
    let plate = AnyView::new(move |cx: &mut Cx| {
        let theme = cx.theme();
        let (small, border, edge, round) = (
            theme.text.small,
            theme.space.border,
            theme.palette.hairline,
            theme.space.round,
        );
        cx.build(
            row((label(words)
                .size(small)
                .bold(true)
                .tone(Tone::Faint)
                .wrap(false)
                .tagged(DisplayText),))
            .padding(pad())
            .min_height(px(CONTROL))
            .align(AlignItems::Center)
            .justify(JustifyContent::Center)
            .border(border)
            .border_color(edge)
            .radius(round)
            .opacity(0.6),
        )
    });
    match why {
        Some(why) => column((plate, note(why))).gap(4.0).boxed(),
        None => plate,
    }
}

/// `body` in a card that cannot be pressed, dimmed.
pub(super) fn dimmed(body: AnyView) -> AnyView {
    AnyView::new(move |cx: &mut Cx| {
        let theme = cx.theme();
        let (fill, edge, border, round) = (
            theme.palette.card,
            theme.palette.hairline,
            theme.space.border,
            theme.space.round_card,
        );
        let across = theme.space.card_padding_x;
        let down = theme.space.card_padding_y;
        cx.build(
            column((body,))
                .grow(1.0)
                .padding(UiRect::axes(px(across), px(down)))
                .fill(fill)
                .border(border)
                .border_color(edge)
                .radius(round)
                .opacity(0.55),
        )
    })
}

/// `cards` in rows of `across`, each as wide as the others.
pub(super) fn grid(cards: Vec<AnyView>, across: usize) -> AnyView {
    let across = across.max(1);
    let mut rows = Vec::new();
    let mut cards = cards.into_iter().peekable();
    while cards.peek().is_some() {
        let cells = (0..across)
            .map(|_| {
                let card = cards
                    .next()
                    .unwrap_or_else(|| column(()).boxed());
                column((card,))
                    .width(px(0.0))
                    .grow(1.0)
                    .align(AlignItems::Stretch)
                    .boxed()
            })
            .collect::<Vec<_>>();
        rows.push(
            row(cells).gap(10.0).align(AlignItems::Stretch).boxed(),
        );
    }
    column(rows).gap(10.0).boxed()
}
