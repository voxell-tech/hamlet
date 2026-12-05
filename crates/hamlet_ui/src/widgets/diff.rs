//! The diff: lines marked added or removed, with the changed words
//! inside them, drawn unified or in two columns.

use bevy::color::{Alpha, Color};
use bevy::ui::{AlignItems, JustifyContent, UiRect, percent, px};
use bevy_fynix::ViewExt;
use bevy_fynix::tokens::{TextTokens, Tone};
use bevy_fynix::views::{
    BehaviorExt, FrameProps, Span, column, frame, label, rich, row,
};
use similar::{ChangeTag, TextDiff};

use super::icons::{Glyph, glyph};
use super::platform::MonoText;
use crate::{AnyView, with_cx};

/// What a line does to the file.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiffMark {
    Same,
    Added,
    Removed,
}

/// A run of a line's text, and whether its words changed.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DiffSpan {
    pub text: String,
    pub changed: bool,
}

/// A line with its numbers in the old and the new file, when it has
/// them.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct DiffLine {
    pub mark: DiffMark,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub spans: Vec<DiffSpan>,
}

/// A line, or unchanged lines folded away between two hunks.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum DiffRow {
    Line(DiffLine),
    Gap(u32),
}

/// How the two sides of a diff sit.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DiffLayout {
    Unified,
    Split,
}

struct Raw {
    mark: DiffMark,
    old: Option<u32>,
    new: Option<u32>,
    text: String,
}

/// The rows of a file's two sides, `None` for a side where the file
/// is absent, with `context` unchanged lines around each change.
pub fn file_rows(
    before: Option<&str>,
    after: Option<&str>,
    context: usize,
) -> Vec<DiffRow> {
    let diff = TextDiff::from_lines(
        before.unwrap_or_default(),
        after.unwrap_or_default(),
    );
    let mut rows = Vec::new();
    let mut kept = 0;
    for group in diff.grouped_ops(context) {
        let start =
            group.first().map_or(0, |op| op.old_range().start);
        push_gap(&mut rows, start.saturating_sub(kept));
        kept = group.last().map_or(kept, |op| op.old_range().end);
        let raw = group
            .iter()
            .flat_map(|op| diff.iter_changes(op))
            .map(|change| Raw {
                mark: match change.tag() {
                    ChangeTag::Equal => DiffMark::Same,
                    ChangeTag::Insert => DiffMark::Added,
                    ChangeTag::Delete => DiffMark::Removed,
                },
                old: change.old_index().map(|at| at as u32 + 1),
                new: change.new_index().map(|at| at as u32 + 1),
                text: change
                    .value()
                    .trim_end_matches(['\n', '\r'])
                    .to_string(),
            })
            .collect();
        rows.extend(paired(raw).into_iter().map(DiffRow::Line));
    }
    let total = diff.old_slices().len();
    push_gap(&mut rows, total.saturating_sub(kept));
    rows
}

/// The rows of lines already marked, which carry no numbers.
pub fn marked_rows(
    lines: impl IntoIterator<Item = (DiffMark, String)>,
) -> Vec<DiffRow> {
    let raw = lines
        .into_iter()
        .map(|(mark, text)| Raw {
            mark,
            old: None,
            new: None,
            text,
        })
        .collect();
    paired(raw).into_iter().map(DiffRow::Line).collect()
}

fn push_gap(rows: &mut Vec<DiffRow>, lines: usize) {
    if lines > 0 {
        rows.push(DiffRow::Gap(lines as u32));
    }
}

/// `raw` as lines, the removed and the added lines of a change
/// paired in order to mark their changed words.
fn paired(raw: Vec<Raw>) -> Vec<DiffLine> {
    let mut lines = Vec::with_capacity(raw.len());
    let mut rest = raw.into_iter().peekable();
    while let Some(first) = rest.next() {
        if first.mark != DiffMark::Removed {
            lines.push(plain(first));
            continue;
        }
        let mut removed = vec![first];
        while let Some(more) =
            rest.next_if(|r| r.mark == DiffMark::Removed)
        {
            removed.push(more);
        }
        let mut added = Vec::new();
        while let Some(more) =
            rest.next_if(|r| r.mark == DiffMark::Added)
        {
            added.push(more);
        }
        let mut old =
            removed.into_iter().map(plain).collect::<Vec<_>>();
        let mut new =
            added.into_iter().map(plain).collect::<Vec<_>>();
        for (before, after) in old.iter_mut().zip(new.iter_mut()) {
            words(before, after);
        }
        lines.append(&mut old);
        lines.append(&mut new);
    }
    lines
}

fn plain(raw: Raw) -> DiffLine {
    DiffLine {
        mark: raw.mark,
        old: raw.old,
        new: raw.new,
        spans: vec![DiffSpan {
            text: raw.text,
            changed: false,
        }],
    }
}

/// Marks the words that differ between `before` and `after`.
fn words(before: &mut DiffLine, after: &mut DiffLine) {
    let (a, b) = (text_of(before), text_of(after));
    let diff = TextDiff::from_words(a.as_str(), b.as_str());
    let (mut old, mut new) = (Vec::new(), Vec::new());
    for change in diff.iter_all_changes() {
        let text = change.value();
        match change.tag() {
            ChangeTag::Equal => {
                extend(&mut old, text, false);
                extend(&mut new, text, false);
            }
            ChangeTag::Delete => extend(&mut old, text, true),
            ChangeTag::Insert => extend(&mut new, text, true),
        }
    }
    before.spans = old;
    after.spans = new;
}

fn extend(spans: &mut Vec<DiffSpan>, text: &str, changed: bool) {
    match spans.last_mut() {
        Some(last) if last.changed == changed => {
            last.text.push_str(text);
        }
        _ => spans.push(DiffSpan {
            text: text.to_string(),
            changed,
        }),
    }
}

fn text_of(line: &DiffLine) -> String {
    line.spans.iter().map(|span| span.text.as_str()).collect()
}

/// The opacity of a changed line's fill, and of its changed words'.
const TINT: f32 = 0.12;
const WORDS: f32 = 0.30;

/// The opacity of the filler opposite a missing line.
const FILLER: f32 = 0.06;

/// The width of a character of the mono face, in its size.
const GLYPH_WIDTH: f32 = 0.62;

/// The room between a line's edge and its columns.
const PAD: f32 = 8.0;

#[derive(Clone, Copy)]
struct Ink {
    size: f32,
    added: Color,
    removed: Color,
    accent: Color,
    code: Color,
    filler: Color,
    hairline: Color,
    digits: usize,
}

impl Ink {
    fn fill(&self, mark: DiffMark) -> Color {
        match mark {
            DiffMark::Same => Color::NONE,
            DiffMark::Added => self.added.with_alpha(TINT),
            DiffMark::Removed => self.removed.with_alpha(TINT),
        }
    }

    fn words(&self, mark: DiffMark) -> Color {
        match mark {
            DiffMark::Same => Color::NONE,
            DiffMark::Added => self.added.with_alpha(WORDS),
            DiffMark::Removed => self.removed.with_alpha(WORDS),
        }
    }
}

/// `rows` drawn in `layout`.
pub fn diff_view(rows: Vec<DiffRow>, layout: DiffLayout) -> AnyView {
    with_cx(move |cx| {
        let theme = cx.theme();
        let digits = rows
            .iter()
            .filter_map(|row| match row {
                DiffRow::Line(line) => line.old.max(line.new),
                DiffRow::Gap(_) => None,
            })
            .max()
            .map_or(0, |most| most.to_string().len());
        let ink = Ink {
            size: theme.text.small,
            added: theme.palette.green,
            removed: theme.tone(Tone::Critical),
            accent: theme.tone(Tone::Accent),
            code: theme.tone(Tone::Info),
            filler: theme.palette.text_dim.with_alpha(FILLER),
            hairline: theme.palette.hairline,
            digits,
        };
        let drawn = match layout {
            DiffLayout::Unified => rows
                .iter()
                .map(|row| match row {
                    DiffRow::Line(line) => unified(line, &ink),
                    DiffRow::Gap(lines) => gap(*lines, &ink),
                })
                .collect::<Vec<_>>(),
            DiffLayout::Split => split(&rows)
                .into_iter()
                .map(|pair| match pair {
                    Pair::Gap(lines) => gap(lines, &ink),
                    Pair::Both(old, new) => sides(old, new, &ink),
                })
                .collect(),
        };
        column(drawn).gap(0.0).min_width(px(0.0))
    })
    .boxed()
}

enum Pair {
    Gap(u32),
    Both(Option<DiffLine>, Option<DiffLine>),
}

/// `rows` as lines side by side, a change's removed and added lines
/// paired in order.
fn split(rows: &[DiffRow]) -> Vec<Pair> {
    let mut pairs = Vec::new();
    let mut rest = rows.iter().peekable();
    while let Some(row) = rest.next() {
        let line = match row {
            DiffRow::Gap(lines) => {
                pairs.push(Pair::Gap(*lines));
                continue;
            }
            DiffRow::Line(line) => line,
        };
        if line.mark == DiffMark::Same {
            pairs.push(Pair::Both(
                Some(line.clone()),
                Some(line.clone()),
            ));
            continue;
        }
        let (mut old, mut new) = (Vec::new(), Vec::new());
        match line.mark {
            DiffMark::Removed => old.push(line.clone()),
            _ => new.push(line.clone()),
        }
        while let Some(DiffRow::Line(line)) = rest.peek() {
            let joins = match line.mark {
                DiffMark::Same => false,
                DiffMark::Added => true,
                DiffMark::Removed => new.is_empty(),
            };
            if !joins {
                break;
            }
            match line.mark {
                DiffMark::Removed => old.push(line.clone()),
                _ => new.push(line.clone()),
            }
            rest.next();
        }
        let most = old.len().max(new.len());
        let (mut old, mut new) = (old.into_iter(), new.into_iter());
        for _ in 0..most {
            pairs.push(Pair::Both(old.next(), new.next()));
        }
    }
    pairs
}

/// The number column of `at`, or nothing when lines carry none.
fn number(
    at: Option<u32>,
    ink: &Ink,
    shown: bool,
) -> Option<AnyView> {
    if !shown {
        return None;
    }
    let text = at.map(|at| at.to_string()).unwrap_or_default();
    Some(
        row((label(text)
            .size(ink.size)
            .tone(Tone::Faint)
            .wrap(false)
            .tagged(MonoText),))
        .width(px(ink.digits as f32 * ink.size * GLYPH_WIDTH))
        .shrink(0.0)
        .justify(JustifyContent::FlexEnd)
        .boxed(),
    )
}

fn text(line: &DiffLine, ink: &Ink) -> AnyView {
    row((rich(spans(line, ink))
        .size(ink.size)
        .tone(Tone::Body)
        .tagged(MonoText),))
    .grow(1.0)
    .min_width(px(0.0))
    .boxed()
}

/// The text of `line` in spans: changed words on a stronger fill, a
/// heading in the accent, code in its own colour.
fn spans(line: &DiffLine, ink: &Ink) -> Vec<Span> {
    let heading = text_of(line).starts_with('#');
    let mut out = Vec::new();
    let mut code = false;
    for part in &line.spans {
        let mut piece = String::new();
        let mut flush = |piece: &mut String, code: bool| {
            if piece.is_empty() {
                return;
            }
            let mut span = Span::new(std::mem::take(piece));
            if heading {
                span = span.color(ink.accent).bold();
            } else if code {
                span = span.color(ink.code);
            }
            if part.changed {
                span = span.background(ink.words(line.mark));
            }
            out.push(span);
        };
        for c in part.text.chars() {
            match (c, code) {
                ('`', true) => {
                    piece.push(c);
                    flush(&mut piece, true);
                    code = false;
                }
                ('`', false) => {
                    flush(&mut piece, false);
                    piece.push(c);
                    code = true;
                }
                _ => piece.push(c),
            }
        }
        flush(&mut piece, code);
    }
    if out.is_empty() {
        out.push(Span::new(""));
    }
    out
}

fn unified(line: &DiffLine, ink: &Ink) -> AnyView {
    let numbered = ink.digits > 0;
    let sign = match line.mark {
        DiffMark::Same => " ",
        DiffMark::Added => "+",
        DiffMark::Removed => "-",
    };
    let mut parts = Vec::new();
    parts.extend(number(line.old, ink, numbered));
    parts.extend(number(line.new, ink, numbered));
    parts.push(
        row((label(sign)
            .size(ink.size)
            .tone(Tone::Faint)
            .wrap(false)
            .tagged(MonoText),))
        .width(px(ink.size * GLYPH_WIDTH))
        .shrink(0.0)
        .justify(JustifyContent::Center)
        .boxed(),
    );
    parts.push(text(line, ink));
    row(parts)
        .gap(PAD)
        .align(AlignItems::Stretch)
        .min_width(px(0.0))
        .padding(UiRect::horizontal(px(PAD)))
        .fill(ink.fill(line.mark))
        .boxed()
}

fn gap(lines: u32, ink: &Ink) -> AnyView {
    row((
        glyph(Glyph::Unfold, ink.size).tone(Tone::Faint),
        label(format!("{lines} unchanged lines"))
            .size(ink.size)
            .tone(Tone::Faint)
            .wrap(false),
    ))
    .gap(6.0)
    .align(AlignItems::Center)
    .justify(JustifyContent::Center)
    .padding(UiRect::vertical(px(2.0)))
    .boxed()
}

/// One row of a split diff: the old line on the left, the new on the
/// right, and a filler opposite a missing line.
fn sides(
    old: Option<DiffLine>,
    new: Option<DiffLine>,
    ink: &Ink,
) -> AnyView {
    let half = |line: Option<DiffLine>, left: bool| -> AnyView {
        let Some(line) = line else {
            return frame()
                .width(percent(50.0))
                .grow(1.0)
                .fill(ink.filler)
                .boxed();
        };
        let mut parts = Vec::new();
        let at = if left { line.old } else { line.new };
        parts.extend(number(at, ink, ink.digits > 0));
        parts.push(text(&line, ink));
        row(parts)
            .gap(PAD)
            .align(AlignItems::Stretch)
            .width(percent(50.0))
            .grow(1.0)
            .min_width(px(0.0))
            .padding(UiRect::horizontal(px(PAD)))
            .fill(ink.fill(line.mark))
            .boxed()
    };
    row((
        half(old, true),
        frame().width(px(1.0)).shrink(0.0).fill(ink.hairline),
        half(new, false),
    ))
    .gap(0.0)
    .align(AlignItems::Stretch)
    .min_width(px(0.0))
    .boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_changed_words_follow_the_edit() {
        let rows = file_rows(
            Some("a\nb\nc\nd\ne\nf\ng\nh\nthe old word\n"),
            Some("a\nb\nc\nd\ne\nf\ng\nh\nthe new word\n"),
            1,
        );
        let DiffRow::Gap(7) = rows[0] else {
            panic!("expected a gap of seven: {rows:?}");
        };
        let DiffRow::Line(removed) = &rows[2] else {
            panic!("expected a line");
        };
        let DiffRow::Line(added) = &rows[3] else {
            panic!("expected a line");
        };
        assert_eq!((removed.old, removed.new), (Some(9), None));
        assert_eq!((added.old, added.new), (None, Some(9)));
        assert!(
            removed
                .spans
                .iter()
                .any(|s| s.changed && s.text == "old")
        );
        assert!(
            added.spans.iter().any(|s| s.changed && s.text == "new")
        );
    }
}
