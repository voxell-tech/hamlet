//! Markdown: its blocks ([`parse()`]), the links in its words and the
//! views that draw them ([`document`], [`fixed`], [`page`],
//! [`typed`]). The app sets where a path leads, what an address is
//! drawn as and how a picture is drawn with [`PathLinks`],
//! [`AgentLinks`] and [`PictureView`]; without them they are plain
//! text.

mod chips;
mod draw;
mod links;
mod marks;
mod parse;

use std::path::PathBuf;

use bevy::app::App;
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::resource::Resource;
use bevy::ecs::world::World;

pub use self::draw::{
    ATOM, AtomWords, Face, Ink, JOINER, document, fixed, mention,
    page, picture_words, rich, typed, typed_with, unsettle,
};
pub use self::marks::{Inks, marks};
pub use self::parse::{Reading, hashed, parse, parse_typed};
use crate::AnyView;

pub fn plugin(app: &mut App) {
    app.add_plugins(chips::plugin);
}

/// The style of a run of text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub code: bool,
    pub skill: bool,
    pub strike: bool,
}

/// The place a link leads, as it was written.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Target {
    /// A web or mail address.
    Web(String),
    /// A path with no line number, which may name no file.
    Path(String),
    /// An agent's or a profile's address, which may name no one.
    Agent(String),
    /// A skill the chat's agent can use, written as `$name`.
    Skill(String),
}

/// A run of text in one style.
#[derive(Clone, PartialEq, Debug)]
pub struct Span {
    pub text: String,
    pub style: Style,
    pub link: Option<Target>,
}

/// The mark a list item opens with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Marker {
    Bullet,
    Number(u64),
    Task(bool),
}

/// The side a table's column sets its cells to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Align {
    Start,
    Center,
    End,
}

/// The cells of a table's row.
pub type Row = Vec<Vec<Span>>;

/// The kind of a block, with its text.
#[derive(Clone, PartialEq, Debug)]
pub enum Kind {
    Paragraph(Vec<Span>),
    /// A heading and its level, from 1.
    Heading(u8, Vec<Span>),
    Code {
        lang: String,
        text: String,
    },
    Rule,
    /// A picture, with the words that stand for it.
    Picture {
        caption: String,
        target: Target,
    },
    /// The rows of a table, cell by cell, the header first.
    Table {
        align: Vec<Align>,
        rows: Vec<Row>,
    },
}

/// One block of a document. Lists and quotes are not blocks of their
/// own: each block says how deep it sits in them.
#[derive(Clone, PartialEq, Debug)]
pub struct Block {
    /// The block quotes around it.
    pub quote: u8,
    /// The lists around it.
    pub indent: u8,
    /// Set on the first block of a list item.
    pub marker: Option<Marker>,
    pub kind: Kind,
}

/// The place a span of text leads when it is clicked.
#[derive(Component, Clone, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Anchor {
    Web(String),
    /// A file or a folder, with every link on the way to it followed.
    File(PathBuf),
    /// An agent, the Hand or a profile, by its address.
    Agent(String),
}

/// Text whose words are selected as one, across every text node in
/// it.
#[derive(Component)]
pub struct Area;

/// A cell of a table, whose words are never broken inside: the
/// column is at least as wide as its longest word, and the chat's
/// habit of breaking a word wider than the conversation does not
/// reach into it.
#[derive(Component)]
pub struct WholeWords;

/// The file a path written in a document names, if any, from the
/// node the document is drawn under or the chat it is of, if any,
/// and the path. The app
/// moves `generation` on when the answers may have changed, and the
/// links are found again.
#[derive(Resource, Clone, Copy)]
pub struct PathLinks {
    pub resolve:
        fn(&mut World, Option<Entity>, &str) -> Option<PathBuf>,
    pub generation: u64,
}

/// What a mention `@<address>` is drawn as: the name of what the
/// address names, `None` leaving the words plain.
#[derive(Resource, Clone, Copy)]
pub struct AgentLinks {
    pub is_address: IsAddress,
    pub name: fn(&World, &str) -> Option<String>,
    pub address: fn(&World, &str) -> Option<String>,
    /// Moved on when the answers may have changed.
    pub generation: u64,
}

/// Whether a word is an agent's or a profile's address.
pub type IsAddress = fn(&str) -> bool;

/// The [`IsAddress`] of [`AgentLinks`], else one that takes no word.
pub fn is_address_in(world: &World) -> IsAddress {
    world
        .get_resource::<AgentLinks>()
        .map_or(no_address, |links| links.is_address)
}

fn no_address(_: &str) -> bool {
    false
}

/// How a picture block is drawn, from its caption and target. Without
/// it, a picture is [`picture_words`].
#[derive(Resource, Clone, Copy)]
pub struct PictureView(pub fn(&str, &Target, Ink) -> AnyView);
