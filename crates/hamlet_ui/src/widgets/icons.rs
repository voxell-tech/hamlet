//! The icons of the panels (docs/icons.md): one family of line
//! drawings, made in code and tinted by a text tone.

use bevy::app::{App, Startup};
use bevy::asset::uuid::Uuid;
use bevy::asset::{Assets, Handle, RenderAssetUsages};
use bevy::ecs::system::ResMut;
use bevy::ecs::world::World;
use bevy::image::Image;
use bevy::math::Vec2;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat,
};
use bevy::time::Time;
use bevy_fynix::dock::DockIcons;
use bevy_fynix::tokens::Tone;
use bevy_fynix::views::{Icon, icon};
use bevy_fynix::{Prop, derived, every_frame};

use self::Shape::{
    Arc, Curve, Dot, Fill, Line, Loop, Path, Ring, Round,
};

/// The side of the square every icon is drawn in, in its own units.
const GRID: f32 = 16.0;

/// The sizes an icon is drawn for, in the interface's pixels.
pub(super) const SIZES: [f32; 4] = [12.0, 14.0, 16.0, 20.0];

/// The pixels of an image to one of the interface's, so that an icon
/// is sharp on a display of twice the density.
pub(super) const DENSITY: f32 = 2.0;

/// The handles of the icons' images start here.
const FIRST: u128 = 0x6861_6d6c_6574_5f69_636f_6e73_0000_0000;

/// The handles of the share rings' images start here, after the
/// icons'.
const FIRST_SHARE: u128 = FIRST + 0x1_0000;

/// The steps a share ring is drawn in, from empty to full.
const SHARES: usize = 48;

/// The points of a five-pointed star, outer and inner by turns.
const STAR: [[f32; 2]; 10] = [
    [8.0, 2.0],
    [9.55, 6.2],
    [13.95, 6.35],
    [10.5, 9.1],
    [11.7, 13.4],
    [8.0, 10.9],
    [4.3, 13.4],
    [5.5, 9.1],
    [2.05, 6.35],
    [6.45, 6.2],
];

/// The corners of the stop square, as large as the bell and the moon
/// read beside it.
const STOP: [[f32; 2]; 4] =
    [[4.0, 4.0], [12.0, 4.0], [12.0, 12.0], [4.0, 12.0]];

/// The points of a bolt, from its top to its bottom and back.
const BOLT: [[f32; 2]; 6] = [
    [9.5, 1.75],
    [3.75, 9.0],
    [7.75, 9.0],
    [6.5, 14.25],
    [12.25, 7.0],
    [8.25, 7.0],
];

/// The seconds the open ring of [`Glyph::Progress`] takes to turn
/// once.
const SPIN_PERIOD: f64 = 1.2;

/// The head of a pin leaning right: a cap, a neck and a flange, above
/// its needle.
const PIN: [[f32; 2]; 6] = [
    [9.72, 2.57],
    [12.79, 5.14],
    [10.22, 8.2],
    [9.82, 11.79],
    [3.69, 6.64],
    [7.15, 5.63],
];

/// The funnel of a filter, from its rim to its spout and back.
const FILTER: [[f32; 2]; 6] = [
    [2.5, 3.0],
    [13.5, 3.0],
    [9.25, 8.25],
    [9.25, 12.75],
    [6.75, 13.75],
    [6.75, 8.25],
];

/// The outline of a tag, its point to the lower right.
const TAG: [[f32; 2]; 5] = [
    [2.75, 2.75],
    [8.0, 2.75],
    [13.5, 8.25],
    [8.25, 13.5],
    [2.75, 8.0],
];

pub fn plugin(app: &mut App) {
    app.insert_resource(dock()).add_systems(Startup, draw);
}

/// The turns after which [`spin`] starts again. The turn only grows
/// until then, since a rotation that fell back from 360 to 0 would
/// be carried backwards.
const SPIN_TURNS: f64 = 4096.0;

/// How far the open ring has turned, in degrees clockwise, by the
/// clock: every ring shows the same turn, wherever it is.
fn spin(world: &World) -> f32 {
    let now = world.resource::<Time>().elapsed_secs_f64();
    let turns = now / SPIN_PERIOD;
    (turns % SPIN_TURNS * 360.0) as f32
}

/// An icon of the panels.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Glyph {
    Plus,
    Cross,
    Check,
    /// Two checks: allowed from now on.
    CheckAll,
    /// An arrow to the left: back to where this was reached from.
    Back,
    /// An arrow to the right: on to where [`Glyph::Back`] came from.
    Forward,
    /// A crown.
    Lead,
    /// A house.
    Hamlet,
    /// A flame.
    Hearth,
    /// A speech balloon.
    Talk,
    /// A speech balloon with a plus in it.
    NewSession,
    /// A written page: what an agent is told, its memory and the
    /// charter.
    Notes,
    /// An hourglass.
    History,
    /// A pencil.
    Rename,
    /// Arrows to the four sides.
    Move,
    /// A struck ring: gone, or to be closed down.
    Gone,
    /// A bin.
    Delete,
    /// A square.
    Stop,
    /// At rest, and the night.
    Moon,
    /// A bolt: at work.
    Bolt,
    /// An open ring with a dot in it: in progress, for an outcome
    /// that is not an agent's state. It spins wherever it shows.
    Progress,
    /// A bell: something waits for the chief.
    Bell,
    /// A shield: the sandbox.
    Shield,
    /// A chip: the model.
    Chip,
    /// Waves from a point: the connection.
    Signal,
    /// Two coins: what was spent.
    Coins,
    /// A dial with a needle: the budget.
    Meter,
    /// A signpost: channels.
    Signpost,
    /// A robot's head: a worker, and an agent in general.
    Robot,
    /// A head over shoulders: an agent of a hamlet, a profile at work
    /// there.
    HamletAgent,
    /// Two sliders: the settings.
    Sliders,
    /// An arrow down into a tray: out of sight, still running.
    Lower,
    /// An arrow down to a line: the end of the chat.
    ToEnd,
    Power,
    /// An arrow out of a door: the window closed.
    Leave,
    /// An arrow turning back.
    Restore,
    Book,
    /// A sight: the camera put back.
    Aim,
    Clock,
    Sun,
    /// A magnifying glass: a search.
    Lens,
    /// A magnifying glass with a plus: a picture at its full size.
    ZoomIn,
    /// A triangle: go on.
    Play,
    /// A globe: the world, and the web.
    Globe,
    /// A chevron that points up, for a dropdown to turn.
    Chevron,
    /// A chevron to the right: this opens a page of its own.
    Into,
    /// A chevron that points down: a list that is open.
    Down,
    /// Three dots: the rest of what can be done.
    More,
    /// Three lines: a list folded away.
    Menu,
    Folder,
    /// A compass needle, its north half filled, pointing up.
    Compass,
    /// An eye: how something looks, and showing it.
    Eye,
    Mountains,
    /// Light falling from a small sun in the corner.
    Rays,
    /// A small light in a ring of its glow.
    Halo,
    /// A beam breaking into rays every way.
    Scatter,
    Drop,
    /// An arrow rising from the ground.
    Rise,
    /// A five-pointed star: something that could be a favourite.
    Star,
    /// The star filled: a favourite.
    Starred,
    /// An arrow up: send what is typed.
    Send,
    /// A root with two branches: the Hub, the tree of the realm.
    Tree,
    /// A face: who an agent is, its character.
    Face,
    /// A tower: the Hand, from its Lighthouse.
    Tower,
    /// A mortarboard: a profile, and the Hall they live in.
    Profile,
    /// A key: a provider's API key.
    Key,
    /// A speaker: sound.
    Speaker,
    /// An anchor: the harbor.
    Anchor,
    /// Two chevrons forward: the fast tier.
    Fast,
    /// Two points joined into one: a merge.
    Merge,
    /// A mallet: a worker, started for one task.
    Worker,
    /// A framed picture: an image to attach.
    Picture,
    /// A pin, to keep something in the list.
    Pin,
    /// A pin that holds something already.
    Pinned,
    /// A prompt in a window: a terminal.
    Terminal,
    /// A window halved side by side: another panel beside this one.
    Split,
    /// A window with a strip down its right: a panel's list.
    Sidebar,
    /// A closed padlock: nothing runs without the chief.
    Lock,
    /// A shield with a check: runs in the sandbox.
    ShieldCheck,
    /// A shield struck through: no sandbox.
    ShieldOff,
    /// A shield with an exclamation mark: a risky request.
    ShieldAlert,
    /// Two corners crossing: a part of what shows, cut out.
    Crop,
    /// Angle brackets around a slash: a page's code, as its
    /// developer tools show it.
    Code,
    /// A tag: a version of a profile.
    Tag,
    /// One line branching in two: a new profile from another.
    Fork,
    /// A branch rising past its trunk: an agent ahead of its profile.
    Ahead,
    /// An arrow hooked back: a commit undone.
    Undo,
    /// Two sheets: a copy.
    Copy,
    /// A funnel: what a list shows.
    Filter,
    /// Chevrons apart: lines folded away, to be shown.
    Unfold,
    /// A microphone: speech to be dictated.
    Mic,
    /// An empty circle: a choice of one that is not taken.
    Radio,
    /// The circle with a dot in it: the choice taken.
    RadioPicked,
}

/// A part of an icon, in the units of its square, y downward. Angles
/// are in degrees, clockwise from the right.
enum Shape {
    /// A stroke from `(x, y)` to `(x, y)`.
    Line(f32, f32, f32, f32),
    /// A stroke through points.
    Path(&'static [[f32; 2]]),
    /// A stroke through points and back to the first.
    Loop(&'static [[f32; 2]]),
    /// A stroke from a point, bent toward a second, to a third.
    Curve(f32, f32, f32, f32, f32, f32),
    /// A stroke along a circle of a centre and a radius, between two
    /// angles.
    Arc(f32, f32, f32, f32, f32),
    /// A stroked circle of a centre and a radius.
    Ring(f32, f32, f32),
    /// A stroked rectangle of two corners, rounded by a radius.
    Round(f32, f32, f32, f32, f32),
    /// A filled circle of a centre and a radius.
    Dot(f32, f32, f32),
    /// A filled polygon.
    Fill(&'static [[f32; 2]]),
}

impl Glyph {
    /// Every icon.
    pub const ALL: [Glyph; 93] = [
        Glyph::Plus,
        Glyph::Cross,
        Glyph::Check,
        Glyph::CheckAll,
        Glyph::Back,
        Glyph::Forward,
        Glyph::Lead,
        Glyph::Hamlet,
        Glyph::Hearth,
        Glyph::Talk,
        Glyph::NewSession,
        Glyph::Notes,
        Glyph::History,
        Glyph::Rename,
        Glyph::Move,
        Glyph::Gone,
        Glyph::Delete,
        Glyph::Stop,
        Glyph::Moon,
        Glyph::Bolt,
        Glyph::Progress,
        Glyph::Bell,
        Glyph::Shield,
        Glyph::Chip,
        Glyph::Signal,
        Glyph::Coins,
        Glyph::Meter,
        Glyph::Signpost,
        Glyph::Robot,
        Glyph::HamletAgent,
        Glyph::Sliders,
        Glyph::Lower,
        Glyph::ToEnd,
        Glyph::Power,
        Glyph::Leave,
        Glyph::Restore,
        Glyph::Book,
        Glyph::Aim,
        Glyph::Clock,
        Glyph::Sun,
        Glyph::Lens,
        Glyph::ZoomIn,
        Glyph::Play,
        Glyph::Globe,
        Glyph::Chevron,
        Glyph::Into,
        Glyph::Down,
        Glyph::More,
        Glyph::Menu,
        Glyph::Folder,
        Glyph::Compass,
        Glyph::Eye,
        Glyph::Mountains,
        Glyph::Rays,
        Glyph::Halo,
        Glyph::Scatter,
        Glyph::Drop,
        Glyph::Rise,
        Glyph::Star,
        Glyph::Starred,
        Glyph::Send,
        Glyph::Tree,
        Glyph::Face,
        Glyph::Tower,
        Glyph::Profile,
        Glyph::Key,
        Glyph::Speaker,
        Glyph::Anchor,
        Glyph::Fast,
        Glyph::Merge,
        Glyph::Worker,
        Glyph::Picture,
        Glyph::Pin,
        Glyph::Pinned,
        Glyph::Terminal,
        Glyph::Split,
        Glyph::Sidebar,
        Glyph::Lock,
        Glyph::ShieldCheck,
        Glyph::ShieldOff,
        Glyph::ShieldAlert,
        Glyph::Crop,
        Glyph::Code,
        Glyph::Tag,
        Glyph::Fork,
        Glyph::Ahead,
        Glyph::Undo,
        Glyph::Copy,
        Glyph::Filter,
        Glyph::Unfold,
        Glyph::Mic,
        Glyph::Radio,
        Glyph::RadioPicked,
    ];

    /// Its image for a side of `size`, to be tinted.
    pub fn image(self, size: f32) -> Handle<Image> {
        // The smallest drawing that is not stretched, or the largest.
        let drawn = SIZES
            .iter()
            .position(|drawn| *drawn >= size)
            .unwrap_or(SIZES.len() - 1);
        self.drawing(drawn)
    }

    fn drawing(self, drawn: usize) -> Handle<Image> {
        let at = (self as usize * SIZES.len() + drawn) as u128;
        Handle::from(Uuid::from_u128(FIRST + at))
    }

    fn shapes(self) -> &'static [Shape] {
        match self {
            Glyph::Plus => &[
                Line(8.0, 3.5, 8.0, 12.5),
                Line(3.5, 8.0, 12.5, 8.0),
            ],
            Glyph::Cross => &[
                Line(4.25, 4.25, 11.75, 11.75),
                Line(11.75, 4.25, 4.25, 11.75),
            ],
            Glyph::Check => {
                &[Path(&[[3.0, 8.5], [6.5, 12.0], [13.0, 4.5]])]
            }
            Glyph::CheckAll => &[
                Path(&[[1.5, 8.5], [4.75, 11.75], [10.25, 5.0]]),
                Path(&[[8.0, 10.75], [9.0, 11.75], [14.5, 5.0]]),
            ],
            Glyph::Back => &[
                Line(3.0, 8.0, 13.0, 8.0),
                Path(&[[7.0, 4.0], [3.0, 8.0], [7.0, 12.0]]),
            ],
            Glyph::Forward => &[
                Line(3.0, 8.0, 13.0, 8.0),
                Path(&[[9.0, 4.0], [13.0, 8.0], [9.0, 12.0]]),
            ],
            Glyph::Lead => &[Loop(&[
                [3.5, 12.5],
                [2.5, 5.5],
                [5.75, 8.5],
                [8.0, 3.5],
                [10.25, 8.5],
                [13.5, 5.5],
                [12.5, 12.5],
            ])],
            Glyph::Hamlet => &[
                Path(&[[1.75, 8.0], [8.0, 2.25], [14.25, 8.0]]),
                Path(&[
                    [3.75, 7.5],
                    [3.75, 13.5],
                    [12.25, 13.5],
                    [12.25, 7.5],
                ]),
                Line(8.0, 10.25, 8.0, 13.5),
            ],
            Glyph::Hearth => &[
                Curve(9.25, 1.5, 9.75, 5.0, 11.9, 7.75),
                Arc(8.0, 10.0, 4.5, -30.0, 190.0),
                Curve(3.57, 9.22, 3.6, 7.0, 5.25, 5.75),
                Curve(5.25, 5.75, 5.75, 7.5, 6.75, 7.25),
                Curve(6.75, 7.25, 8.25, 5.0, 9.25, 1.5),
            ],
            Glyph::Talk => &[
                Round(2.0, 2.5, 14.0, 11.5, 2.5),
                Path(&[[5.0, 11.5], [5.0, 14.25], [8.0, 11.5]]),
            ],
            Glyph::NewSession => &[
                Round(2.0, 2.5, 14.0, 11.5, 2.5),
                Path(&[[5.0, 11.5], [5.0, 14.25], [8.0, 11.5]]),
                Line(8.0, 4.75, 8.0, 9.25),
                Line(5.75, 7.0, 10.25, 7.0),
            ],
            Glyph::Notes => &[
                Round(3.5, 2.0, 12.5, 14.0, 1.5),
                Line(6.25, 6.0, 9.75, 6.0),
                Line(6.25, 10.0, 9.75, 10.0),
            ],
            Glyph::History => &[
                Line(4.0, 2.5, 12.0, 2.5),
                Line(4.0, 13.5, 12.0, 13.5),
                Path(&[
                    [5.0, 2.5],
                    [5.0, 5.0],
                    [8.0, 8.0],
                    [11.0, 5.0],
                    [11.0, 2.5],
                ]),
                Path(&[
                    [5.0, 13.5],
                    [5.0, 11.0],
                    [8.0, 8.0],
                    [11.0, 11.0],
                    [11.0, 13.5],
                ]),
            ],
            Glyph::Rename => &[
                Loop(&[
                    [10.5, 2.5],
                    [13.5, 5.5],
                    [6.0, 13.0],
                    [2.5, 13.5],
                    [3.0, 10.0],
                ]),
                Line(8.75, 4.25, 11.75, 7.25),
            ],
            Glyph::Move => &[
                Line(8.0, 2.0, 8.0, 14.0),
                Line(2.0, 8.0, 14.0, 8.0),
                Path(&[[6.0, 4.0], [8.0, 2.0], [10.0, 4.0]]),
                Path(&[[6.0, 12.0], [8.0, 14.0], [10.0, 12.0]]),
                Path(&[[4.0, 6.0], [2.0, 8.0], [4.0, 10.0]]),
                Path(&[[12.0, 6.0], [14.0, 8.0], [12.0, 10.0]]),
            ],
            Glyph::Gone => &[
                Ring(8.0, 8.0, 5.75),
                Line(3.95, 12.05, 12.05, 3.95),
            ],
            Glyph::Delete => &[
                Line(3.0, 4.5, 13.0, 4.5),
                Path(&[
                    [6.5, 4.5],
                    [6.5, 2.5],
                    [9.5, 2.5],
                    [9.5, 4.5],
                ]),
                Path(&[
                    [4.25, 4.5],
                    [5.0, 13.5],
                    [11.0, 13.5],
                    [11.75, 4.5],
                ]),
            ],
            Glyph::Stop => &[Loop(&STOP), Fill(&STOP)],
            Glyph::Moon => &[
                Arc(7.5, 8.5, 5.5, 10.24, 259.76),
                Arc(10.75, 5.25, 4.75, 62.9, 207.1),
            ],
            Glyph::Bolt => &[Loop(&BOLT), Fill(&BOLT)],
            Glyph::Progress => &[
                Arc(8.0, 8.0, 5.75, 300.0, 570.0),
                Dot(8.0, 8.0, 2.0),
            ],
            Glyph::Bell => &[
                Arc(8.0, 7.0, 3.5, 180.0, 360.0),
                Path(&[
                    [4.5, 7.0],
                    [4.5, 9.5],
                    [3.0, 12.0],
                    [13.0, 12.0],
                    [11.5, 9.5],
                    [11.5, 7.0],
                ]),
                Dot(8.0, 13.75, 1.1),
                Line(8.0, 2.25, 8.0, 3.5),
            ],
            Glyph::Shield => &[
                Path(&[[3.0, 4.0], [8.0, 2.0], [13.0, 4.0]]),
                Curve(3.0, 4.0, 2.5, 11.0, 8.0, 14.25),
                Curve(13.0, 4.0, 13.5, 11.0, 8.0, 14.25),
            ],
            Glyph::Chip => &[
                Round(4.5, 4.5, 11.5, 11.5, 1.0),
                Line(6.5, 2.0, 6.5, 4.5),
                Line(9.5, 2.0, 9.5, 4.5),
                Line(6.5, 11.5, 6.5, 14.0),
                Line(9.5, 11.5, 9.5, 14.0),
                Line(2.0, 6.5, 4.5, 6.5),
                Line(2.0, 9.5, 4.5, 9.5),
                Line(11.5, 6.5, 14.0, 6.5),
                Line(11.5, 9.5, 14.0, 9.5),
            ],
            Glyph::Signal => &[
                Dot(8.0, 11.75, 1.25),
                Arc(8.0, 11.75, 4.25, 225.0, 315.0),
                Arc(8.0, 11.75, 8.0, 225.0, 315.0),
            ],
            Glyph::Coins => &[
                Ring(6.25, 9.5, 4.25),
                Arc(9.75, 6.5, 4.25, 205.0, 434.0),
            ],
            Glyph::Meter => &[
                Arc(8.0, 10.5, 6.0, 180.0, 360.0),
                Line(8.0, 10.5, 11.25, 6.25),
                Dot(8.0, 10.5, 1.2),
            ],
            Glyph::Signpost => &[
                Line(8.0, 7.5, 8.0, 14.25),
                Loop(&[
                    [3.0, 2.5],
                    [10.75, 2.5],
                    [13.5, 5.0],
                    [10.75, 7.5],
                    [3.0, 7.5],
                ]),
            ],
            Glyph::Robot => &[
                Round(3.0, 5.5, 13.0, 13.5, 2.5),
                Line(8.0, 3.0, 8.0, 5.5),
                Dot(8.0, 2.5, 1.1),
                Dot(6.0, 9.5, 1.1),
                Dot(10.0, 9.5, 1.1),
            ],
            Glyph::HamletAgent => &[
                Ring(8.0, 5.0, 2.75),
                Arc(8.0, 14.0, 5.5, 180.0, 360.0),
                Line(2.5, 14.0, 13.5, 14.0),
            ],
            Glyph::Sliders => &[
                Line(2.5, 5.0, 13.5, 5.0),
                Line(2.5, 11.0, 13.5, 11.0),
                Dot(5.5, 5.0, 2.0),
                Dot(10.5, 11.0, 2.0),
            ],
            Glyph::ToEnd => &[
                Line(8.0, 2.5, 8.0, 10.5),
                Path(&[[4.5, 7.5], [8.0, 11.0], [11.5, 7.5]]),
                Line(3.0, 13.5, 13.0, 13.5),
            ],
            Glyph::Lower => &[
                Line(8.0, 2.5, 8.0, 9.5),
                Path(&[[5.0, 6.5], [8.0, 9.5], [11.0, 6.5]]),
                Path(&[
                    [2.5, 10.5],
                    [2.5, 13.5],
                    [13.5, 13.5],
                    [13.5, 10.5],
                ]),
            ],
            Glyph::Power => &[
                Arc(8.0, 8.5, 5.5, 305.0, 595.0),
                Line(8.0, 2.0, 8.0, 8.0),
            ],
            Glyph::Leave => &[
                Path(&[
                    [9.0, 3.0],
                    [3.0, 3.0],
                    [3.0, 13.0],
                    [9.0, 13.0],
                ]),
                Line(7.0, 8.0, 14.0, 8.0),
                Path(&[[11.0, 5.0], [14.0, 8.0], [11.0, 11.0]]),
            ],
            Glyph::Restore => &[
                Arc(8.0, 9.0, 5.0, 255.0, 535.0),
                Path(&[[9.13, 5.57], [6.71, 4.17], [8.11, 1.75]]),
            ],
            Glyph::Book => &[
                Line(8.0, 4.5, 8.0, 13.5),
                Path(&[
                    [8.0, 4.5],
                    [5.5, 3.0],
                    [2.0, 3.0],
                    [2.0, 12.0],
                    [5.5, 12.0],
                    [8.0, 13.5],
                ]),
                Path(&[
                    [8.0, 4.5],
                    [10.5, 3.0],
                    [14.0, 3.0],
                    [14.0, 12.0],
                    [10.5, 12.0],
                    [8.0, 13.5],
                ]),
            ],
            Glyph::Aim => &[
                Ring(8.0, 8.0, 4.25),
                Dot(8.0, 8.0, 1.1),
                Line(8.0, 1.5, 8.0, 3.75),
                Line(8.0, 12.25, 8.0, 14.5),
                Line(1.5, 8.0, 3.75, 8.0),
                Line(12.25, 8.0, 14.5, 8.0),
            ],
            Glyph::Clock => &[
                Ring(8.0, 8.0, 6.0),
                Path(&[[8.0, 4.75], [8.0, 8.0], [10.5, 9.5]]),
            ],
            Glyph::Sun => &[
                Ring(8.0, 8.0, 2.75),
                Line(13.0, 8.0, 14.75, 8.0),
                Line(11.54, 11.54, 12.77, 12.77),
                Line(8.0, 13.0, 8.0, 14.75),
                Line(4.46, 11.54, 3.23, 12.77),
                Line(3.0, 8.0, 1.25, 8.0),
                Line(4.46, 4.46, 3.23, 3.23),
                Line(8.0, 3.0, 8.0, 1.25),
                Line(11.54, 4.46, 12.77, 3.23),
            ],
            Glyph::Lens => {
                &[Ring(7.0, 7.0, 4.5), Line(10.4, 10.4, 13.75, 13.75)]
            }
            Glyph::ZoomIn => &[
                Ring(7.0, 7.0, 4.5),
                Line(10.4, 10.4, 13.75, 13.75),
                Line(7.0, 5.0, 7.0, 9.0),
                Line(5.0, 7.0, 9.0, 7.0),
            ],
            Glyph::Play => {
                &[Loop(&[[5.0, 3.0], [13.0, 8.0], [5.0, 13.0]])]
            }
            Glyph::Globe => &[
                Ring(8.0, 8.0, 6.0),
                Line(2.0, 8.0, 14.0, 8.0),
                Curve(8.0, 2.0, 2.5, 8.0, 8.0, 14.0),
                Curve(8.0, 2.0, 13.5, 8.0, 8.0, 14.0),
            ],
            Glyph::Chevron => {
                &[Path(&[[4.0, 10.0], [8.0, 6.0], [12.0, 10.0]])]
            }
            Glyph::Into => {
                &[Path(&[[6.0, 4.0], [10.0, 8.0], [6.0, 12.0]])]
            }
            Glyph::Down => {
                &[Path(&[[4.0, 6.0], [8.0, 10.0], [12.0, 6.0]])]
            }
            Glyph::More => &[
                Dot(3.5, 8.0, 1.25),
                Dot(8.0, 8.0, 1.25),
                Dot(12.5, 8.0, 1.25),
            ],
            Glyph::Menu => &[
                Line(3.0, 4.5, 13.0, 4.5),
                Line(3.0, 8.0, 13.0, 8.0),
                Line(3.0, 11.5, 13.0, 11.5),
            ],
            Glyph::Folder => &[Loop(&[
                [2.0, 3.5],
                [6.25, 3.5],
                [7.75, 5.25],
                [14.0, 5.25],
                [14.0, 12.75],
                [2.0, 12.75],
            ])],
            Glyph::Compass => &[
                Loop(&[
                    [8.0, 2.0],
                    [10.5, 8.0],
                    [8.0, 14.0],
                    [5.5, 8.0],
                ]),
                Fill(&[[8.0, 2.0], [10.5, 8.0], [5.5, 8.0]]),
            ],
            Glyph::Eye => &[
                Curve(1.75, 8.0, 8.0, 2.5, 14.25, 8.0),
                Curve(1.75, 8.0, 8.0, 13.5, 14.25, 8.0),
                Ring(8.0, 8.0, 2.25),
            ],
            Glyph::Mountains => &[Loop(&[
                [1.75, 12.5],
                [5.75, 5.0],
                [8.75, 9.5],
                [10.75, 7.0],
                [14.25, 12.5],
            ])],
            Glyph::Rays => &[
                Ring(3.75, 3.75, 2.0),
                Line(6.75, 4.75, 14.0, 8.0),
                Line(6.25, 6.25, 12.75, 12.75),
                Line(4.75, 6.75, 8.0, 14.0),
            ],
            Glyph::Halo => {
                &[Dot(8.0, 8.0, 2.0), Ring(8.0, 8.0, 5.75)]
            }
            Glyph::Scatter => &[
                Line(1.75, 8.0, 6.5, 8.0),
                Dot(8.5, 8.0, 1.25),
                Line(10.75, 5.75, 13.5, 3.0),
                Line(11.25, 8.0, 14.25, 8.0),
                Line(10.75, 10.25, 13.5, 13.0),
            ],
            Glyph::Drop => &[Loop(&[
                [8.0, 1.75],
                [11.25, 7.0],
                [12.0, 9.75],
                [11.0, 12.75],
                [8.0, 14.25],
                [5.0, 12.75],
                [4.0, 9.75],
                [4.75, 7.0],
            ])],
            Glyph::Rise => &[
                Line(8.0, 11.0, 8.0, 2.25),
                Path(&[[4.75, 5.5], [8.0, 2.25], [11.25, 5.5]]),
                Line(3.0, 13.75, 13.0, 13.75),
            ],
            Glyph::Star => &[Loop(&STAR)],
            Glyph::Starred => &[Loop(&STAR), Fill(&STAR)],
            Glyph::Send => &[
                Line(8.0, 13.0, 8.0, 3.0),
                Path(&[[4.0, 7.0], [8.0, 3.0], [12.0, 7.0]]),
            ],
            Glyph::Tree => &[
                Ring(8.0, 3.75, 1.75),
                Ring(3.75, 12.25, 1.75),
                Ring(12.25, 12.25, 1.75),
                Path(&[
                    [8.0, 5.5],
                    [8.0, 8.0],
                    [3.75, 8.0],
                    [3.75, 10.5],
                ]),
                Path(&[[8.0, 8.0], [12.25, 8.0], [12.25, 10.5]]),
            ],
            Glyph::Face => &[
                Ring(8.0, 8.0, 6.0),
                Dot(5.9, 6.6, 0.9),
                Dot(10.1, 6.6, 0.9),
                Arc(8.0, 8.25, 3.25, 30.0, 150.0),
            ],
            Glyph::Tower => &[
                Loop(&[
                    [4.0, 13.75],
                    [4.0, 2.5],
                    [6.25, 2.5],
                    [6.25, 4.5],
                    [9.75, 4.5],
                    [9.75, 2.5],
                    [12.0, 2.5],
                    [12.0, 13.75],
                ]),
                Path(&[[6.75, 13.75], [6.75, 10.5]]),
                Arc(8.0, 10.5, 1.25, 180.0, 360.0),
                Path(&[[9.25, 10.5], [9.25, 13.75]]),
            ],
            Glyph::Profile => &[
                Loop(&[
                    [2.0, 6.0],
                    [8.0, 3.25],
                    [14.0, 6.0],
                    [8.0, 8.75],
                ]),
                Path(&[
                    [4.5, 7.25],
                    [4.5, 11.0],
                    [8.0, 12.75],
                    [11.5, 11.0],
                    [11.5, 7.25],
                ]),
                Line(14.0, 6.0, 14.0, 10.0),
            ],
            Glyph::Key => &[
                Ring(5.0, 8.0, 3.0),
                Line(8.0, 8.0, 14.0, 8.0),
                Line(12.5, 8.0, 12.5, 10.75),
                Line(10.25, 8.0, 10.25, 10.0),
            ],
            Glyph::Speaker => &[
                Loop(&[
                    [2.5, 6.0],
                    [5.0, 6.0],
                    [8.5, 3.0],
                    [8.5, 13.0],
                    [5.0, 10.0],
                    [2.5, 10.0],
                ]),
                Arc(9.0, 8.0, 2.5, -45.0, 45.0),
                Arc(9.0, 8.0, 4.75, -45.0, 45.0),
            ],
            Glyph::Anchor => &[
                Ring(8.0, 3.5, 1.5),
                Line(8.0, 5.0, 8.0, 13.75),
                Line(5.25, 7.0, 10.75, 7.0),
                Arc(8.0, 8.5, 5.25, 20.0, 160.0),
            ],
            Glyph::Fast => &[
                Path(&[[3.0, 4.0], [7.0, 8.0], [3.0, 12.0]]),
                Path(&[[8.5, 4.0], [12.5, 8.0], [8.5, 12.0]]),
            ],
            Glyph::Merge => &[
                Dot(4.0, 3.5, 1.6),
                Dot(4.0, 12.5, 1.6),
                Ring(12.0, 8.0, 1.6),
                Line(4.0, 5.1, 4.0, 10.9),
                Curve(4.0, 5.1, 4.0, 8.0, 10.4, 8.0),
            ],
            Glyph::Worker => &[
                Round(2.5, 2.5, 13.5, 6.5, 1.25),
                Round(6.75, 6.5, 9.25, 13.5, 1.0),
            ],
            Glyph::Picture => &[
                Round(2.0, 2.75, 14.0, 13.25, 1.75),
                Dot(5.5, 6.25, 1.0),
                Path(&[
                    [2.5, 12.0],
                    [6.0, 8.75],
                    [9.0, 11.25],
                    [11.0, 9.5],
                    [13.5, 12.0],
                ]),
            ],
            Glyph::Pin => {
                &[Loop(&PIN), Line(6.76, 9.22, 3.22, 13.43)]
            }
            Glyph::Pinned => &[
                Loop(&PIN),
                Fill(&PIN),
                Line(6.76, 9.22, 3.22, 13.43),
            ],
            Glyph::Terminal => &[
                Round(1.75, 2.75, 14.25, 13.25, 1.5),
                Path(&[[4.5, 6.0], [6.75, 8.0], [4.5, 10.0]]),
                Line(8.25, 10.25, 11.5, 10.25),
            ],
            Glyph::Split => &[
                Round(1.75, 2.75, 14.25, 13.25, 1.5),
                Line(8.0, 2.75, 8.0, 13.25),
            ],
            Glyph::Sidebar => &[
                Round(1.75, 2.75, 14.25, 13.25, 1.5),
                Line(10.25, 2.75, 10.25, 13.25),
            ],
            Glyph::Lock => &[
                Round(3.5, 7.25, 12.5, 14.0, 1.5),
                Arc(8.0, 5.5, 2.5, 180.0, 360.0),
                Line(5.5, 5.5, 5.5, 7.25),
                Line(10.5, 5.5, 10.5, 7.25),
                Dot(8.0, 10.6, 1.0),
            ],
            Glyph::ShieldCheck => &[
                Path(&[[3.0, 4.0], [8.0, 2.0], [13.0, 4.0]]),
                Curve(3.0, 4.0, 2.5, 11.0, 8.0, 14.25),
                Curve(13.0, 4.0, 13.5, 11.0, 8.0, 14.25),
                Path(&[[5.75, 8.0], [7.25, 9.5], [10.25, 6.5]]),
            ],
            Glyph::ShieldOff => &[
                Path(&[[3.0, 4.0], [8.0, 2.0], [13.0, 4.0]]),
                Curve(3.0, 4.0, 2.5, 11.0, 8.0, 14.25),
                Curve(13.0, 4.0, 13.5, 11.0, 8.0, 14.25),
                Line(2.75, 2.5, 13.25, 13.5),
            ],
            Glyph::ShieldAlert => &[
                Path(&[[3.0, 4.0], [8.0, 2.0], [13.0, 4.0]]),
                Curve(3.0, 4.0, 2.5, 11.0, 8.0, 14.25),
                Curve(13.0, 4.0, 13.5, 11.0, 8.0, 14.25),
                Line(8.0, 5.25, 8.0, 8.25),
                Dot(8.0, 10.75, 0.9),
            ],
            Glyph::Crop => &[
                Path(&[[4.5, 1.5], [4.5, 11.5], [14.5, 11.5]]),
                Path(&[[1.5, 4.5], [11.5, 4.5], [11.5, 14.5]]),
            ],
            Glyph::Code => &[
                Path(&[[5.0, 4.5], [1.5, 8.0], [5.0, 11.5]]),
                Path(&[[11.0, 4.5], [14.5, 8.0], [11.0, 11.5]]),
                Line(9.25, 3.0, 6.75, 13.0),
            ],
            Glyph::Tag => &[Loop(&TAG), Dot(5.6, 5.6, 1.1)],
            Glyph::Fork => &[
                Dot(4.0, 12.5, 1.6),
                Dot(4.0, 3.5, 1.6),
                Ring(12.0, 3.5, 1.6),
                Line(4.0, 5.1, 4.0, 10.9),
                Curve(4.0, 10.0, 12.0, 10.0, 12.0, 5.1),
            ],
            Glyph::Ahead => &[
                Line(4.5, 13.5, 4.5, 2.5),
                Curve(4.5, 11.0, 11.5, 10.0, 11.5, 3.0),
                Path(&[[9.25, 5.0], [11.5, 2.75], [13.75, 5.0]]),
            ],
            Glyph::Undo => &[
                Path(&[[5.5, 3.0], [2.75, 5.75], [5.5, 8.5]]),
                Line(2.75, 5.75, 9.5, 5.75),
                Arc(9.5, 9.25, 3.5, 270.0, 450.0),
                Line(9.5, 12.75, 6.5, 12.75),
            ],
            Glyph::Copy => &[
                Round(5.5, 5.5, 13.5, 13.5, 1.5),
                Arc(4.0, 4.0, 1.5, 180.0, 270.0),
                Line(4.0, 2.5, 10.5, 2.5),
                Line(2.5, 4.0, 2.5, 10.5),
            ],
            Glyph::Filter => &[Loop(&FILTER)],
            Glyph::Unfold => &[
                Path(&[[5.0, 5.5], [8.0, 2.5], [11.0, 5.5]]),
                Path(&[[5.0, 10.5], [8.0, 13.5], [11.0, 10.5]]),
            ],
            Glyph::Radio => &[Ring(8.0, 8.0, 7.0)],
            Glyph::RadioPicked => {
                &[Ring(8.0, 8.0, 7.0), Dot(8.0, 8.0, 3.5)]
            }
            Glyph::Mic => &[
                Round(6.0, 1.75, 10.0, 9.0, 2.0),
                Arc(8.0, 7.0, 4.75, 0.0, 180.0),
                Line(8.0, 11.75, 8.0, 14.25),
                Line(5.5, 14.25, 10.5, 14.25),
            ],
        }
    }
}

/// The chevron of a part that folds: right while shut, down while
/// `open`, turned in place so what holds it is never built again.
pub fn fold_mark(size: f32, open: impl Into<Prop<bool>>) -> Icon {
    glyph(Glyph::Chevron, size).tone(Tone::Faint).rotation(
        open.into().map(|open| if open { 180.0 } else { 90.0 }),
    )
}

/// `which` as an icon with a side of `size`. The open ring of
/// [`Glyph::Progress`] spins like a loading ring, with its dot still,
/// wherever it is drawn.
pub fn glyph(which: Glyph, size: f32) -> Icon {
    let drawn = icon(which.image(size)).size(size);
    if which == Glyph::Progress {
        drawn.rotation(derived(spin).when(every_frame()))
    } else {
        drawn
    }
}

/// The cross that closes a tab of the dock and the plus that adds
/// one.
pub fn dock() -> DockIcons {
    DockIcons {
        close: Some(Glyph::Cross.image(12.0)),
        add: Some(Glyph::Plus.image(14.0)),
    }
}

/// The width of a stroke, in the interface's pixels, of an icon with
/// a side of `size`. It grows more slowly than the icon, as the
/// stems of letters do.
fn weight(size: f32) -> f32 {
    (size * 0.1).clamp(1.25, 1.8)
}

fn to_line(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let along = b - a;
    let t = ((p - a).dot(along) / along.length_squared().max(1e-6))
        .clamp(0.0, 1.0);
    p.distance(a + along * t)
}

fn to_path(p: Vec2, points: &[[f32; 2]], closed: bool) -> f32 {
    let ends = points.iter().skip(1).chain(
        closed.then_some(points.first()).into_iter().flatten(),
    );
    points
        .iter()
        .zip(ends)
        .map(|(a, b)| to_line(p, Vec2::from(*a), Vec2::from(*b)))
        .fold(f32::MAX, f32::min)
}

fn to_curve(p: Vec2, a: Vec2, bend: Vec2, b: Vec2) -> f32 {
    const STEPS: usize = 12;
    let at = |step: usize| {
        let t = step as f32 / STEPS as f32;
        a.lerp(bend, t).lerp(bend.lerp(b, t), t)
    };
    (0..STEPS)
        .map(|step| to_line(p, at(step), at(step + 1)))
        .fold(f32::MAX, f32::min)
}

fn to_arc(
    p: Vec2,
    centre: Vec2,
    radius: f32,
    from: f32,
    to: f32,
) -> f32 {
    let out = p - centre;
    let angle = out.y.atan2(out.x).to_degrees();
    if (angle - from).rem_euclid(360.0) <= to - from {
        return (out.length() - radius).abs();
    }
    let end = |angle: f32| {
        centre + Vec2::from_angle(angle.to_radians()) * radius
    };
    p.distance(end(from)).min(p.distance(end(to)))
}

fn to_round(p: Vec2, min: Vec2, max: Vec2, radius: f32) -> f32 {
    let half = (max - min) / 2.0 - Vec2::splat(radius);
    let out = (p - (min + max) / 2.0).abs() - half;
    let signed =
        out.max(Vec2::ZERO).length() + out.x.max(out.y).min(0.0);
    (signed - radius).abs()
}

/// The distance from `p` to the edge of a polygon, negative inside.
fn in_polygon(p: Vec2, points: &[[f32; 2]]) -> f32 {
    let mut inside = false;
    let mut last = Vec2::from(points[points.len() - 1]);
    for point in points {
        let point = Vec2::from(*point);
        if (point.y > p.y) != (last.y > p.y)
            && p.x
                < (last.x - point.x) * (p.y - point.y)
                    / (last.y - point.y)
                    + point.x
        {
            inside = !inside;
        }
        last = point;
    }
    let edge = to_path(p, points, true);
    if inside { -edge } else { edge }
}

/// The share of the pixel at `p` an icon's ink covers, where `stroke`
/// is the width of a stroke and `pixel` the side of a pixel.
fn ink(shapes: &[Shape], p: Vec2, stroke: f32, pixel: f32) -> f32 {
    let mut away = f32::MAX;
    for shape in shapes {
        let half = stroke / 2.0;
        let d = match *shape {
            Line(ax, ay, bx, by) => {
                to_line(p, Vec2::new(ax, ay), Vec2::new(bx, by))
                    - half
            }
            Path(points) => to_path(p, points, false) - half,
            Loop(points) => to_path(p, points, true) - half,
            Curve(ax, ay, cx, cy, bx, by) => {
                to_curve(
                    p,
                    Vec2::new(ax, ay),
                    Vec2::new(cx, cy),
                    Vec2::new(bx, by),
                ) - half
            }
            Arc(x, y, radius, from, to) => {
                to_arc(p, Vec2::new(x, y), radius, from, to) - half
            }
            Ring(x, y, radius) => {
                (p.distance(Vec2::new(x, y)) - radius).abs() - half
            }
            Round(ax, ay, bx, by, radius) => {
                to_round(
                    p,
                    Vec2::new(ax, ay),
                    Vec2::new(bx, by),
                    radius,
                ) - half
            }
            Dot(x, y, radius) => p.distance(Vec2::new(x, y)) - radius,
            Fill(points) => in_polygon(p, points),
        };
        away = away.min(d);
    }
    (0.5 - away / pixel).clamp(0.0, 1.0)
}

/// The image of a ring the size of [`Glyph::Progress`]'s, drawn from
/// the top clockwise `share` of the way round, for a side of `size`,
/// to be tinted.
pub fn share_ring(share: f32, size: f32) -> Handle<Image> {
    let drawn = SIZES
        .iter()
        .position(|drawn| *drawn >= size)
        .unwrap_or(SIZES.len() - 1);
    let step =
        (share.clamp(0.0, 1.0) * SHARES as f32).round() as usize;
    // An arc of any share shows at least one step of it.
    let step = if share > 0.0 { step.max(1) } else { 0 };
    share_handle(step, drawn)
}

fn share_handle(step: usize, drawn: usize) -> Handle<Image> {
    let at = (step * SIZES.len() + drawn) as u128;
    Handle::from(Uuid::from_u128(FIRST_SHARE + at))
}

/// The shapes of a share ring `step` steps of [`SHARES`] round.
fn share_shapes(step: usize) -> Vec<Shape> {
    let (x, y, radius) = (8.0, 8.0, 5.75);
    match step {
        0 => Vec::new(),
        SHARES => vec![Ring(x, y, radius)],
        step => {
            let turn = step as f32 / SHARES as f32 * 360.0;
            vec![Arc(x, y, radius, 270.0, 270.0 + turn)]
        }
    }
}

/// `which` in white, for a side of `size`.
fn drawing(which: Glyph, size: f32) -> Image {
    drawing_of(which.shapes(), size)
}

/// `shapes` in white, for a side of `size`.
fn drawing_of(shapes: &[Shape], size: f32) -> Image {
    let side = (size * DENSITY).round() as usize;
    let pixel = GRID / side as f32;
    let stroke = weight(size) * GRID / size;
    let mut data = vec![255u8; side * side * 4];
    for y in 0..side {
        for x in 0..side {
            let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5) * pixel;
            data[(y * side + x) * 4 + 3] =
                (ink(shapes, p, stroke, pixel) * 255.0).round() as u8;
        }
    }
    Image::new(
        Extent3d {
            width: side as u32,
            height: side as u32,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

/// Draws every icon and every step of the share ring at every size.
pub fn draw(mut images: ResMut<Assets<Image>>) {
    for (drawn, size) in SIZES.into_iter().enumerate() {
        for which in Glyph::ALL {
            let _ = images
                .insert(&which.drawing(drawn), drawing(which, size));
        }
        for step in 0..=SHARES {
            let _ = images.insert(
                &share_handle(step, drawn),
                drawing_of(&share_shapes(step), size),
            );
        }
    }
}
