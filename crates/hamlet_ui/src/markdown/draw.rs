//! Markdown drawn: a view for each block.

use std::sync::Arc;

use bevy::color::Color;
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::{ChildOf, Children};
use bevy::ecs::world::World;
use bevy::text::{
    FontSize, FontSource, FontStyle, FontWeight, LineHeight,
    Strikethrough, TextBackgroundColor, TextColor, TextFont,
    TextSpan, Underline,
};
use bevy::ui::{
    AlignItems, Display, FlexDirection, JustifyContent,
    MaxTrackSizingFunction, MinTrackSizingFunction, Node,
    RepeatedGridTrack, UiRect, percent, px,
};
use bevy::window::SystemCursorIcon;
use bevy_fynix::tokens::{TextTokens, Tone};
use bevy_fynix::views::{
    Atom, BehaviorExt, FrameProps, ItalicFaces, LineColor,
    Span as Run, column, frame, label, rich as runs, row,
};
use bevy_fynix::{
    EntityCursor, ScopedExt, Signal, ViewExt, derived, each, keyed,
    resource,
};

use super::chips::seed;
use super::parse::{parse, plain};
use super::{
    AgentLinks, Align, Anchor, Area, Block, IsAddress, Kind, Marker,
    PathLinks, PictureView, Row, Span, Style, Target, WholeWords,
    is_address_in,
};
use crate::kinds::inset;
use crate::styles::{Fills, bare, small_rules};
use crate::theme::Palette;
use crate::widgets::platform::{Mono, MonoText};
use crate::{AnyView, Cx, View};

/// `blocks` set as growing words: no link on a trailing path or
/// address, which may still grow.
pub fn unsettle(blocks: &mut [Arc<Block>]) {
    let spans = match blocks
        .last_mut()
        .map(|block| &mut Arc::make_mut(block).kind)
    {
        Some(Kind::Paragraph(spans) | Kind::Heading(_, spans)) => {
            spans
        }
        Some(Kind::Table { rows, .. }) => {
            match rows.last_mut().and_then(|row| row.last_mut()) {
                Some(cell) => cell,
                None => return,
            }
        }
        _ => return,
    };
    if let Some(last) = spans.last_mut()
        && matches!(
            last.link,
            Some(Target::Path(_) | Target::Agent(_))
        )
    {
        last.link = None;
    }
}

/// The quote bars and list levels drawn, however deep a block sits.
const DEEPEST: u8 = 6;

/// The width of a list level, which a marker sits in.
const STEP: f32 = 22.0;

/// How far apart the lines of a page are, in its font's size.
const PAGE_LEADING: f32 = 1.4;

/// The character set between the letters of inline code on a page,
/// so that no line breaks inside it. It is drawn as nothing.
pub const JOINER: char = '\u{2060}';

/// How a document's words are set.
#[derive(Clone, Copy, PartialEq)]
enum Setting {
    /// As they come, a line breaking wherever one may.
    Running,
    /// To be read as a page: the lines further apart, and inline code
    /// kept whole on one line.
    Page,
}

/// The face a block's text is set in.
#[derive(Clone, Copy, PartialEq)]
pub enum Face {
    Body,
    Strong,
    Heading,
}

/// The size, the tone and the face of a block's text.
#[derive(Clone, Copy)]
pub struct Ink {
    /// `None` for the theme's body size.
    pub size: Option<f32>,
    pub tone: Tone,
    pub face: Face,
}

/// A part of a drawn line.
enum Piece {
    Words(Span, Option<Anchor>),
}

/// `spans`, drawn under `under`, with the place each link leads. A
/// link that leads nowhere joins the words beside it.
fn anchored(
    world: &mut World,
    under: Option<Entity>,
    spans: Vec<Span>,
) -> Vec<Piece> {
    let paths =
        world.get_resource::<PathLinks>().map(|links| links.resolve);
    let names =
        world.get_resource::<AgentLinks>().map(|links| links.name);
    let addresses = world
        .get_resource::<AgentLinks>()
        .map(|links| links.address);
    let mut all = Vec::<Piece>::new();
    for mut span in spans {
        let anchor = match span.link.take() {
            Some(Target::Web(address)) => Some(Anchor::Web(address)),
            Some(Target::Skill(_)) => {
                span.style.skill = true;
                None
            }
            Some(Target::Path(path)) => paths
                .and_then(|resolve| resolve(world, under, &path))
                .map(Anchor::File),
            Some(Target::Agent(address)) => {
                let canonical = addresses
                    .and_then(|resolve| resolve(world, &address))
                    .unwrap_or_else(|| address.clone());
                let name =
                    names.and_then(|name| name(world, &address));
                // A written mention shows the name it has now.
                if let Some(name) = &name
                    && span.text.strip_prefix('@')
                        == Some(address.as_str())
                {
                    span.text = format!("@{name}");
                }
                name.map(|_| Anchor::Agent(canonical))
            }
            None => None,
        };
        match all.last_mut() {
            Some(Piece::Words(last, None))
                if anchor.is_none() && last.style == span.style =>
            {
                last.text.push_str(&span.text);
            }
            _ => all.push(Piece::Words(span, anchor)),
        }
    }
    all
}

/// A wrapped paragraph of `spans`: a label with a text span under it
/// for each. A link is a span the pointer finds by itself, on every
/// line it runs over.
pub fn rich(spans: &[Span], ink: Ink) -> AnyView {
    set_rich(spans, ink, Setting::Running)
}

/// `text` with a [`JOINER`] between each two of its letters.
fn kept_whole(text: &str) -> String {
    let mut joined = String::with_capacity(text.len() * 4);
    for (at, letter) in text.chars().enumerate() {
        if at > 0 {
            joined.push(JOINER);
        }
        joined.push(letter);
    }
    joined
}

/// `view`, built again when [`PathLinks`] or [`AgentLinks`] change.
fn relinked(
    view: impl Fn() -> AnyView + Send + Sync + 'static,
) -> AnyView {
    let mut paths = resource::<PathLinks, _>(|_| ());
    let mut agents = resource::<AgentLinks, _>(|_| ());
    keyed(
        derived(|world: &World| {
            (
                world
                    .get_resource::<PathLinks>()
                    .map(|links| links.generation),
                world
                    .get_resource::<AgentLinks>()
                    .map(|links| links.generation),
            )
        })
        .when(move |world: &World| {
            // Both are asked, so neither change is missed.
            let paths = paths.changed(world);
            agents.changed(world) || paths
        }),
        move |_| view(),
    )
    .within(bare())
    .boxed()
}

/// A [`rich`] paragraph set as `setting` says.
fn set_rich(spans: &[Span], ink: Ink, setting: Setting) -> AnyView {
    let spans = spans.to_vec();
    relinked(move || {
        let spans = spans.clone();
        AnyView::new(move |cx: &mut Cx| {
            let under = cx.parent();
            let spans = anchored(cx.world, under, spans)
                .into_iter()
                .map(|piece| match piece {
                    Piece::Words(span, anchor) => (span, anchor),
                });
            let theme = cx.theme();
            let size = ink.size.unwrap_or(theme.text.body);
            let root = cx.build(label("").size(size));
            let leading = match setting {
                Setting::Running => LineHeight::default(),
                Setting::Page => {
                    LineHeight::RelativeToFont(PAGE_LEADING)
                }
            };
            cx.world.entity_mut(root).insert(leading);
            let mono =
                cx.world.get_resource::<Mono>().map(|m| m.0.clone());
            let faces = cx
                .world
                .get_resource::<ItalicFaces>()
                .map(|faces| ItalicFaces(faces.0.clone()))
                .unwrap_or_default();
            for (span, anchor) in spans {
                let Style {
                    bold,
                    italic,
                    code,
                    skill,
                    strike,
                } = span.style;
                let mention =
                    matches!(anchor, Some(Anchor::Agent(_)));
                let tone = match (anchor.is_some(), skill, mention) {
                    (true, _, true) => Tone::WarningText,
                    (true, _, false) => Tone::Accent,
                    (false, true, _) => Tone::Reference,
                    _ => ink.tone,
                };
                let style = if italic {
                    FontStyle::Italic
                } else {
                    FontStyle::Normal
                };
                let face = mono
                    .clone()
                    .filter(|_| code)
                    .map(FontSource::from)
                    .unwrap_or_default();
                let font = TextFont {
                    font: faces.face(face, style),
                    font_size: FontSize::Px(if code || skill {
                        size - 1.0
                    } else {
                        size
                    }),
                    weight: if bold || ink.face != Face::Body {
                        FontWeight::BOLD
                    } else {
                        FontWeight::NORMAL
                    },
                    style,
                    ..TextFont::default()
                };
                let text = if code && setting == Setting::Page {
                    kept_whole(&span.text)
                } else {
                    span.text
                };
                let mut entity = cx.world.spawn((
                    TextSpan(text),
                    leading,
                    font,
                    TextColor(theme.tone(tone)),
                    ChildOf(root),
                ));
                if code {
                    entity.insert((
                        MonoText,
                        TextColor(theme.tone(Tone::Reference)),
                        TextBackgroundColor(
                            theme.palette.status.info.fill,
                        ),
                    ));
                }
                if skill {
                    entity.insert((
                        TextColor(theme.tone(Tone::Reference)),
                        TextBackgroundColor(
                            theme.palette.status.info.fill,
                        ),
                    ));
                }
                if let Some(anchor) = anchor {
                    // A mention is coloured, as a name is; a link is
                    // underlined too.
                    if !mention {
                        entity.insert(Underline);
                    }
                    entity.insert((
                        anchor,
                        TextColor(theme.tone(match mention {
                            true => Tone::WarningText,
                            false => Tone::Reference,
                        })),
                        EntityCursor(SystemCursorIcon::Pointer),
                    ));
                }
                if strike {
                    entity.insert(Strikethrough);
                }
            }
            root
        })
    })
}

/// The node of each run of a rich text with atoms, in order.
fn runs_of(world: &World, body: Entity) -> Vec<Entity> {
    world
        .get::<Children>(body)
        .and_then(|kids| kids.first().copied())
        .and_then(|text| world.get::<Children>(text))
        .map(|kids| kids.to_vec())
        .unwrap_or_default()
}

fn code_view(cx: &Cx, lang: &str, text: &str) -> impl View {
    let theme = cx.theme();
    let (text, size) = (text.to_string(), theme.text.small);
    let body = AnyView::new(move |cx: &mut Cx| {
        // A long line wraps: nothing in the chat scrolls sideways.
        let node = cx.build(label(text).size(size));
        let mono =
            cx.world.get_resource::<Mono>().map(|m| m.0.clone());
        let mut entity = cx.world.entity_mut(node);
        entity.insert(MonoText);
        if let Some(mono) = mono
            && let Some(mut font) = entity.get_mut::<TextFont>()
        {
            font.font = FontSource::Handle(mono);
        }
        node
    });
    let mut parts = Vec::<AnyView>::new();
    if !lang.is_empty() {
        parts.push(
            label(lang.to_string())
                .tone(Tone::Dim)
                .rules(small_rules)
                .boxed(),
        );
    }
    parts.push(body);
    inset(parts)
}

/// Columns at least as wide as their widest word or chip, sharing the
/// rest in proportion to `widths`. A word is never broken, so the
/// minimum of a column is its longest word, which a short column such
/// as a number or a status keeps; the long columns wrap first. Only
/// when the minimums together are wider than the room does the table
/// run on past it, clipped by what it is in, rather than break a
/// word.
fn shared(widths: &[usize]) -> Vec<RepeatedGridTrack> {
    widths
        .iter()
        .map(|&width| {
            RepeatedGridTrack::minmax(
                1,
                MinTrackSizingFunction::MinContent,
                MaxTrackSizingFunction::Fraction(width.max(1) as f32),
            )
        })
        .collect()
}

/// The letters in each column's widest cell.
fn column_widths(rows: &[Row], columns: usize) -> Vec<usize> {
    (0..columns)
        .map(|at| {
            rows.iter()
                .filter_map(|row| row.get(at))
                .map(|cell| {
                    cell.iter()
                        .map(|span| span.text.chars().count())
                        .sum::<usize>()
                })
                .max()
                .unwrap_or(0)
        })
        .collect()
}

/// A grid whose lines are the fill showing between its cells.
fn table_view(
    cx: &Cx,
    align: &[Align],
    rows: &[Row],
    tone: Tone,
) -> AnyView {
    let palette = &cx.theme().palette;
    let widest = rows.iter().map(Vec::len).max().unwrap_or(0);
    let columns = align.len().max(widest).clamp(1, 64);
    let widths = column_widths(rows, columns);
    let mut cells = Vec::<AnyView>::new();
    for (at, cell_row) in rows.iter().enumerate() {
        for column_at in 0..columns {
            let spans = cell_row
                .get(column_at)
                .map_or(&[][..], Vec::as_slice);
            let (face, fill): (_, fn(&Palette) -> Color) = if at == 0
            {
                (Face::Strong, |p| p.code)
            } else {
                (Face::Body, |p| p.surface)
            };
            let side = match align.get(column_at) {
                Some(Align::Center) => AlignItems::Center,
                Some(Align::End) => AlignItems::FlexEnd,
                _ => AlignItems::FlexStart,
            };
            let ink = Ink {
                size: Some(13.0),
                tone,
                face,
            };
            cells.push(
                column((rich(spans, ink),))
                    .padding(UiRect::axes(px(12.0), px(6.0)))
                    .min_width(px(0.0))
                    .align(side)
                    .fill(fill(palette))
                    .tagged(WholeWords)
                    .boxed(),
            );
        }
    }
    AnyView::new(move |cx: &mut Cx| {
        let node = cx.build(
            column(cells)
                .gap(1.0)
                .padding(UiRect::all(px(1.0)))
                .min_width(px(0.0))
                .fill(cx.theme().palette.hairline),
        );
        if let Some(mut ui) = cx.world.get_mut::<Node>(node) {
            ui.display = Display::Grid;
            ui.grid_template_columns = shared(&widths);
        }
        node
    })
}

fn block_view(
    cx: &Cx,
    at: usize,
    block: &Block,
    tone: Tone,
    setting: Setting,
) -> AnyView {
    let above = match (at, &block.kind, block.marker) {
        (0, ..) => 0.0,
        (_, Kind::Heading(..), _) => 14.0,
        (_, _, Some(_)) => 4.0,
        _ => 8.0,
    };
    let tone = if block.quote > 0 { Tone::Dim } else { tone };
    let body = Ink {
        size: None,
        tone,
        face: Face::Body,
    };
    let inside = match &block.kind {
        Kind::Paragraph(spans) => set_rich(spans, body, setting),
        Kind::Heading(level, spans) => set_rich(
            spans,
            Ink {
                size: Some(match level {
                    1 => 20.0,
                    2 => 17.0,
                    _ => 15.0,
                }),
                face: Face::Heading,
                ..body
            },
            setting,
        ),
        Kind::Code { lang, text } => {
            code_view(cx, lang, text).boxed()
        }
        Kind::Rule => frame()
            .height(px(crate::styles::LINE))
            .margin(UiRect::vertical(px(4.0)))
            .fill(cx.theme().palette.hairline)
            .boxed(),
        Kind::Table { align, rows } => {
            table_view(cx, align, rows, tone)
        }
        Kind::Picture { caption, target } => {
            let draw =
                cx.world.get_resource::<PictureView>().map_or(
                    picture_words as fn(_, _, _) -> _,
                    |view| view.0,
                );
            draw(caption, target, body)
        }
    };

    let mut cells = Vec::<AnyView>::new();
    // A bar runs the whole height of its row, so the bars of the
    // blocks of one quote meet.
    for _ in 0..block.quote.min(DEEPEST) {
        cells.push(
            frame()
                .width(px(3.0))
                .margin(UiRect::right(px(8.0)))
                .shrink(0.0)
                .fill(cx.theme().palette.mark)
                .boxed(),
        );
    }
    let marked = block.marker.is_some() as u8;
    let levels = block.indent.min(DEEPEST).saturating_sub(marked);
    if levels > 0 {
        cells.push(
            frame()
                .width(px(STEP * f32::from(levels)))
                .shrink(0.0)
                .boxed(),
        );
    }
    if let Some(marker) = block.marker {
        let mark = match marker {
            Marker::Bullet => "\u{2022}".to_string(),
            Marker::Number(n) => format!("{n}."),
            Marker::Task(true) => "[x]".to_string(),
            Marker::Task(false) => "[ ]".to_string(),
        };
        cells.push(
            row((label(mark).tone(Tone::Dim).wrap(false),))
                .min_width(px(STEP))
                .padding(UiRect::new(
                    px(0.0),
                    px(8.0),
                    px(above),
                    px(0.0),
                ))
                .justify(JustifyContent::FlexEnd)
                .shrink(0.0)
                .boxed(),
        );
    }
    cells.push(
        column((inside,))
            .fills_width()
            .padding(UiRect::top(px(above)))
            .boxed(),
    );
    row(cells).gap(0.0).boxed()
}

/// A block that is equal to the one it is compared with when it is
/// the same allocation, without looking inside.
#[derive(Clone)]
struct Same(Arc<Block>);

impl PartialEq for Same {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0) || self.0 == other.0
    }
}

/// A Markdown document, one view per block. A block that has not
/// changed keeps its nodes while the document grows. Its words are
/// selected as one.
pub fn document(
    blocks: Signal<Vec<Arc<Block>>>,
    tone: Tone,
) -> impl View {
    let blocks = each(
        blocks.map(|blocks| {
            blocks.into_iter().enumerate().collect::<Vec<_>>()
        }),
        |(at, block): &(usize, Arc<Block>)| {
            (*at, Same(block.clone()))
        },
        move |(at, block)| {
            let (at, block) = (*at, block.clone());
            AnyView::new(move |cx: &mut Cx| {
                let view = block_view(
                    cx,
                    at,
                    &block,
                    tone,
                    Setting::Running,
                );
                cx.build(view)
            })
        },
    )
    .within(bare());
    AnyView::new(move |cx: &mut Cx| {
        let node = cx.build(blocks);
        cx.world.entity_mut(node).insert(Area);
        node
    })
}

/// The words that stand for a picture, as a link to where it is.
pub fn picture_words(
    caption: &str,
    target: &Target,
    ink: Ink,
) -> AnyView {
    let written = match target {
        Target::Web(address) => address,
        Target::Path(path)
        | Target::Agent(path)
        | Target::Skill(path) => path,
    };
    let link = Span {
        text: if caption.is_empty() { written } else { caption }
            .to_string(),
        style: Style::default(),
        link: Some(target.clone()),
    };
    rich(&[link], ink)
}

/// Words set as they were typed, with `tail` after them, if there
/// may be a link in them.
pub fn typed(
    text: &str,
    tail: &str,
    is_address: IsAddress,
) -> Option<AnyView> {
    let mut spans = plain(text, is_address);
    if spans.iter().all(|span| span.link.is_none()) {
        return None;
    }
    spans.push(Span {
        text: tail.to_string(),
        style: Style::default(),
        link: None,
    });
    Some(rich(
        &spans,
        Ink {
            size: None,
            tone: Tone::Body,
            face: Face::Body,
        },
    ))
}

/// The character that stands for an atom in the words of
/// [`typed_with`]. It is white space, so it ends the word before it
/// as a view in the line does.
pub const ATOM: char = '\u{2028}';

/// The words each atom of a [`typed_with`] text is copied as, by the
/// byte it stands at.
#[derive(Component, Clone, Default, PartialEq, Debug)]
pub struct AtomWords(pub Vec<(usize, String)>);

/// Words set as [`typed`] sets them, whether or not a link is in
/// them, in `tone`, with the next of `atoms` in the place of each
/// [`ATOM`] and `tail` after them.
pub fn typed_with(
    text: &str,
    tail: &str,
    tone: Tone,
    atoms: Vec<Atom>,
) -> AnyView {
    let tail = Span {
        text: tail.to_string(),
        style: Style::default(),
        link: None,
    };
    let text = text.to_string();
    relinked(move || {
        let (text, tail, atoms) =
            (text.clone(), tail.clone(), atoms.clone());
        AnyView::new(move |cx: &mut Cx| {
            let mut spans = plain(&text, is_address_in(cx.world));
            spans.push(tail);
            let accent = cx.theme().tone(Tone::Accent);
            let mention = cx.theme().tone(Tone::WarningText);
            let mut atoms = atoms.into_iter();
            let mut runs = Vec::new();
            // The place each run leads to, in the order of the runs.
            let mut leads = Vec::new();
            let (mut at_byte, mut copies) = (0, AtomWords::default());
            let under = cx.parent();
            for piece in anchored(cx.world, under, spans) {
                let Piece::Words(span, anchor) = piece;
                let pieces =
                    span.text.split(ATOM).collect::<Vec<_>>();
                let last = pieces.len() - 1;
                for (at, piece) in pieces.into_iter().enumerate() {
                    if !piece.is_empty() {
                        at_byte += piece.len();
                        let run = Run::new(piece);
                        runs.push(match &anchor {
                            Some(Anchor::Agent(_)) => {
                                run.color(mention)
                            }
                            Some(_) => run
                                .color(accent)
                                .underline(LineColor::Text),
                            None if piece.starts_with('$') => run
                                .color(
                                    cx.theme().tone(Tone::Reference),
                                )
                                .background(
                                    cx.theme()
                                        .palette
                                        .status
                                        .info
                                        .fill,
                                ),
                            None => run,
                        });
                        leads.push(anchor.clone());
                    }
                    if at < last
                        && let Some(atom) = atoms.next()
                    {
                        copies
                            .0
                            .push((at_byte, atom.text().to_string()));
                        runs.push(Run::atom(atom));
                        leads.push(None);
                    }
                }
            }
            let body = cx.build(
                bevy_fynix::views::rich(runs)
                    .tone(tone)
                    .atoms()
                    .direction(FlexDirection::Column)
                    .max_width(percent(100.0)),
            );
            let chips =
                copies.0.iter().map(|(_, words)| words.clone());
            seed(cx.world, body, chips.collect());
            if let Some(text) = cx
                .world
                .get::<Children>(body)
                .and_then(|kids| kids.first().copied())
            {
                cx.world.entity_mut(text).insert(copies);
            }
            for (kid, lead) in
                runs_of(cx.world, body).into_iter().zip(leads)
            {
                if let Some(anchor) = lead {
                    cx.world.entity_mut(kid).insert((
                        anchor,
                        EntityCursor(SystemCursorIcon::Pointer),
                    ));
                }
            }
            body
        })
    })
}

/// An agent mention as plain rich text, at the body size, without a
/// chip or badge around it.
pub fn mention(text: String) -> AnyView {
    let paper = text;
    AnyView::new(move |cx: &mut Cx| {
        let name = format!("@{paper}");
        let color = cx.theme().tone(Tone::WarningText);
        let rich = runs(vec![Run::new(name).color(color)])
            .tone(Tone::Body)
            .wrap(false);
        cx.build(row((rich,)).shrink(0.0))
    })
}

/// A Markdown document that is drawn once, one view per block. Its
/// words are selected as one.
pub fn fixed(text: &str, tone: Tone) -> impl View {
    let text = text.to_string();
    AnyView::new(move |cx: &mut Cx| {
        let blocks = parse(&text, is_address_in(cx.world));
        cx.build(drawn(blocks, tone, Setting::Running))
    })
}

/// A [`fixed`] document of words given to a model, set as a page: its
/// paths and addresses are code and its lines stand further apart.
pub fn page(text: &str, tone: Tone) -> impl View {
    let text = text.to_string();
    AnyView::new(move |cx: &mut Cx| {
        let blocks = parse(&text, is_address_in(cx.world));
        cx.build(drawn(paged(blocks), tone, Setting::Page))
    })
}

fn paged(mut blocks: Vec<Block>) -> Vec<Block> {
    for block in &mut blocks {
        let spans = match &mut block.kind {
            Kind::Paragraph(spans) | Kind::Heading(_, spans) => {
                spans.iter_mut().collect::<Vec<_>>()
            }
            Kind::Table { rows, .. } => {
                rows.iter_mut().flatten().flatten().collect()
            }
            _ => Vec::new(),
        };
        for span in spans {
            if matches!(
                span.link,
                Some(
                    Target::Path(_)
                        | Target::Agent(_)
                        | Target::Skill(_)
                )
            ) {
                span.link = None;
                span.style.code = true;
            }
        }
    }
    blocks
}

/// `blocks` drawn once, one view per block, set as `setting` says.
fn drawn(
    blocks: Vec<Block>,
    tone: Tone,
    setting: Setting,
) -> impl View {
    AnyView::new(move |cx: &mut Cx| {
        let views = blocks
            .iter()
            .enumerate()
            .map(|(at, block)| {
                block_view(cx, at, block, tone, setting)
            })
            .collect::<Vec<_>>();
        cx.build(column(views).gap(0.0).tagged(Area))
    })
}

#[cfg(test)]
mod tests {
    use bevy::math::Vec2;
    use bevy::text::TextLayoutInfo;
    use bevy::ui::{ComputedNode, UiGlobalTransform};
    use bevy_fynix::{FynixPlugin, mount};

    use super::*;
    use crate::testing::ui_app;
    use crate::theme::{self, HamletTheme};

    #[test]
    fn the_words_in_a_tables_cells_wrap_inside_them() {
        let mut app = ui_app(1000, 1.0);
        app.add_plugins(FynixPlugin::<HamletTheme>::default())
            .insert_resource(AgentLinks {
                is_address: |word| word == "agent#2",
                name: |_, address| {
                    (address == "agent#2").then(|| "Usability".into())
                },
                address: |_, address| {
                    (address == "agent#2").then(|| address.into())
                },
                generation: 0,
            });
        theme::show(app.world_mut(), HamletTheme::designed());
        let text = "| Agent | Role |\n|---|---|\n| @agent#2 (Hamlet \
                    Reorg Design) | Design for reorganizing \
                    hamlets, with words enough to wrap over two \
                    lines or more |\n| @agent#2 (Stop and Errors) | \
                    Stop |";
        let table = mount::<HamletTheme>(
            app.world_mut(),
            fixed(text, Tone::Body),
        );
        let room = app
            .world_mut()
            .spawn(Node {
                width: px(320.0),
                ..Node::default()
            })
            .id();
        app.world_mut().entity_mut(table).insert(ChildOf(room));
        for _ in 0..4 {
            app.update();
        }

        let world = app.world_mut();
        let grid = world
            .query::<(Entity, &Node)>()
            .iter(world)
            .find(|(_, node)| node.display == Display::Grid)
            .map(|(grid, _)| grid)
            .unwrap();
        // The left of a node and the right of its content.
        let edges = |world: &World, node: Entity| {
            let size = world.get::<ComputedNode>(node).unwrap();
            let at = world.get::<UiGlobalTransform>(node).unwrap();
            let left = at.translation.x - size.size().x / 2.0;
            (left, left + size.size().x - size.padding.max_inset.x)
        };
        let texts = world
            .query::<(Entity, &TextLayoutInfo)>()
            .iter(world)
            .map(|(text, laid)| {
                let ends = laid.glyphs.iter().map(|glyph| {
                    glyph.position.x
                        + glyph.atlas_info.rect.width() / 2.0
                });
                (text, ends.fold(0.0, f32::max))
            })
            .collect::<Vec<_>>();
        let mut checked = 0;
        for (text, inked) in texts {
            let mut cell = text;
            while let Some(up) = world.get::<ChildOf>(cell)
                && up.parent() != grid
            {
                cell = up.parent();
            }
            if world.get::<ChildOf>(cell).is_none() {
                continue;
            }
            let (left, _) = edges(world, text);
            let (_, end) = edges(world, cell);
            assert!(
                left + inked <= end + 1.0,
                "words past their cell"
            );
            checked += 1;
        }
        assert!(checked >= 6);
        let wide = world.get::<ComputedNode>(grid).unwrap().size().x;
        assert!(wide <= 320.0, "a table {wide} wide");
        // The column of names wraps, so the wordier one has the room.
        let cells = world.get::<Children>(grid).unwrap();
        let width = |at: usize| {
            world.get::<ComputedNode>(cells[at]).unwrap().size().x
        };
        assert!(width(0) < width(1), "{} and {}", width(0), width(1));
    }

    #[test]
    fn an_alias_mention_shows_the_agents_name_and_links_to_its_address()
     {
        let mut app = ui_app(1000, 1.0);
        app.add_plugins(FynixPlugin::<HamletTheme>::default())
            .insert_resource(AgentLinks {
                is_address: |word| {
                    word == "agent#2" || word == "Docs.Mira"
                },
                name: |_, token| {
                    (token == "agent#2" || token == "Docs.Mira")
                        .then(|| "Usability".into())
                },
                address: |_, token| {
                    (token == "agent#2" || token == "Docs.Mira")
                        .then(|| "agent#2".into())
                },
                generation: 0,
            });
        theme::show(app.world_mut(), HamletTheme::designed());
        mount::<HamletTheme>(
            app.world_mut(),
            fixed("Ask @Docs.Mira now.", Tone::Body),
        );
        for _ in 0..4 {
            app.update();
        }
        let world = app.world_mut();
        let spans = world
            .query::<(&TextSpan, Option<&Anchor>)>()
            .iter(world)
            .map(|(text, anchor)| (text.0.clone(), anchor.cloned()))
            .collect::<Vec<_>>();
        assert_eq!(
            spans
                .iter()
                .filter(|(_, anchor)| anchor.is_some())
                .collect::<Vec<_>>(),
            [&(
                "@Usability".to_string(),
                Some(Anchor::Agent("agent#2".into()))
            )]
        );
    }

    #[test]
    fn a_skill_call_is_tinted_as_a_reference() {
        let mut app = ui_app(1000, 1.0);
        app.add_plugins(FynixPlugin::<HamletTheme>::default());
        theme::show(app.world_mut(), HamletTheme::designed());
        mount::<HamletTheme>(
            app.world_mut(),
            fixed("Call $purge-merged for $5.", Tone::Body),
        );
        for _ in 0..4 {
            app.update();
        }
        let world = app.world_mut();
        let spans = world
            .query::<(&TextSpan, Option<&TextBackgroundColor>)>()
            .iter(world)
            .map(|(text, background)| {
                (text.0.clone(), background.is_some())
            })
            .collect::<Vec<_>>();
        assert!(
            spans.iter().any(|(text, tinted)| {
                text == "$purge-merged" && *tinted
            }),
            "{spans:?}"
        );
        assert!(
            spans.iter().any(|(text, tinted)| {
                text.contains("$5") && !*tinted
            }),
            "{spans:?}"
        );
    }

    #[test]
    fn a_mention_shows_a_name_and_a_bare_address_stays_words() {
        let mut app = ui_app(1000, 1.0);
        app.add_plugins(FynixPlugin::<HamletTheme>::default())
            .insert_resource(AgentLinks {
                is_address: |word| word == "agent#2",
                name: |_, address| {
                    (address == "agent#2").then(|| "Usability".into())
                },
                address: |_, address| {
                    (address == "agent#2").then(|| address.into())
                },
                generation: 0,
            });
        theme::show(app.world_mut(), HamletTheme::designed());
        mount::<HamletTheme>(
            app.world_mut(),
            fixed("Ask @agent#2, not agent#2.", Tone::Body),
        );
        for _ in 0..4 {
            app.update();
        }
        let world = app.world_mut();
        let spans = world
            .query::<(&TextSpan, Option<&Anchor>)>()
            .iter(world)
            .map(|(text, anchor)| (text.0.clone(), anchor.cloned()))
            .collect::<Vec<_>>();
        assert_eq!(
            spans
                .iter()
                .filter(|(_, anchor)| anchor.is_some())
                .collect::<Vec<_>>(),
            [&(
                "@Usability".to_string(),
                Some(Anchor::Agent("agent#2".into()))
            )]
        );
        assert!(
            spans.iter().any(|(text, anchor)| {
                text.contains("not agent#2") && anchor.is_none()
            }),
            "{spans:?}"
        );
    }

    #[test]
    fn a_mention_is_coloured_in_the_mention_tone() {
        let mut app = ui_app(1000, 1.0);
        app.add_plugins(FynixPlugin::<HamletTheme>::default())
            .insert_resource(AgentLinks {
                is_address: |word| word == "agent#2",
                name: |_, address| {
                    (address == "agent#2").then(|| "Usability".into())
                },
                address: |_, address| {
                    (address == "agent#2").then(|| address.into())
                },
                generation: 0,
            });
        theme::show(app.world_mut(), HamletTheme::designed());
        mount::<HamletTheme>(
            app.world_mut(),
            fixed(
                "Ask @agent#2, see https://example.com.",
                Tone::Body,
            ),
        );
        for _ in 0..4 {
            app.update();
        }
        let theme = HamletTheme::designed();
        let world = app.world_mut();
        let spans = world
            .query::<(&TextSpan, &TextColor)>()
            .iter(world)
            .map(|(text, color)| (text.0.clone(), color.0))
            .collect::<Vec<_>>();
        let mention = spans
            .iter()
            .find(|(text, _)| text == "@Usability")
            .unwrap();
        assert_eq!(mention.1, theme.tone(Tone::WarningText));
        let link = spans
            .iter()
            .find(|(text, _)| text.contains("https://example.com"))
            .unwrap();
        assert_eq!(link.1, theme.tone(Tone::Reference));
    }

    /// The width of each cell of the first two rows of the table made
    /// of `text`, set in a room `room` wide, and the height of its
    /// words: grid cells of a row are all as high as the highest.
    fn two_rows(text: &str, room: f32) -> Vec<Vec<Vec2>> {
        let mut app = ui_app(1000, 1.0);
        app.add_plugins(FynixPlugin::<HamletTheme>::default());
        theme::show(app.world_mut(), HamletTheme::designed());
        let table = mount::<HamletTheme>(
            app.world_mut(),
            fixed(text, Tone::Body),
        );
        let place = app
            .world_mut()
            .spawn(Node {
                width: px(room),
                ..Node::default()
            })
            .id();
        app.world_mut().entity_mut(table).insert(ChildOf(place));
        for _ in 0..4 {
            app.update();
        }
        let world = app.world_mut();
        let grid = world
            .query::<(Entity, &Node)>()
            .iter(world)
            .find(|(_, node)| node.display == Display::Grid)
            .map(|(grid, _)| grid)
            .unwrap();
        let columns = world
            .get::<Node>(grid)
            .unwrap()
            .grid_template_columns
            .len();
        let cells = world.get::<Children>(grid).unwrap().to_vec();
        for &cell in &cells {
            assert!(
                world.get::<WholeWords>(cell).is_some(),
                "a cell that may break words"
            );
        }
        cells
            .chunks(columns)
            .take(2)
            .map(|row| {
                row.iter()
                    .map(|&cell| {
                        let below = world
                            .query::<&Children>()
                            .query(world)
                            .iter_descendants_depth_first(cell)
                            .collect::<Vec<_>>();
                        // The words: the first text laid out.
                        let words = below
                            .into_iter()
                            .find(|&node| {
                                world
                                    .get::<TextLayoutInfo>(node)
                                    .is_some()
                            })
                            .unwrap();
                        let size = |node: Entity| {
                            world
                                .get::<ComputedNode>(node)
                                .unwrap()
                                .size()
                        };
                        Vec2::new(size(cell).x, size(words).y)
                    })
                    .collect()
            })
            .collect()
    }

    /// Two short columns, a number and a status, and two long ones.
    const TRACKER: &str =
        "| PR | What | CI | Blocker |\n|---|---|---|---|\n| #26098 \
         | KML overlays on the 2D map tracked as a Panel Action | \
         Failing | Needs a human approval; nobody has reviewed it, \
         and nobody has asked |";

    #[test]
    fn the_short_columns_of_a_table_keep_their_widest_word_in_a_narrow_room()
     {
        for room in [260.0, 320.0, 400.0, 700.0] {
            let rows = two_rows(TRACKER, room);
            let (head, body) = (&rows[0], &rows[1]);
            // The number and the status stay on one line, as the
            // short words of the header do: a cell of one line is as
            // high as another of one.
            let line = head[0].y;
            assert!(
                (body[0].y - line).abs() < 1.5,
                "the number breaks in {room}: {} high of {line}",
                body[0].y
            );
            assert!(
                (body[2].y - line).abs() < 1.5,
                "the status breaks in {room}: {} high of {line}",
                body[2].y
            );
            // The long ones wrap instead.
            assert!(body[1].y > line + 5.0, "{:?}", body[1]);
            assert!(body[3].y > line + 5.0, "{:?}", body[3]);
            // And the short columns are narrower than the long ones.
            assert!(body[0].x < body[1].x && body[2].x < body[3].x);
        }
    }
}
