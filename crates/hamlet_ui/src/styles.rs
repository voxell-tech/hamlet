//! The styles of the buttons and fields, and the view shapes the
//! panels share.

use bevy::color::{Alpha, Color, Mix};
use bevy::ecs::component::Component;
use bevy::ecs::world::World;
use bevy::ui::{
    AlignItems, InteractionDisabled, JustifyContent, Overflow,
    OverflowAxis, PositionType, UiRect, percent, px,
};
use bevy_fynix::scroll::NoEdgeFade;
use bevy_fynix::tokens::{MotionTokens, SurfaceTokens, Tone};
use bevy_fynix::views::{
    self, BehaviorExt, Frame, FrameProps, Label, Stack, TooltipExt,
    column, frame, label, menu_item, row, scroll, tinted_icon,
};
use bevy_fynix::{
    Bevy, Focused, Prop, ScopedExt, Style, ViewExt, ViewSeq, Visual,
    style,
};

use crate::kinds::{chip, inset};
use crate::theme::{HamletTheme, StatusKind, TextSizes};
use crate::widgets::edges::faded;
use crate::widgets::effects::{Underglow, Variant};
use crate::widgets::ellipsis::one_line;
use crate::widgets::icons::{Glyph, glyph};
use crate::widgets::platform::{MonoText, Wraps};
use crate::widgets::spoken::{self, Spoken};
use crate::{AnyView, Cx, View, with_cx};

/// The least height of any button (macOS default control size, 28
/// pt).
pub const CONTROL: f32 = 28.0;

/// `colour` with no opacity: the rest fill of what is bare until the
/// pointer gives it `colour`. A fade from [`Color::NONE`], which is
/// transparent black, passes through grey on a light panel.
pub fn transparent(colour: Color) -> Color {
    colour.with_alpha(0.0)
}

/// The padding inside a text button.
pub fn pad() -> UiRect {
    UiRect::axes(px(14.0), px(0.0))
}

/// A standard button: a fill with the edge of a field, and accent
/// text. It steps up under the pointer and down while pressed, and
/// is only an outline while it cannot be pressed.
pub fn button(cx: &mut Cx) {
    framed_button(cx, Tone::Faint, true);
}

/// A [`button`] whose lettering is dim and plain until the pointer
/// comes, for what is offered without asking to be pressed.
pub fn quiet_button(cx: &mut Cx) {
    framed_button(cx, Tone::Dim, false);
}

/// A button with the edge of a field, lettered in `tone` at rest.
fn framed_button(cx: &mut Cx, tone: Tone, bold: bool) {
    style::<HamletTheme>()
        .frame(|f, t| {
            f.fill(t.palette.button)
                .border(t.space.border)
                .border_color(t.edge())
                .radius(t.space.round)
        })
        .label(move |l, t| l.tone(tone).size(t.text.small).bold(bold))
        .icon(move |i, _| i.tone(tone))
        .hovered(|s| {
            s.frame(|f, t| f.fill(t.palette.button_hover))
                .tone(Tone::Body)
        })
        .pressed(|s| {
            s.frame(|f, t| f.fill(t.pressed())).tone(Tone::Body)
        })
        .when::<InteractionDisabled>(|s| {
            s.frame(|f, t| {
                f.fill(transparent(t.palette.button))
                    .border_color(t.palette.hairline)
            })
            .tone(Tone::Dim)
        })
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// The button for the one action a screen is for: a dark amber fill
/// that brightens under the pointer, and a plain dim plate while it
/// cannot be pressed.
pub fn primary_button(cx: &mut Cx) {
    style::<HamletTheme>()
        .frame(|f, t| {
            f.fill(t.palette.primary_low)
                .border(t.space.border)
                .border_color(t.palette.accent_fill)
                .radius(t.space.round)
        })
        .label(|l, t| {
            l.tone(Tone::Body).size(t.text.small).bold(true)
        })
        .icon(|i, _| i.tone(Tone::Body))
        .hovered(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.primary_low)
                    .border_color(t.palette.accent)
            })
        })
        .pressed(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.primary_low)
                    .border_color(t.palette.mark)
            })
            .tone(Tone::Body)
        })
        .when::<InteractionDisabled>(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.button)
                    .border_color(t.palette.hairline)
            })
            .tone(Tone::Dim)
        })
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// A link back to the page the current one was reached from: an
/// arrow and a name with no fill, dim until the pointer is on it.
pub fn back_link(cx: &mut Cx) {
    style::<HamletTheme>()
        .frame(|f, _| f.fill(Color::NONE))
        .label(|l, t| l.tone(Tone::Dim).size(t.text.small).bold(true))
        .icon(|i, _| i.tone(Tone::Dim))
        .hovered(|s| s.fill(|_| Color::NONE).tone(Tone::Accent))
        .pressed(|s| s.fill(|_| Color::NONE).tone(Tone::Faint))
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// A button of dim words alone, brightening under the pointer and
/// focus.
pub fn text_button(cx: &mut Cx) {
    style::<HamletTheme>()
        .frame(|f, _| f.fill(Color::NONE))
        .tone(Tone::Dim)
        .hovered(|s| s.fill(|_| Color::NONE).tone(Tone::Body))
        .pressed(|s| s.fill(|_| Color::NONE).tone(Tone::Body))
        .when::<Focused>(|s| s.tone(Tone::Body))
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// `look`, with every element in the view drawn at the opacity
/// `opacity` takes from the theme.
fn opaque(
    look: Style<HamletTheme>,
    opacity: fn(&HamletTheme) -> f32,
) -> Style<HamletTheme> {
    look.with(move |cx| {
        cx.set::<Visual>(move |visual, t| visual.opacity(opacity(t)));
    })
}

/// The rules of the work behind a reply: every element in the view
/// at [`HamletTheme::quiet_opacity`], at full strength under the
/// pointer.
pub fn quiet_rules(cx: &mut Cx) {
    opaque(style::<HamletTheme>(), HamletTheme::quiet_opacity)
        .hovered(|s| opaque(s, |_| 1.0))
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// A [`text_button`] faded as [`quiet_rules`] fades, for the work
/// behind a reply, coming up to full strength under the pointer and
/// focus.
pub fn quiet_text_button(cx: &mut Cx) {
    let loud = |s: Style<HamletTheme>| {
        opaque(s.fill(|_| Color::NONE).tone(Tone::Body), |_| 1.0)
    };
    opaque(
        style::<HamletTheme>()
            .frame(|f, _| f.fill(Color::NONE))
            .tone(Tone::Dim),
        HamletTheme::quiet_opacity,
    )
    .hovered(loud)
    .pressed(loud)
    .when::<Focused>(loud)
    .transition(HamletTheme::interact)
    .apply(cx);
}

/// A view before it comes in and after it goes: transparent, at its
/// size.
pub fn hidden(cx: &mut Cx) {
    cx.set::<Visual>(|visual, _| visual.opacity(0.0));
}

/// On a text input whose text was refused, until it is changed.
#[derive(Component)]
pub struct Refused;

/// A text input: darker than the panel, with a quiet border that
/// lightens under the pointer and turns to the accent while it is
/// typed in, or red while its text is [`Refused`].
pub fn text_input(cx: &mut Cx) {
    style::<HamletTheme>()
        .frame(|f, t| {
            f.fill(t.palette.input)
                .border(t.space.border)
                .border_color(t.edge())
                .radius(t.space.round)
        })
        .hovered(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.input).border_color(t.palette.mark)
            })
        })
        .when::<Focused>(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.input)
                    .border_color(t.palette.accent_fill)
            })
        })
        .when::<Refused>(|s| {
            s.frame(|f, t| f.border_color(t.palette.red))
        })
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// A button for what refuses, stops or throws away: a dark red fill
/// and a red border, with a red glow under the pointer.
pub fn danger_button(cx: &mut Cx) {
    style::<HamletTheme>()
        .frame(|f, t| {
            f.fill(t.palette.danger)
                .border(t.space.border)
                .border_color(t.palette.danger_border)
                .radius(t.space.round)
        })
        .label(|l, t| {
            l.tone(Tone::Critical).size(t.text.small).bold(true)
        })
        .icon(|i, _| i.tone(Tone::Critical))
        .hovered(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.danger_hover)
                    .border_color(t.palette.red)
            })
            .tone(Tone::Body)
        })
        .pressed(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.danger_hover)
                    .border_color(t.palette.red)
            })
            .tone(Tone::Critical)
        })
        // As at rest: the pointer over it changes nothing.
        .when::<InteractionDisabled>(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.danger)
                    .border_color(t.palette.danger_border)
            })
            .tone(Tone::Critical)
        })
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// The room left over along a row or a column, taken and given back
/// when there is less than what is inside would like.
pub trait Fills: FrameProps + Sized {
    /// Takes the height left over, and may shrink below its content.
    fn fills_height(self) -> Self {
        self.grow(1.0).min_height(px(0.0))
    }

    /// Takes the width left over, and may shrink below its content.
    fn fills_width(self) -> Self {
        self.grow(1.0).min_width(px(0.0))
    }
}

impl<T: FrameProps> Fills for T {}

/// A column with no gap, for a keyed view to be built under.
pub fn bare() -> Stack<()> {
    column(()).gap(0.0)
}

/// A column with no gap that fills the height, for a keyed view to
/// be built under.
pub fn filling() -> Stack<()> {
    column(()).fills_height().gap(0.0)
}

/// How thick a line drawn in a view is, in pixels: a rule, a guide or
/// a tree's branch.
pub const LINE: f32 = 2.0;

/// The column at a tree's edge that holds every chevron.
pub const CHEVRON: f32 = 14.0;

/// How far each step down a tree is set in.
pub const STEP_IN: f32 = 18.0;

/// The tree lines before a nested row `height` tall.
pub fn guides(
    rails: Vec<bool>,
    last: bool,
    height: f32,
) -> impl View {
    with_cx(move |cx| {
        let colour = cx.theme().palette.hairline;
        let half = height / 2.0;
        let column_of = |top: bool, bottom: bool, across: bool| {
            let bar = |on: bool| {
                frame().width(px(1.0)).height(px(half)).fill(if on {
                    colour
                } else {
                    Color::NONE
                })
            };
            row((
                frame().width(px(CHEVRON / 2.0)),
                column((bar(top), bar(bottom))).gap(0.0),
                column((frame()
                    .width(px(STEP_IN - CHEVRON / 2.0 - 1.0))
                    .height(px(1.0))
                    .fill(if across {
                        colour
                    } else {
                        Color::NONE
                    }),))
                .height(px(height))
                .justify(JustifyContent::Center),
            ))
            .gap(0.0)
            .boxed()
        };
        let mut parts = rails
            .iter()
            .map(|on| column_of(*on, *on, false))
            .collect::<Vec<_>>();
        parts.push(column_of(true, !last, true));
        row(parts).gap(0.0)
    })
}

/// A line [`LINE`] thick, of `colour`.
pub fn hairline(colour: impl Into<Prop<Color>>) -> Frame {
    frame().height(px(LINE)).fill(colour)
}

/// A line between parts side by side, top to bottom.
pub fn upright() -> impl View {
    with_cx(|cx| {
        frame().width(px(LINE)).fill(cx.theme().palette.border)
    })
}

/// How a row of a rail of providers stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum RailRow {
    /// Open to be chosen.
    Plain,
    /// The one chosen: in the accent, on the selected fill.
    Chosen,
    /// As faint as an empty field's words.
    Dimmed,
}

/// A row of a rail of providers that shows `face` alone, centred, and
/// says `name` in its tooltip and to a screen reader; lit under the
/// pointer or the focus, and as `state` says.
pub fn rail_icon(
    face: impl View,
    name: impl Into<String>,
    state: RailRow,
) -> impl View {
    menu_item(face)
        .width(percent(100.0))
        .justify(JustifyContent::Center)
        .padding(UiRect::vertical(px(4.0)))
        .rules(rail_rules(state))
        .told(name)
}

/// `children` in a column `width` wide that scrolls down, as tall as
/// the room it is given and no taller, so a side of a popup scrolls
/// on its own.
pub fn side_scroll(
    width: f32,
    children: impl ViewSeq<Bevy, HamletTheme> + 'static,
) -> Stack<(impl View,)> {
    column((scroll_area(children),))
        .width(px(width))
        .min_height(px(0.0))
}

/// A row of a rail of providers: `face` and `name` on one line, small
/// and bold, lit under the pointer or the focus, and as `state` says.
pub fn rail_item(
    face: impl View,
    name: impl Into<Prop<String>>,
    state: RailRow,
) -> impl View {
    menu_item(
        row((face, one_line(label(name))))
            .gap(8.0)
            .align(AlignItems::Center)
            .width(percent(100.0)),
    )
    .padding(UiRect::horizontal(px(8.0)))
    .rules(rail_rules(state))
}

/// The shared look and interaction of a provider rail's row.
pub fn rail_rules(
    state: RailRow,
) -> impl FnOnce(&mut Cx<'_>) + Send + Sync + 'static {
    let chosen = state == RailRow::Chosen;
    let dimmed = state == RailRow::Dimmed;
    let tone = if chosen { Tone::Accent } else { Tone::Faint };
    style::<HamletTheme>()
        .label(move |l, t| {
            l.size(t.text.small).bold(true).opacity(if dimmed {
                t.hint_opacity()
            } else {
                1.0
            })
        })
        .icon(move |i, t| {
            i.opacity(if dimmed { t.hint_opacity() } else { 1.0 })
        })
        .tone(tone)
        .frame(move |f, t| {
            let f = f.radius(t.space.round);
            if chosen {
                f.fill(t.palette.selected)
            } else {
                f
            }
        })
        .hovered(move |s| {
            if chosen {
                s.tone(Tone::Accent)
            } else {
                s.fill(|t| t.palette.button_hover).tone(Tone::Body)
            }
        })
        .when::<Focused>(|s| {
            s.fill(|t| t.palette.button_hover).tone(Tone::Body)
        })
        .transition(HamletTheme::interact)
        .bundle()
}

/// `children` one under another, as far apart as the parts of a
/// panel.
pub fn parts(
    children: impl ViewSeq<Bevy, HamletTheme> + 'static,
) -> impl View {
    with_cx(move |cx| column(children).gap(cx.theme().space.panel))
}

/// `children` one under another, as far apart as the lines of one
/// part.
pub fn group(
    children: impl ViewSeq<Bevy, HamletTheme> + 'static,
) -> impl View {
    with_cx(move |cx| column(children).gap(cx.theme().space.gap))
}

/// `children` one under another, close together.
pub fn close(
    children: impl ViewSeq<Bevy, HamletTheme> + 'static,
) -> impl View {
    with_cx(move |cx| {
        column(children).gap(cx.theme().space.gap / 2.0)
    })
}

/// `children` side by side, as far apart as a panel's parts are.
pub fn beside(
    children: impl ViewSeq<Bevy, HamletTheme> + 'static,
) -> impl View {
    with_cx(move |cx| {
        row(children)
            .gap(cx.theme().space.section)
            .align(AlignItems::Center)
    })
}

/// `rows` as one list, each padded, a line between each and the
/// next.
pub fn list(rows: Vec<AnyView>) -> impl View {
    with_cx(move |cx| {
        let space = &cx.theme().space;
        let line = cx.theme().palette.hairline;
        let rows = rows
            .into_iter()
            .enumerate()
            .map(|(at, one)| {
                let padded = column((one,))
                    .gap(0.0)
                    .padding(UiRect::vertical(px(space.row_padding)));
                if at == 0 {
                    padded.boxed()
                } else {
                    column((hairline(line), padded)).gap(0.0).boxed()
                }
            })
            .collect::<Vec<_>>();
        column(rows).gap(0.0)
    })
}

/// A command, in monospace at the body size on a block of code the
/// width of its column, wrapping where it is long.
pub fn command_block(text: impl Into<Prop<String>>) -> impl View {
    inset((label(text).tagged(MonoText),))
}

/// `line` on one line, each command in it, between backticks, on a
/// chip, cut short with an ellipsis where it does not fit. A line
/// with none wraps as words do.
pub fn quoted(line: &str) -> AnyView {
    if !line.contains('`') {
        return label(line.to_string()).boxed();
    }
    let parts = line
        .split('`')
        .enumerate()
        .filter(|(_, part)| !part.trim().is_empty())
        .map(|(at, part)| {
            if at % 2 == 1 {
                chip((one_line(label(part.to_string()))
                    .tagged(MonoText),))
                .min_width(px(0.0))
                .boxed()
            } else {
                label(part.trim().to_string()).wrap(false).boxed()
            }
        })
        .collect::<Vec<_>>();
    row(parts)
        .gap(6.0)
        .align(AlignItems::Center)
        .min_width(px(0.0))
        .boxed()
}

/// Small dim words, too short to be a description: a value, or
/// what an empty list says.
pub fn note(text: impl Into<Prop<String>>) -> impl View {
    label(text).rules(note_rules)
}

/// The rules of a note: every label in the view small, not bold and
/// dim.
pub fn note_rules(cx: &mut Cx) {
    style::<HamletTheme>()
        .label(|l, t| {
            l.size(t.text.small).bold(false).tone(Tone::Dim)
        })
        .apply(cx);
}

/// The rules of small words: every label in the view small.
pub fn small_rules(cx: &mut Cx) {
    style::<HamletTheme>()
        .label(|l, t| l.size(t.text.small))
        .apply(cx);
}

/// The rules of a long description: every label in the view small,
/// not bold, dim and wrapping.
pub fn description_rules(cx: &mut Cx) {
    style::<HamletTheme>()
        .label(|l, t| {
            l.size(t.text.small)
                .bold(false)
                .tone(Tone::Dim)
                .wrap(true)
        })
        .apply(cx);
}

/// `text` as a long description, in [`description_rules`].
pub fn description(text: impl Into<Prop<String>>) -> impl View {
    label(text).rules(description_rules)
}

/// The name at the head of a page, or a sentence there such as a
/// session's title.
pub fn title(text: impl Into<Prop<String>>) -> impl View {
    label(text).wrap(false).rules(|cx: &mut Cx| {
        style::<HamletTheme>()
            .label(|l, t| l.size(t.text.title).bold(true))
            .apply(cx);
    })
}

/// The name of a part of a panel: small and bold.
pub fn section(text: impl Into<Prop<String>>) -> impl View {
    label(text).rules(|cx: &mut Cx| {
        style::<HamletTheme>()
            .label(|l, t| {
                l.size(t.text.small).bold(true).tone(Tone::Faint)
            })
            .apply(cx);
    })
}

/// The name on a card, in `tone`: heading size and bold.
pub fn card_name(
    text: impl Into<Prop<String>>,
    tone: Tone,
) -> impl View {
    let text = text.into();
    with_cx(move |cx| {
        label(text)
            .size(cx.theme().text.heading)
            .bold(true)
            .tone(tone)
            .wrap(false)
    })
}

/// The line over a card that waits for the person: small and bold, in
/// `tone`.
pub fn caption(
    text: impl Into<Prop<String>>,
    tone: Tone,
) -> impl View {
    let text = text.into();
    with_cx(move |cx| {
        label(text)
            .size(cx.theme().text.small)
            .bold(true)
            .tone(tone)
    })
}

/// `children` in a column that scrolls, taking the height left, its
/// ends fading where there is more.
pub fn scroll_area(
    children: impl ViewSeq<Bevy, HamletTheme> + 'static,
) -> impl View {
    faded(with_cx(move |cx| {
        // A page scrolls down only: what is too wide is cut at its
        // edge, so its rows shrink to fit.
        scroll(children)
            .overflow(Overflow {
                x: OverflowAxis::Clip,
                y: OverflowAxis::Scroll,
            })
            .with(NoEdgeFade)
            .gap(cx.theme().space.gap)
            .fills_height()
    }))
}

/// `view` centred on the height of a standard button, for a row that
/// sits at its top and holds buttons: a chip, a mark, a note or one
/// line of words then share a middle with them, whatever their own
/// height or the size of the lettering.
pub fn first_line(view: impl View) -> impl View {
    row((view,))
        .min_height(px(CONTROL))
        .align(AlignItems::Center)
        .shrink(0.0)
}

/// The room above words of `size` that sets their first line level
/// with the middle of a standard button, for words that may run to
/// several lines, as [`first_line`] does for one.
pub fn first_line_inset(size: f32) -> UiRect {
    // A line of lettering is a fifth taller than its size.
    UiRect::top(px(((CONTROL - size * 1.2) / 2.0).max(0.0)))
}

/// A button with `text`.
pub fn lettered(
    text: impl Into<Prop<String>>,
) -> impl View + FrameProps {
    views::button(label(text).wrap(false))
        .padding(pad())
        .min_height(px(CONTROL))
}

/// The side of an icon set beside lettering.
pub const ICON: f32 = 14.0;

/// The side of the lettering and marks on a reference chip.
pub const CHIP_TEXT: f32 = 12.0;

/// A dropdown of `options` that writes the index chosen to
/// `selected`, with the chevron every dropdown has.
pub fn pick<S: Into<String>>(
    options: impl IntoIterator<Item = S>,
    selected: bevy_fynix::Binding<usize>,
) -> views::Dropdown {
    views::dropdown(options, selected, Glyph::Chevron.image(ICON))
}

/// The face of a reference chip: `mark`, when there is one, and
/// `name` on the reference fill, round and small.
pub fn reference_chip(
    cx: &mut Cx,
    mark: Option<Glyph>,
    name: String,
) -> impl View + use<> {
    let theme = cx.theme();
    let mut parts = Vec::<AnyView>::new();
    if let Some(mark) = mark {
        parts.push(
            raised(glyph(mark, CHIP_TEXT).tone(Tone::Reference))
                .boxed(),
        );
    }
    parts.push(
        label(name)
            .size(CHIP_TEXT)
            .wrap(false)
            .tone(Tone::Reference)
            .boxed(),
    );
    row(parts)
        .gap(4.0)
        .align(AlignItems::Center)
        .padding(UiRect::axes(px(6.0), px(1.0)))
        .fill(theme.palette.status.info.fill)
        .radius(theme.space.round)
}

/// An icon set a pixel high, on the middle of the lettering beside
/// it.
pub fn raised(mark: impl View + 'static) -> impl View + FrameProps {
    row((mark,)).padding(UiRect::bottom(px(2.0)))
}

/// A heading over a part of a panel, behind its icon.
pub fn heading(which: Glyph, text: impl Into<String>) -> AnyView {
    let text = text.into();
    with_cx(move |cx| {
        row((
            raised(glyph(which, ICON).tone(Tone::Dim)),
            label(text.clone())
                .size(cx.theme().text.heading)
                .bold(true)
                .wrap(false),
        ))
        .gap(6.0)
        .align(AlignItems::Center)
    })
    .boxed()
}

/// A [`heading`] with `end` at the far end of its line.
pub fn heading_line(
    which: Glyph,
    text: &'static str,
    end: AnyView,
) -> AnyView {
    with_cx(move |cx| {
        row((heading(which, text), frame().grow(1.0), end))
            .gap(cx.theme().space.gap)
            .align(AlignItems::Center)
            .width(percent(100.0))
    })
    .boxed()
}

/// The title of a part of a list, as a panel's rail heads its parts.
pub fn part_title(text: String, tone: Tone) -> impl View {
    with_cx(move |cx| {
        label(text.clone())
            .size(cx.theme().text.heading)
            .bold(true)
            .tone(tone)
            .wrap(false)
    })
}

/// An icon before `words`.
pub fn headed(
    mark: impl View + 'static,
    words: impl View + 'static,
) -> impl View + FrameProps {
    row((raised(mark), words))
        .gap(6.0)
        .align(AlignItems::Center)
}

/// A button with an icon before its text.
pub fn marked(
    which: Glyph,
    text: impl Into<Prop<String>>,
) -> impl View + FrameProps {
    marking(which, label(text).wrap(false))
}

/// A [`marked`] button whose text wraps to fit what holds it.
pub fn marked_wrapping(
    which: Glyph,
    text: impl Into<Prop<String>>,
) -> impl View + FrameProps {
    marking(which, label(text).wrap(true)).max_width(percent(100.0))
}

fn marking(which: Glyph, words: Label) -> impl View + FrameProps {
    views::button(headed(glyph(which, ICON), words))
        // Less on the icon's side, which has air of its own.
        .padding(UiRect::new(px(10.0), px(13.0), px(0.0), px(0.0)))
        .min_height(px(CONTROL))
}

/// A status text in the small size, behind its icon, both in
/// `tone`.
pub fn status_label(
    which: Glyph,
    text: impl Into<String>,
    tone: Tone,
) -> impl View {
    status_label_at(which, text.into(), tone, |sizes| sizes.small)
}

fn status_label_at(
    which: Glyph,
    text: String,
    tone: Tone,
    size: fn(&TextSizes) -> f32,
) -> impl View {
    with_cx(move |cx| {
        let size = size(&cx.theme().text);
        row((
            glyph(which, size).tone(tone),
            label(text).size(size).tone(tone).wrap(false),
        ))
        .gap(cx.theme().space.status_icon_gap)
        .align(AlignItems::Center)
    })
}

/// How many sides of its icon wide the lamp of a [`status_icon`] is.
const LAMP_SIDE: f32 = 2.6;

/// The room beside and above a [`status_icon`], in pixels.
pub const STATUS_PAD: (f32, f32) = (3.0, 2.0);

/// The state of something beside its name, as its icon alone in the
/// mark of `kind`, with `words` under the pointer. What is in
/// progress has a small glow under its icon while it lasts.
pub fn status_icon(
    which: Glyph,
    words: impl Into<String>,
    kind: StatusKind,
) -> impl View {
    let words = words.into();
    with_cx(move |cx| {
        let size = cx.theme().text.body;
        status_icon_at(which, words.clone(), kind, size).boxed()
    })
}

/// [`status_icon`] with an icon `size` wide, and a few pixels about
/// it for its lamp.
pub fn status_icon_at(
    which: Glyph,
    words: impl Into<String>,
    kind: StatusKind,
    size: f32,
) -> impl View {
    let words = words.into();
    with_cx(move |_| {
        let (across, down) =
            (size + STATUS_PAD.0 * 2.0, size + STATUS_PAD.1 * 2.0);
        let mark = glyph(which, size).tone(kind.tone());
        let words = words.clone();
        if kind == StatusKind::Warning {
            // The lamp is a square wider than the mark, behind it and
            // out of the layout, so nothing cuts its round glow.
            let side = size * LAMP_SIDE;
            let lamp = frame()
                .position(PositionType::Absolute)
                .inset(UiRect {
                    left: px((across - side) / 2.0),
                    right: px((across - side) / 2.0),
                    top: px((down - side) / 2.0),
                    bottom: px((down - side) / 2.0),
                })
                .tagged(Underglow::lamp());
            row((lamp, mark))
                .padding(UiRect::axes(
                    px(STATUS_PAD.0),
                    px(STATUS_PAD.1),
                ))
                .shrink(0.0)
                .tagged(spoken::picture(words.clone()))
                .tooltip(move || note(words.clone()))
                .boxed()
        } else {
            row((mark,))
                .padding(UiRect::axes(
                    px(STATUS_PAD.0),
                    px(STATUS_PAD.1),
                ))
                .shrink(0.0)
                .tagged(spoken::picture(words.clone()))
                .tooltip(move || note(words.clone()))
                .boxed()
        }
    })
}

/// A solid pill in the hue of `kind`, with an icon and light words:
/// the fate of something that is gone, or a state that has ended.
pub fn status_pill(
    which: Glyph,
    text: impl Into<Prop<String>>,
    kind: StatusKind,
) -> impl View {
    let text = text.into();
    with_cx(move |cx| {
        let theme = cx.theme();
        let size = theme.text.small;
        row((
            glyph(which, size).tone(Tone::OnSolid),
            label(text)
                .size(size)
                .bold(true)
                .tone(Tone::OnSolid)
                .wrap(false),
        ))
        .gap(theme.space.status_icon_gap)
        .align(AlignItems::Center)
        .padding(UiRect::axes(px(8.0), px(2.0)))
        .shrink(0.0)
        .fill(theme.palette.status.get(kind).solid)
        .radius(size + 4.0)
        .boxed()
    })
}

/// The side of the circle of a [`status_summary`].
const SUMMARY_CIRCLE: f32 = 30.0;

/// `which` in a solid circle `size` wide, in the hue of `kind`, with
/// a soft halo of the same hue around it, a fifth of `size` wide.
/// What is in progress is lighter: its open ring in the mark of its
/// hue on one tinted circle, with no solid and no halo.
pub fn status_mark(
    which: Glyph,
    kind: StatusKind,
    size: f32,
) -> impl View {
    with_cx(move |cx| {
        let theme = cx.theme();
        let status = theme.palette.status.get(kind);
        if kind == StatusKind::Warning {
            let outer = size * 1.4;
            return row((
                glyph(which, size * 0.8).tone(Tone::Warning),
            ))
            .width(px(outer))
            .height(px(outer))
            .radius(outer / 2.0)
            .fill(status.fill)
            .shrink(0.0)
            .justify(JustifyContent::Center)
            .align(AlignItems::Center)
            .boxed();
        }
        let circle =
            row((glyph(which, size * 0.55).tone(Tone::OnSolid),))
                .width(px(size))
                .height(px(size))
                .radius(size / 2.0)
                .fill(status.solid)
                .justify(JustifyContent::Center)
                .align(AlignItems::Center);
        let outer = size * 1.4;
        row((circle,))
            .width(px(outer))
            .height(px(outer))
            .radius(outer / 2.0)
            .fill(status.fill)
            .shrink(0.0)
            .justify(JustifyContent::Center)
            .align(AlignItems::Center)
            .boxed()
    })
}

/// The head of an outcome: [`status_mark`] of `which` and `kind`,
/// beside a bold `title` and a dim `line` under it.
pub fn status_summary(
    which: Glyph,
    kind: StatusKind,
    title: impl Into<Prop<String>>,
    line: impl Into<Prop<String>>,
) -> impl View {
    let (title, line) = (title.into(), line.into());
    with_cx(move |cx| {
        let theme = cx.theme();
        let halo = status_mark(which, kind, SUMMARY_CIRCLE);
        let words = column((
            label(title).bold(true),
            label(line).tone(Tone::Dim).size(theme.text.small),
        ))
        .gap(2.0)
        .grow(1.0)
        .min_width(px(0.0));
        row((halo, words))
            .gap(theme.space.gap)
            .align(AlignItems::Center)
    })
}

/// How full something is, as a bar in the hue of `kind` on a neutral
/// track. `fraction` is from 0 to 1.
pub fn progress_bar(fraction: f32, kind: StatusKind) -> impl View {
    with_cx(move |cx| {
        let theme = cx.theme();
        let height = 6.0;
        let fill = frame()
            .width(percent(fraction.clamp(0.0, 1.0) * 100.0))
            .height(percent(100.0))
            .radius(height / 2.0)
            .fill(theme.palette.status.get(kind).mark);
        row((fill,))
            .width(percent(100.0))
            .height(px(height))
            .radius(height / 2.0)
            .fill(theme.palette.button_hover)
    })
}

/// A reference, such as a branch, a folder or an id: a small chip
/// of the info tint with its words in the code face.
pub fn reference(text: impl Into<Prop<String>>) -> impl View {
    let text = text.into();
    with_cx(move |cx| {
        let theme = cx.theme();
        chip((label(text)
            .size(theme.text.small)
            .tone(Tone::Reference)
            .wrap(false)
            .tagged(MonoText),))
        .status(StatusKind::Info)
        .shrink(0.0)
    })
}

/// The rules of a button tinted in the hue of `kind`, as a
/// [`danger_button`] is in red: a plate of its fill, an edge of its
/// mark and words of its ink, glowing under the pointer.
fn tinted_button(cx: &mut Cx, kind: StatusKind) {
    let ink = match kind {
        StatusKind::Success => Tone::SuccessText,
        StatusKind::Merged => Tone::MergedText,
        StatusKind::Warning => Tone::WarningText,
        StatusKind::Danger => Tone::Critical,
        _ => Tone::Reference,
    };
    style::<HamletTheme>()
        .frame(move |f, t| {
            let status = t.palette.status.get(kind);
            f.fill(status.fill)
                .border(t.space.border)
                .border_color(status.mark)
                .radius(t.space.round)
        })
        .label(move |l, t| l.tone(ink).size(t.text.small).bold(true))
        .icon(move |i, _| i.tone(ink))
        .hovered(move |s| {
            s.frame(move |f, t| {
                let status = t.palette.status.get(kind);
                f.fill(status.fill_hover).border_color(status.ink)
            })
        })
        .pressed(move |s| {
            s.frame(move |f, t| {
                let status = t.palette.status.get(kind);
                f.fill(status.fill).border_color(status.ink)
            })
        })
        .when::<InteractionDisabled>(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.button)
                    .border_color(t.palette.hairline)
            })
            .tone(Tone::Dim)
        })
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// The look of a button with the effects of `variant`: its plate,
/// its words and its glow all follow the one choice. A status's
/// colour paints a [`Variant::Tinted`] button: green completes
/// something, purple merges, yellow tries again.
pub fn look(
    variant: Variant,
) -> impl FnOnce(&mut Cx) + Copy + Send + Sync + 'static {
    move |cx| match variant {
        Variant::Primary => primary_button(cx),
        Variant::Danger => danger_button(cx),
        Variant::Text => back_link(cx),
        Variant::Tinted(kind) => tinted_button(cx, kind),
        Variant::Default | Variant::Subtle | Variant::Input => {
            button(cx);
        }
    }
}

/// Sets a button's [`look`] and its effects from one
/// [`Variant`].
pub trait Looks: View + Sized {
    fn variant(self, variant: Variant) -> impl View {
        self.rules(look(variant)).tagged(variant)
    }
}

impl<V: View> Looks for V {}

/// Sets a tooltip of `words` on a view, which a screen reader also
/// reads as: the one name of a button that shows only an icon.
pub trait Tipped: View + Sized {
    fn tip(self, words: &'static str) -> impl View {
        self.tagged(Spoken::new(words)).tooltip(move || note(words))
    }
}

impl<V: View> Tipped for V {}

/// A tooltip and a screen reader's name for a view whose `words` are
/// known only at run time, as a provider's name is.
pub trait Told: View + Sized {
    fn told(self, words: impl Into<String>) -> impl View {
        let words = words.into();
        self.tagged(Spoken::new(words.clone()))
            .tooltip(move || note(words.clone()))
    }
}

impl<V: View> Told for V {}

/// A button in the colour of `kind` with an icon before its text,
/// that runs `act`.
pub fn tinted_action(
    kind: StatusKind,
    which: Glyph,
    text: &'static str,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    acting(which, text, Variant::Tinted(kind), act).boxed()
}

/// Buttons in a row that wraps: in a narrow panel they go on to a
/// line below and are never cut off at its edge.
pub fn buttons(buttons: Vec<AnyView>) -> impl View {
    with_cx(move |cx| {
        row(buttons)
            .gap(cx.theme().space.gap)
            .align(AlignItems::Center)
            .tagged(Wraps)
    })
}

/// One answer of two to a few, as buttons joined in one track, the
/// one at `picked` lit. A press passes the place of its answer to
/// `pick`.
pub fn segmented<F>(
    options: impl IntoIterator<Item = AnyView>,
    picked: usize,
    pick: F,
) -> impl View
where
    F: Fn(&mut World, usize) + Clone + Send + Sync + 'static,
{
    let options = options
        .into_iter()
        .enumerate()
        .map(|(at, content)| {
            let pick = pick.clone();
            views::button(content)
                .rules(segment(at == picked))
                .on_activate(move |world| pick(world, at))
                .boxed()
        })
        .collect::<Vec<_>>();
    with_cx(move |cx| {
        let theme = cx.theme();
        let space = &theme.space;
        // In a row of its own, so it is as wide as its answers.
        row((row(options)
            .gap(space.track_padding)
            .padding(UiRect::all(px(space.track_padding)))
            .fill(theme.palette.input)
            .border(space.border)
            .border_color(theme.palette.mark)
            .radius(space.track_radius)
            .align(AlignItems::Stretch)
            .tagged(Wraps),))
    })
}

/// [`segmented`] with words for its answers.
pub fn segmented_words<F>(
    words: impl IntoIterator<Item = &'static str>,
    picked: usize,
    pick: F,
) -> impl View
where
    F: Fn(&mut World, usize) + Clone + Send + Sync + 'static,
{
    segmented(
        words
            .into_iter()
            .map(|text| label(text).wrap(false).boxed()),
        picked,
        pick,
    )
}

/// The rules of a segment of a [`segmented`] track: a button's
/// plate, and the picked one lit as the primary action is.
fn segment(
    picked: bool,
) -> impl FnOnce(&mut Cx) + Send + Sync + 'static {
    let base = style::<HamletTheme>()
        .label(|l, t| l.size(t.text.small).bold(true))
        .frame(|f, t| {
            // As tall in its track as a lone button is.
            let inside =
                2.0 * (t.space.track_padding + t.space.border);
            f.border(t.space.border)
                .radius(
                    (t.space.track_radius - t.space.track_padding)
                        .max(0.0),
                )
                .min_height(px(CONTROL - inside))
                .padding(UiRect::axes(px(t.space.gap), px(0.0)))
        });
    let rules = if picked {
        base.frame(|f, t| {
            f.fill(t.palette.selected)
                .border_color(t.palette.accent_fill)
        })
        .tone(Tone::Body)
        .icon(|i, _| i.tone(Tone::Body))
        .hovered(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.selected)
                    .border_color(t.palette.accent)
            })
        })
    } else {
        base.frame(|f, t| {
            f.fill(t.palette.button).border_color(t.palette.button)
        })
        .tone(Tone::Faint)
        .icon(|i, _| i.tone(Tone::Faint))
        .hovered(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.button_hover)
                    .border_color(t.palette.mark)
            })
            .tone(Tone::Body)
        })
        .pressed(|s| {
            s.frame(|f, t| {
                f.fill(t.pressed()).border_color(t.palette.mark)
            })
        })
    };
    rules.transition(HamletTheme::interact).bundle()
}

/// The rules of an answer to pick: no fill until the pointer is on
/// it, and the one picked filled and bordered.
pub fn choice(
    picked: bool,
) -> impl FnOnce(&mut Cx) + Send + Sync + 'static {
    let base = style::<HamletTheme>()
        .label(|l, t| l.size(t.text.small).bold(true))
        .frame(|f, t| {
            f.border(t.space.border)
                .radius(t.space.round)
                .min_height(px(t.space.row))
                .padding(UiRect::axes(px(t.space.gap), px(0.0)))
        });
    let rules = if picked {
        base.frame(|f, t| {
            f.fill(t.palette.selected)
                .border_color(t.palette.accent_fill)
        })
        .tone(Tone::Body)
        .hovered(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.selected)
                    .border_color(t.palette.accent)
            })
        })
    } else {
        base.frame(|f, t| {
            f.fill(transparent(t.palette.button_hover))
                .border_color(Color::NONE)
        })
        .tone(Tone::Faint)
        .hovered(|s| {
            s.frame(|f, t| {
                f.fill(t.palette.button_hover)
                    .border_color(Color::NONE)
            })
            .tone(Tone::Body)
        })
        .pressed(|s| {
            s.frame(|f, t| {
                f.fill(t.pressed()).border_color(Color::NONE)
            })
        })
    };
    rules.transition(HamletTheme::interact).bundle()
}

/// A standard button that runs `act`.
pub fn command(
    text: &'static str,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> impl View {
    lettered(text).variant(Variant::Default).on_activate(act)
}

/// The way back to `text`, which `act` takes.
pub fn back(text: &'static str, act: fn(&mut World)) -> impl View {
    marked(Glyph::Back, text)
        .variant(Variant::Text)
        .on_activate(act)
}

/// A button with an icon before its text, with the look and the
/// effects of `variant`, that runs `act`.
fn acting(
    which: Glyph,
    text: &'static str,
    variant: Variant,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> impl View {
    marked(which, text).variant(variant).on_activate(act)
}

/// A small "x" that closes or drops something by running `act`: dim,
/// and red under the pointer, as a dock tab's is.
pub fn close_button(
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> impl View {
    tinted_icon(Glyph::Cross.image(ICON))
        .shrink(0.0)
        .hover(Tone::Critical)
        .tagged(Spoken::new("Close"))
        .on_activate(act)
}

/// A standard button with an icon before its text, that runs `act`.
pub fn action(
    which: Glyph,
    text: &'static str,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    acting(which, text, Variant::Default, act).boxed()
}

/// A "..." button, as tall as a standard one, that runs `act`, with
/// `tip`, what it offers, as its tooltip.
pub fn more_button(
    tip: &'static str,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    icon_button(Glyph::More, tip, act)
}

/// A button of the icon `which` alone, as tall as a standard one,
/// that runs `act`, with `tip`, what it does, as its tooltip.
pub fn icon_button(
    which: Glyph,
    tip: &'static str,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    views::button(glyph(which, ICON))
        .padding(UiRect::axes(px(8.0), px(4.0)))
        .min_height(px(CONTROL))
        .variant(Variant::Default)
        .tip(tip)
        .on_activate(act)
        .boxed()
}

/// An icon `which` alone with no fill or border, that runs `act`,
/// with `tip`, what it does, as its tooltip.
pub fn ghost_icon(
    which: Glyph,
    tip: &'static str,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    views::button(glyph(which, ICON).tone(Tone::Dim))
        .padding(UiRect::all(px(2.0)))
        .variant(Variant::Text)
        .tip(tip)
        .on_activate(act)
        .boxed()
}

/// "More" or "Less" as `word`, with a chevron after it that points
/// down while the rest is hidden and up while `open`, that runs
/// `act`.
pub fn more_toggle(
    word: &'static str,
    open: bool,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    row((views::button(
        row((
            label(word).tone(Tone::Faint).wrap(false),
            glyph(Glyph::Chevron, 12.0)
                .rotation(if open { 0.0 } else { 180.0 })
                .tone(Tone::Faint),
        ))
        .gap(6.0)
        .align(AlignItems::Center),
    )
    .padding(UiRect::axes(px(8.0), px(0.0)))
    .min_height(px(CONTROL))
    .variant(Variant::Text)
    .on_activate(act),))
    .boxed()
}

/// The button for the one action a screen is for, that runs `act`.
pub fn good_action(
    which: Glyph,
    text: &'static str,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    acting(which, text, Variant::Primary, act).boxed()
}

/// A button that refuses, stops or throws away, by running `act`.
pub fn bad_action(
    which: Glyph,
    text: &'static str,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    acting(which, text, Variant::Danger, act).boxed()
}

/// A row of a list that leads somewhere: no fill and no border at
/// rest, and a faint fill under the pointer.
pub fn link_row(cx: &mut Cx) {
    style::<HamletTheme>()
        .frame(|f, t| {
            f.fill(transparent(t.palette.button)).radius(0.0)
        })
        .label(|l, t| {
            l.tone(Tone::Faint).size(t.text.small).bold(true)
        })
        .icon(|i, _| i.tone(Tone::Faint))
        .hovered(|s| {
            s.frame(|f, t| f.fill(t.palette.button)).tone(Tone::Body)
        })
        .pressed(|s| {
            s.frame(|f, t| f.fill(t.pressed())).tone(Tone::Body)
        })
        .transition(HamletTheme::interact)
        .apply(cx);
}

/// A card that leads into a part of something: its name under
/// `mark`, what it holds and a mark that it opens. `act` takes it.
pub fn nav_card(
    mark: impl View + 'static,
    title: &'static str,
    holds: impl Into<Prop<String>>,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    nav_item(mark, title, Some(holds.into()), None, button, act)
        .boxed()
}

/// The same as a row of a list, with no border about it, and what it
/// holds under its name only when given.
pub fn nav_row(
    which: Glyph,
    title: &'static str,
    holds: Option<Prop<String>>,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    nav_item(glyph(which, ICON), title, holds, None, link_row, act)
        .boxed()
}

/// A [`nav_row`] with `now`, the value of what it leads to, dim
/// before its mark, when given.
pub fn valued_row(
    which: Glyph,
    title: &'static str,
    now: Option<Prop<String>>,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> AnyView {
    nav_item(glyph(which, ICON), title, None, now, link_row, act)
        .boxed()
}

fn nav_item(
    mark: impl View + 'static,
    title: &'static str,
    holds: Option<Prop<String>>,
    now: Option<Prop<String>>,
    rules: fn(&mut Cx),
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> impl View {
    with_cx(move |cx| {
        let space = &cx.theme().space;
        let mut named = vec![
            headed(
                mark,
                label(title).wrap(false).rules(|cx: &mut Cx| {
                    style::<HamletTheme>()
                        .label(|l, t| {
                            l.size(t.text.heading).bold(true)
                        })
                        .apply(cx);
                }),
            )
            .boxed(),
        ];
        named.extend(holds.map(|holds| description(holds).boxed()));
        let mut parts = vec![
            column(named)
                .gap(space.gap / 2.0)
                .grow(1.0)
                .min_width(px(0.0))
                .boxed(),
        ];
        parts.extend(now.map(|now| {
            label(now).wrap(false).rules(note_rules).boxed()
        }));
        parts.push(glyph(Glyph::Into, ICON).tone(Tone::Dim).boxed());
        views::button(
            row(parts)
                .gap(space.section)
                .grow(1.0)
                .align(AlignItems::Center),
        )
        .padding(UiRect::axes(
            px(space.card_padding_x),
            px(space.card_padding_y),
        ))
        .rules(rules)
        .tagged(Variant::Default)
        .on_activate(act)
    })
}

/// The parts of something as rows of one list, a hairline between
/// each and the next.
pub fn nav_list(cx: &Cx, items: Vec<AnyView>) -> impl View + use<> {
    let mut rows = Vec::new();
    for item in items {
        if !rows.is_empty() {
            rows.push(hairline(cx.theme().palette.hairline).boxed());
        }
        rows.push(item);
    }
    column(rows).gap(0.0)
}

/// The head of a page: `path`, its [`breadcrumb`], over `name`, its
/// [`title`].
pub fn page_head(path: impl View, name: impl View) -> impl View {
    with_cx(move |cx| {
        column((path, name))
            .gap(cx.theme().space.gap)
            .align(AlignItems::FlexStart)
    })
}

/// Where a page is within a panel that has pages under it: each page
/// above it, from the top, as a [`crumb`], a [`crumb_slash`] after
/// each, and then `current`, the page shown, as a [`crumb_here`]. A
/// press passes `go` the place in `trail` of its page.
pub fn breadcrumb(
    trail: Vec<String>,
    current: impl Into<Prop<String>>,
    go: impl Fn(&mut World, usize) + Clone + Send + Sync + 'static,
) -> impl View {
    let mut parts = Vec::new();
    for (at, text) in trail.into_iter().enumerate() {
        let go = go.clone();
        parts.push(crumb(text, move |world| go(world, at)).boxed());
        parts.push(crumb_slash().boxed());
    }
    parts.push(crumb_here(current).boxed());
    crumbs(parts)
}

/// The parts of a breadcrumb in a row, wrapping in a narrow panel.
pub fn crumbs(parts: Vec<AnyView>) -> impl View {
    with_cx(move |cx| {
        row(parts)
            .gap(cx.theme().space.gap)
            .align(AlignItems::Center)
            .tagged(Wraps)
    })
}

/// A page above the one shown in a breadcrumb, which `act` turns to.
pub fn crumb(
    text: impl Into<Prop<String>>,
    act: impl Fn(&mut World) + Send + Sync + 'static,
) -> impl View {
    views::button(label(text).wrap(false))
        // Bare, so that the path starts at the panel's edge and its
        // parts sit evenly apart.
        .padding(UiRect::all(px(0.0)))
        .variant(Variant::Text)
        .on_activate(act)
}

/// The dim slash between two parts of a breadcrumb.
pub fn crumb_slash() -> impl View {
    label("/").wrap(false).rules(note_rules)
}

/// The page shown, at the end of a breadcrumb.
pub fn crumb_here(text: impl Into<Prop<String>>) -> impl View {
    label(text).wrap(false).rules(|cx: &mut Cx| {
        style::<HamletTheme>()
            .label(|l, t| {
                l.size(t.text.small).bold(true).tone(Tone::Body)
            })
            .apply(cx);
    })
}

/// A card that is pressed whole: its border brightens under the
/// pointer.
pub fn card_button(cx: &mut Cx) {
    card_choice(false)(cx);
}

/// A [`card_button`] that is one answer of several, its border lit
/// while it is the one picked.
pub fn card_choice(
    picked: bool,
) -> impl FnOnce(&mut Cx) + Send + Sync + 'static {
    move |cx| {
        style::<HamletTheme>()
            .frame(move |f, t| {
                // The ring is twice the border, from the padding, so
                // that a card keeps its size as it is picked.
                f.fill(card_fill(t, picked))
                    .border(t.space.border * 2.0)
                    .border_color(if picked {
                        t.palette.accent
                    } else {
                        t.palette.card
                    })
                    .radius(t.space.round_card)
                    .justify(JustifyContent::FlexStart)
                    .align(AlignItems::FlexStart)
                    .padding(UiRect::axes(
                        px(t.space.card_padding_x - t.space.border),
                        px(t.space.card_padding_y - t.space.border),
                    ))
            })
            .hovered(|s| {
                s.frame(move |f, t| {
                    if picked {
                        f.fill(card_fill(t, picked))
                    } else {
                        f.fill(t.palette.button)
                    }
                })
            })
            .pressed(|s| {
                s.frame(move |f, t| {
                    if picked {
                        f.fill(card_fill(t, picked))
                    } else {
                        f.fill(t.palette.button_hover)
                    }
                })
            })
            .transition(HamletTheme::interact)
            .apply(cx);
    }
}

/// How far a picked card's fill is taken toward the glow: a soft
/// wash inside its ring, the same in both modes.
const PICKED_WASH: f32 = 0.12;

/// The fill of a [`card_choice`]: the card's, washed with the glow
/// while it is `picked`.
fn card_fill(theme: &HamletTheme, picked: bool) -> Color {
    let palette = &theme.palette;
    if picked {
        palette.card.mix(&palette.glow, PICKED_WASH)
    } else {
        palette.card
    }
}

/// A ring, filled while it is the one chosen, as a radio button's.
pub fn radio(on: bool) -> impl View {
    with_cx(move |cx| {
        let palette = &cx.theme().palette;
        let dot = frame()
            .width(px(6.0))
            .height(px(6.0))
            .radius(3.0)
            .fill(if on { palette.accent } else { Color::NONE });
        column((dot,))
            .width(px(14.0))
            .height(px(14.0))
            .shrink(0.0)
            .radius(7.0)
            .border(1.5)
            .border_color(if on {
                palette.accent
            } else {
                palette.mark
            })
            .align(AlignItems::Center)
            .justify(JustifyContent::Center)
    })
}

/// A word that marks a state, such as "Edited" or "Default": small
/// dim letters in a neutral capsule with no border, so it does not
/// read as a button. The accent is for what is picked, not for a
/// state.
pub fn pill(text: impl Into<Prop<String>>) -> impl View {
    let text = text.into();
    with_cx(move |cx| {
        let theme = cx.theme();
        row((label(text)
            .size(theme.text.small)
            .bold(true)
            .tone(Tone::Dim)
            .wrap(false),))
        .padding(UiRect::axes(px(8.0), px(2.0)))
        .shrink(0.0)
        .fill(theme.palette.button_hover)
        .radius(theme.text.small + 4.0)
    })
}

#[cfg(test)]
mod tests {
    use bevy::app::App;
    use bevy::ecs::entity::Entity;
    use bevy::ecs::hierarchy::Children;
    use bevy::ui::{ComputedNode, UiGlobalTransform};
    use bevy_fynix::{FynixPlugin, mount};

    use super::*;
    use crate::testing::ui_app;
    use crate::theme::{self, HamletTheme};

    /// The vertical middle of `node`, in physical pixels.
    fn middle(app: &App, node: Entity) -> f32 {
        app.world()
            .get::<UiGlobalTransform>(node)
            .unwrap()
            .translation
            .y
    }

    #[test]
    fn a_chip_and_a_note_share_a_middle_with_a_button_in_a_row_at_its_top()
     {
        let mut app = ui_app(1000, 1.0);
        app.add_plugins(FynixPlugin::<HamletTheme>::default());
        theme::show(app.world_mut(), HamletTheme::designed());
        let held = mount::<HamletTheme>(
            app.world_mut(),
            row((
                first_line(chip((label("Developer Manager"),))),
                first_line(label("Queued").size(11.0)),
                frame().height(px(CONTROL)).width(px(40.0)),
                chip((label("bare"),)),
            ))
            .align(AlignItems::FlexStart),
        );
        for _ in 0..4 {
            app.update();
        }
        let kids = app
            .world()
            .get::<Children>(held)
            .unwrap()
            .iter()
            .copied()
            .collect::<Vec<_>>();
        let button = middle(&app, kids[2]);
        for centred in [kids[0], kids[1]] {
            assert!(
                (middle(&app, centred) - button).abs() < 0.5,
                "a centred view is level with the button"
            );
            let inner =
                app.world().get::<Children>(centred).unwrap()[0];
            assert!((middle(&app, inner) - button).abs() < 0.5);
        }
        let bare = app.world().get::<ComputedNode>(kids[3]).unwrap();
        assert!(bare.size().y < CONTROL);
        assert!(
            (middle(&app, kids[3]) - button).abs() > 1.0,
            "a chip set bare sits above the middle"
        );
    }
}
