//! The Lighthouse as meshes, built as a hamlet's lighthouse would
//! have been and tucked into the cove at the foot of the cliff: a
//! round plinth of rock out of the water, an eight-sided tower of
//! rough stone that a timber walkway winds up about to the height of
//! the terrace, a timber-framed stage over it, a gallery of planks on
//! braces, a watch room of boards, a second gallery, the lantern of
//! glass between timber posts, and a steep pointed roof of slate. A
//! broad timber platform wraps its landward side at the terrace's
//! height, with the keeper's house on it against the tower. Every
//! part is a closed solid, so that none shows a hole from any side.
//! Its middle at the top of its plinth is its origin, level with the
//! pier's deck, and its +Z is the way out to sea. The beams its lamp
//! throws while the Hand works are apart.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use super::hall::timber;
use crate::generator::house::{self, TownStyle};
use crate::generator::land::Cove;
use crate::meshes::{Meshing, Rng};
use crate::palette::Palette;

/// The radius of the plinth, the widest the Lighthouse is, and how
/// deep it reaches under its top.
pub(crate) const PLINTH: f32 = 3.7;
const PLINTH_DEPTH: f32 = 4.5;

/// The corner radius of the tower's stone base, where the walkway
/// winds about it, and of the timber stage over it.
const BASE: f32 = 2.0;
const STAGE: f32 = 1.75;

/// The heights of the timber stage and the watch room, the lantern's
/// glass, and the roof over it.
const STAGE_HEIGHT: f32 = 4.2;
const WATCH_HEIGHT: f32 = 1.5;
const LANTERN_HEIGHT: f32 = 1.3;
const ROOF_HEIGHT: f32 = 2.4;

/// The thickness of a gallery's deck.
const DECK: f32 = 0.16;

/// The walkway: the radius of the tower's face it runs from, of its
/// outer edge and of the line one walks it on, how thick it is and
/// the slope it climbs at, about.
const RAMP_INNER: f32 = 1.75;
const RAMP_OUTER: f32 = 3.4;
const RAMP_MIDDLE: f32 = 2.65;
const RAMP_THICK: f32 = 0.18;
const GRADE: f32 = 0.2;

/// How far from the Lighthouse's middle the platform at the top of
/// the walkway reaches back into the terrace, past the cove's wall,
/// and how far round the tower it reaches each way from the landward
/// side, in radians.
const PLATFORM: f32 = Cove::HEAD + Cove::EASE + Cove::WANDER + 1.8;
const PLATFORM_SPREAD: f32 = 1.2;

/// Where one walking up from the pier steps off the platform onto
/// the terrace, out from the Lighthouse's middle.
pub(crate) const LANDING: f32 = PLATFORM + 0.6;

/// The length of a beam and its radius at its far end.
const BEAM: (f32, f32) = (40.0, 2.6);

/// The walkway about the tower, which climbs `rise` from the plinth
/// to the terrace's height. It starts on the side of the plinth
/// toward the sea, where the pier meets it, and turns the way of
/// `turn` to end on the side toward the land, at the platform.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spiral {
    rise: f32,
    turn: f32,
}

impl Spiral {
    /// The walkway that climbs `rise`, turning half a turn and as
    /// many whole turns again as keep it to about [`GRADE`].
    pub(crate) fn new(rise: f32) -> Self {
        let whole = ((rise / (GRADE * RAMP_MIDDLE) - PI) / TAU)
            .round()
            .max(0.0);
        Self {
            rise,
            turn: PI + TAU * whole,
        }
    }

    /// The angle about the tower `share` of the way up, from +X
    /// toward +Z.
    fn angle(&self, share: f32) -> f32 {
        FRAC_PI_2 + self.turn * share
    }

    /// The point `radius` out on the walkway's top `share` of the
    /// way up, in the tower's frame.
    fn at(&self, share: f32, radius: f32) -> Vec3 {
        let a = self.angle(share);
        Vec3::new(
            a.cos() * radius,
            self.rise * share,
            a.sin() * radius,
        )
    }

    /// The way up the walkway's middle in the tower's frame, from the
    /// foot to the top, a point every few metres.
    pub(crate) fn way(&self) -> Vec<Vec3> {
        let steps = (self.turn * RAMP_MIDDLE / 1.5).ceil() as usize;
        (0..=steps)
            .map(|k| self.at(k as f32 / steps as f32, RAMP_MIDDLE))
            .collect()
    }

    /// A point on the plinth just short of where the walkway sets
    /// off, from which one steps onto it along its way.
    pub(crate) fn foot(&self) -> Vec3 {
        let a = FRAC_PI_2 - 0.4;
        Vec3::new(a.cos() * RAMP_MIDDLE, 0.0, a.sin() * RAMP_MIDDLE)
    }

    /// Where one steps off the top of the walkway onto the platform:
    /// at its outer edge, toward the land.
    pub(crate) fn off(&self) -> Vec3 {
        Vec3::new(0.0, self.rise, -(RAMP_OUTER - 0.1))
    }

    /// The height of the top of the stone base, over the walkway's
    /// end.
    fn base_top(&self) -> f32 {
        self.rise + 0.9
    }

    /// The heights of the first gallery's deck, the second's, and the
    /// top of the lantern's glass.
    fn levels(&self) -> (f32, f32, f32) {
        let first = self.base_top() + STAGE_HEIGHT + DECK;
        let second = first + WATCH_HEIGHT + DECK;
        (first, second, second + LANTERN_HEIGHT)
    }
}

/// The height of the lamp in the lantern over the plinth.
pub(super) fn lamp(spiral: &Spiral) -> f32 {
    let (_, second, head) = spiral.levels();
    (second + head) * 0.5
}

/// Where the Hand's robot stands: on the second gallery, outside the
/// lantern on its seaward face.
pub(super) fn lookout(spiral: &Spiral) -> Vec3 {
    let (_, second, _) = spiral.levels();
    Vec3::new(0.0, second, 1.45)
}

/// The height of the tower over its plinth to the top of its finial.
pub(super) fn height(spiral: &Spiral) -> f32 {
    spiral.levels().2 + ROOF_HEIGHT + 0.8
}

/// The reach of the Lighthouse from its middle: the plinth's.
pub(super) const REACH: f32 = PLINTH;

/// The corner of an eight-sided round `k` of radius `r`, turned so
/// that a face looks along each axis.
fn corner(k: usize, r: f32) -> Vec2 {
    let a = (k as f32 + 0.5) / 8.0 * TAU;
    Vec2::new(a.cos(), a.sin()) * r
}

/// An eight-sided band from radius `r.0` at the height `y.0` to `r.1`
/// at `y.1`, each face flat and coloured by `colour`.
fn band(
    m: &mut Meshing,
    r: (f32, f32),
    y: (f32, f32),
    colour: impl Fn(usize) -> Vec3,
) {
    for k in 0..8 {
        let (a, b) = (corner(k, 1.0), corner(k + 1, 1.0));
        let p =
            |c: Vec2, r: f32, y: f32| Vec3::new(c.x * r, y, c.y * r);
        let out = (a + b) * 0.5;
        m.face(
            [
                p(a, r.0, y.0),
                p(b, r.0, y.0),
                p(b, r.1, y.1),
                p(a, r.1, y.1),
            ],
            Vec3::new(out.x, 0.0, out.y),
            colour(k),
        );
    }
}

/// An eight-sided flat round of radius `r` at the height `y`, facing
/// up or down.
fn lid(m: &mut Meshing, r: f32, y: f32, up: bool, colour: Vec3) {
    let toward = if up { Vec3::Y } else { Vec3::NEG_Y };
    for k in 0..8 {
        let (a, b) = (corner(k, r), corner(k + 1, r));
        let middle = Vec3::Y * y;
        m.face(
            [
                middle,
                Vec3::new(a.x, y, a.y),
                Vec3::new(b.x, y, b.y),
                middle,
            ],
            toward,
            colour,
        );
    }
}

/// An eight-sided deck of planks, `r` out at its corners, its top at
/// `y`, on a timber brace under each corner from the tower's face at
/// radius `wall`, with a rail of timber about it.
fn gallery(
    m: &mut Meshing,
    pal: &Palette,
    r: f32,
    y: f32,
    wall: f32,
) {
    let (wood, dark) = (pal.timber, pal.timber_dark);
    band(m, (r, r), (y - DECK, y), |_| dark);
    lid(m, r, y, true, wood);
    lid(m, r, y - DECK, false, dark);
    for k in 0..8 {
        let a = corner(k, 1.0);
        let out = Vec3::new(a.x, 0.0, a.y);
        // A brace from low on the wall out to the deck's corner.
        let from = out * wall + Vec3::Y * (y - 1.0);
        let to = out * (r - 0.15) + Vec3::Y * (y - DECK);
        let along = to - from;
        m.rbox(
            (from + to) * 0.5,
            Vec3::new(0.06, along.length() * 0.5, 0.06),
            0.015,
            Quat::from_rotation_arc(Vec3::Y, along.normalize()),
            dark,
            0.0,
        );
        // A post at the corner, and a rail to the next.
        let post = out * (r - 0.08);
        m.rbox(
            post + Vec3::Y * (y + 0.45),
            Vec3::new(0.06, 0.45, 0.06),
            0.015,
            Quat::from_rotation_y(-(k as f32 + 0.5) / 8.0 * TAU),
            dark,
            0.0,
        );
        let next = corner(k + 1, r - 0.08);
        let next = Vec3::new(next.x, 0.0, next.y);
        for h in [0.45, 0.88] {
            let (p, q) =
                (post + Vec3::Y * (y + h), next + Vec3::Y * (y + h));
            let along = q - p;
            m.rbox(
                (p + q) * 0.5,
                Vec3::new(along.length() * 0.5, 0.035, 0.035),
                0.01,
                Quat::from_rotation_arc(Vec3::X, along.normalize()),
                wood,
                0.0,
            );
        }
    }
}

/// The stone, timber, plaster and slate of the Lighthouse, its
/// walkway and its platform, and apart from them the glass of its
/// windows and its lantern, which burn while the Hand works.
pub(super) fn build(
    pal: &Palette,
    spiral: &Spiral,
    ways: [Vec2; 2],
) -> (Mesh, Mesh) {
    let (mut m, mut glass) = (Meshing::new(), Meshing::new());
    let mut rng = Rng::seeded("the Lighthouse");
    let (stone, shade) = (pal.limestone, pal.limestone_shade);
    let dark = pal.timber_dark;
    let base_top = spiral.base_top();
    let (first, second, head) = spiral.levels();

    // The plinth, out of the water, darker where the sea wets it, its
    // top running in under the tower.
    m.lathe(
        Vec3::ZERO,
        &[(PLINTH + 0.3, -PLINTH_DEPTH), (PLINTH, -0.9)],
        28,
        |_, s| pal.rock_dark.lerp(shade, (s % 3) as f32 * 0.15),
    );
    m.lathe(
        Vec3::ZERO,
        &[(PLINTH, -0.9), (PLINTH, -0.06), (PLINTH - 0.06, 0.0)],
        28,
        |_, s| shade.lerp(stone, (s % 3) as f32 * 0.2),
    );
    m.lathe(
        Vec3::ZERO,
        &[(PLINTH - 0.06, 0.0), (BASE - 0.4, 0.0)],
        28,
        |_, _| stone,
    );

    // The base: eight faces of rough stone in courses, each stone its
    // own shade, a few standing proud, up to a corbelled ledge.
    let course = 0.5;
    let courses = (base_top / course).ceil() as usize;
    let rock = pal.rock.lerp(stone, 0.45);
    for c in 0..courses {
        let (y0, y1) = (
            c as f32 * course,
            ((c + 1) as f32 * course).min(base_top),
        );
        let shades =
            (0..8).map(|_| rng.range(0.82, 1.08)).collect::<Vec<_>>();
        band(&mut m, (BASE, BASE), (y0, y1), |k| rock * shades[k]);
    }
    for _ in 0..28 {
        let k = (rng.f() * 8.0) as usize % 8;
        let (a, b) = (corner(k, BASE), corner(k + 1, BASE));
        let along = rng.range(0.15, 0.85);
        let at = a.lerp(b, along);
        let out = ((a + b) * 0.5).normalize();
        let y = rng.range(0.4, base_top - 0.4);
        m.rbox(
            Vec3::new(at.x + out.x * 0.04, y, at.y + out.y * 0.04),
            Vec3::new(
                rng.range(0.16, 0.28),
                rng.range(0.1, 0.17),
                0.08,
            ),
            0.03,
            Quat::from_rotation_y(
                -(k as f32 + 1.0) / 8.0 * TAU + FRAC_PI_2,
            ),
            rock * rng.range(0.78, 1.0),
            0.0,
        );
    }
    band(
        &mut m,
        (BASE, BASE + 0.18),
        (base_top - 0.05, base_top + 0.2),
        |_| shade,
    );
    band(
        &mut m,
        (BASE + 0.18, BASE + 0.18),
        (base_top + 0.2, base_top + 0.32),
        |_| shade,
    );
    lid(&mut m, BASE + 0.18, base_top + 0.32, true, shade);

    // The door at the foot, beside where the walkway sets off, under
    // a stone lintel and a little roof on brackets, a lantern beside
    // it and a mat before it.
    let turn = Quat::from_rotation_y(PI / 4.0);
    let face = BASE * (PI / 8.0).cos();
    let on =
        |x: f32, y: f32, z: f32| turn * Vec3::new(x, y, face + z);
    m.rbox(
        on(0.0, 0.95, 0.0),
        Vec3::new(0.42, 0.95, 0.06),
        0.03,
        turn,
        dark * 1.2,
        0.2,
    );
    for x in [-0.2f32, 0.2] {
        for y in [0.5f32, 1.4] {
            m.rbox(
                on(x, y, 0.07),
                Vec3::new(0.14, 0.025, 0.012),
                0.005,
                turn,
                pal.ink,
                0.0,
            );
        }
    }
    m.blob(
        on(0.3, 0.95, 0.09),
        Vec3::splat(0.04),
        3,
        0.0,
        0.0,
        |_| pal.brass,
    );
    m.rbox(
        on(0.0, 2.0, 0.03),
        Vec3::new(0.6, 0.12, 0.08),
        0.03,
        turn,
        shade,
        0.0,
    );
    m.slab(
        [
            on(-0.75, 2.55, 0.02),
            on(0.75, 2.55, 0.02),
            on(0.75, 2.2, 0.75),
            on(-0.75, 2.2, 0.75),
        ],
        turn * Vec3::new(0.0, 1.0, 0.3),
        0.06,
        pal.slate_roof,
    );
    for x in [-0.6f32, 0.6] {
        let (p, q) = (on(x, 1.85, 0.03), on(x, 2.25, 0.62));
        let along = q - p;
        m.rbox(
            (p + q) * 0.5,
            Vec3::new(0.04, along.length() * 0.5, 0.04),
            0.01,
            Quat::from_rotation_arc(Vec3::Y, along.normalize()),
            dark,
            0.0,
        );
    }
    let hang = on(0.78, 1.75, 0.22);
    crate::lantern::lantern_frame(
        &mut m, hang, 0.09, 0.22, pal.brass,
    );
    glass.tube(
        hang - Vec3::Y * 0.11,
        hang + Vec3::Y * 0.11,
        0.084,
        0.084,
        10,
        Vec3::ONE,
        true,
    );
    m.rbox(
        on(0.0, 0.02, 0.6),
        Vec3::new(0.5, 0.02, 0.32),
        0.01,
        turn,
        pal.livery[2] * 0.8,
        0.0,
    );

    ramp(&mut m, pal, spiral);
    platform(&mut m, &mut glass, &mut rng, pal, spiral, ways);

    // The timber stage: plaster between posts at the corners, a rail
    // at its sill and braces across, with a window on every other
    // face.
    let low = base_top + 0.32;
    let top = first - DECK;
    band(&mut m, (STAGE, STAGE), (low, top), |k| {
        pal.plaster * (0.97 + 0.03 * (k % 2) as f32)
    });
    let apothem = STAGE * (PI / 8.0).cos();
    for k in 0..8 {
        let (a, b) =
            (corner(k, STAGE + 0.02), corner(k + 1, STAGE + 0.02));
        let c = Vec3::new(a.x, 0.0, a.y);
        let d = Vec3::new(b.x, 0.0, b.y);
        let mid = (a + b) * 0.5;
        let out = Vec3::new(mid.x, 0.0, mid.y).normalize();
        timber(
            &mut m,
            pal,
            c + Vec3::Y * low,
            c + Vec3::Y * top,
            out,
        );
        let sill = low + (top - low) * 0.4;
        for y in [low + 0.05, sill, top - 0.05] {
            timber(
                &mut m,
                pal,
                c + Vec3::Y * y,
                d + Vec3::Y * y,
                out,
            );
        }
        if k % 2 == 0 {
            let turn = Quat::from_rotation_arc(Vec3::Z, out);
            let at = out * (apothem + 0.03) + Vec3::Y * (sill + 0.75);
            m.rbox(
                at,
                Vec3::new(0.24, 0.36, 0.04),
                0.015,
                turn,
                dark,
                0.0,
            );
            glass.rbox(
                at + out * 0.03,
                Vec3::new(0.17, 0.29, 0.02),
                0.01,
                turn,
                Vec3::ONE,
                0.0,
            );
        } else {
            timber(
                &mut m,
                pal,
                c + Vec3::Y * sill,
                d + Vec3::Y * (top - 0.05),
                out,
            );
            timber(
                &mut m,
                pal,
                d + Vec3::Y * sill,
                c + Vec3::Y * (top - 0.05),
                out,
            );
        }
    }

    // The first gallery, the watch room of boards over it, and the
    // second gallery.
    gallery(&mut m, pal, STAGE + 0.75, first, apothem);
    let watch = 1.3;
    band(
        &mut m,
        (watch, watch),
        (first - 0.02, second - DECK),
        |k| dark * (1.0 + 0.12 * (k % 2) as f32),
    );
    for k in [1, 5] {
        let (a, b) = (corner(k, watch), corner(k + 1, watch));
        let mid = (a + b) * 0.5;
        let out = Vec3::new(mid.x, 0.0, mid.y).normalize();
        let turn = Quat::from_rotation_arc(Vec3::Z, out);
        let at = out * (watch * (PI / 8.0).cos() + 0.02)
            + Vec3::Y * (first + WATCH_HEIGHT * 0.5);
        glass.rbox(
            at,
            Vec3::new(0.16, 0.24, 0.02),
            0.01,
            turn,
            Vec3::ONE,
            0.0,
        );
    }
    gallery(
        &mut m,
        pal,
        watch + 0.55,
        second,
        watch * (PI / 8.0).cos(),
    );

    // The lantern: glass on every face between timber posts, and a
    // sill and a head of timber.
    let lantern = 1.05;
    band(
        &mut glass,
        (lantern - 0.04, lantern - 0.04),
        (second, head),
        |_| Vec3::ONE,
    );
    lid(&mut glass, lantern - 0.04, second + 0.01, true, Vec3::ONE);
    for k in 0..8 {
        let c = corner(k, lantern);
        m.rbox(
            Vec3::new(c.x, (second + head) * 0.5, c.y),
            Vec3::new(0.06, (head - second) * 0.5, 0.06),
            0.015,
            Quat::from_rotation_y(-(k as f32 + 0.5) / 8.0 * TAU),
            dark,
            0.0,
        );
    }
    band(
        &mut m,
        (lantern + 0.06, lantern + 0.06),
        (head, head + 0.14),
        |_| dark,
    );

    // The roof: eight steep faces of slate out past the lantern,
    // their undersides of boards, and a spike with a pennant at its
    // peak.
    let (eave, peak) = (lantern + 0.6, head + 0.14 + ROOF_HEIGHT);
    for k in 0..8 {
        let (a, b) = (corner(k, eave), corner(k + 1, eave));
        let foot = head + 0.05;
        let p = Vec3::new(a.x, foot, a.y);
        let q = Vec3::new(b.x, foot, b.y);
        let tip = Vec3::Y * peak;
        let mid = (a + b) * 0.5;
        let out = Vec3::new(mid.x, ROOF_HEIGHT * 0.3, mid.y);
        m.face(
            [p, q, tip, tip],
            out,
            pal.slate_roof * (0.92 + 0.08 * (k % 2) as f32),
        );
        m.face(
            [
                p - Vec3::Y * 0.05,
                q - Vec3::Y * 0.05,
                Vec3::Y * (head + 0.14),
                Vec3::Y * (head + 0.14),
            ],
            -out,
            dark,
        );
        // A ridge of darker slate up each hip.
        m.tube(p, tip, 0.05, 0.03, 5, pal.slate_roof * 0.7, false);
    }
    let tip = height(spiral);
    m.tube(
        Vec3::Y * (peak - 0.1),
        Vec3::Y * tip,
        0.04,
        0.015,
        5,
        pal.ink,
        true,
    );
    m.blob(
        Vec3::Y * (peak + 0.12),
        Vec3::splat(0.09),
        3,
        0.0,
        0.0,
        |_| pal.brass,
    );
    m.slab(
        [
            Vec3::new(0.0, tip - 0.42, 0.0),
            Vec3::new(0.0, tip - 0.42, 0.55),
            Vec3::new(0.0, tip - 0.2, 0.45),
            Vec3::new(0.0, tip - 0.18, 0.0),
        ],
        Vec3::X,
        0.015,
        pal.terracotta,
    );
    (m.build(), glass.build())
}

/// The walkway winding up about the tower: a deck of planks from the
/// tower's face out to its edge, closed above, below and along the
/// edge, held on timber braces from the stone, with a timber rail
/// along its edge.
fn ramp(m: &mut Meshing, pal: &Palette, spiral: &Spiral) {
    let (wood, dark) = (pal.timber, pal.timber_dark);
    let steps = (spiral.turn / (TAU / 48.0)).ceil() as usize;
    let at = |k: usize, r: f32, dy: f32| {
        spiral.at(k as f32 / steps as f32, r) + Vec3::Y * dy
    };
    for k in 0..steps {
        let tint = wood * (0.9 + 0.1 * ((k * 5) % 3) as f32 / 2.0);
        let mid = (at(k, RAMP_MIDDLE, 0.0)
            + at(k + 1, RAMP_MIDDLE, 0.0))
            * 0.5;
        let out = Vec3::new(mid.x, 0.0, mid.z).normalize_or_zero();
        // The top, the underside and the edge.
        m.face(
            [
                at(k, RAMP_INNER, 0.0),
                at(k, RAMP_OUTER, 0.0),
                at(k + 1, RAMP_OUTER, 0.0),
                at(k + 1, RAMP_INNER, 0.0),
            ],
            Vec3::Y,
            tint,
        );
        m.face(
            [
                at(k, RAMP_INNER, -RAMP_THICK),
                at(k, RAMP_OUTER, -RAMP_THICK),
                at(k + 1, RAMP_OUTER, -RAMP_THICK),
                at(k + 1, RAMP_INNER, -RAMP_THICK),
            ],
            Vec3::NEG_Y,
            dark,
        );
        m.face(
            [
                at(k, RAMP_OUTER, 0.0),
                at(k, RAMP_OUTER, -RAMP_THICK),
                at(k + 1, RAMP_OUTER, -RAMP_THICK),
                at(k + 1, RAMP_OUTER, 0.0),
            ],
            out,
            dark,
        );
        // A brace under every third piece. The rail along the edge
        // stands open at each end, where one steps on from the
        // plinth and off onto the platform.
        let railed = (2..steps - 2).contains(&k);
        if k % 3 == 0 {
            let from = at(k, BASE - 0.1, -RAMP_THICK - 0.9);
            let to = at(k, RAMP_OUTER - 0.2, -RAMP_THICK);
            let along = to - from;
            m.rbox(
                (from + to) * 0.5,
                Vec3::new(0.06, along.length() * 0.5, 0.06),
                0.015,
                Quat::from_rotation_arc(Vec3::Y, along.normalize()),
                dark,
                0.0,
            );
            if railed {
                let post = at(k, RAMP_OUTER - 0.08, 0.0);
                m.rbox(
                    post + Vec3::Y * 0.45,
                    Vec3::new(0.05, 0.45, 0.05),
                    0.015,
                    Quat::IDENTITY,
                    dark,
                    0.0,
                );
            }
        }
        if railed {
            m.tube(
                at(k, RAMP_OUTER - 0.08, 0.88),
                at(k + 1, RAMP_OUTER - 0.08, 0.88),
                0.04,
                0.04,
                5,
                wood,
                false,
            );
        }
    }
    // The ends of the deck, closed.
    for (k, toward) in [(0, -1.0f32), (steps, 1.0)] {
        let a = spiral.angle(k as f32 / steps as f32);
        let along = Vec3::new(-a.sin(), 0.0, a.cos()) * toward;
        m.face(
            [
                at(k, RAMP_INNER, 0.0),
                at(k, RAMP_OUTER, 0.0),
                at(k, RAMP_OUTER, -RAMP_THICK),
                at(k, RAMP_INNER, -RAMP_THICK),
            ],
            along,
            dark,
        );
    }
}

/// A solid ring sector about the tower's middle: between the radii
/// `r`, the angles `a` and the heights `y`, closed on every side.
fn sector(
    m: &mut Meshing,
    r: (f32, f32),
    a: (f32, f32),
    y: (f32, f32),
    (top, side): (Vec3, Vec3),
) {
    let steps = ((a.1 - a.0) / (TAU / 64.0)).ceil() as usize;
    let at = |k: usize, r: f32, y: f32| {
        let a = a.0 + (a.1 - a.0) * k as f32 / steps as f32;
        Vec3::new(a.cos() * r, y, a.sin() * r)
    };
    for k in 0..steps {
        let tint = top * (0.9 + 0.1 * ((k * 5) % 3) as f32 / 2.0);
        m.face(
            [
                at(k, r.0, y.1),
                at(k, r.1, y.1),
                at(k + 1, r.1, y.1),
                at(k + 1, r.0, y.1),
            ],
            Vec3::Y,
            tint,
        );
        m.face(
            [
                at(k, r.0, y.0),
                at(k, r.1, y.0),
                at(k + 1, r.1, y.0),
                at(k + 1, r.0, y.0),
            ],
            Vec3::NEG_Y,
            side,
        );
        for (radius, toward) in [(r.0, -1.0f32), (r.1, 1.0)] {
            let middle =
                (at(k, radius, 0.0) + at(k + 1, radius, 0.0)) * 0.5;
            m.face(
                [
                    at(k, radius, y.0),
                    at(k, radius, y.1),
                    at(k + 1, radius, y.1),
                    at(k + 1, radius, y.0),
                ],
                middle * toward,
                side,
            );
        }
    }
    for (k, toward) in [(0, -1.0f32), (steps, 1.0)] {
        let angle = a.0 + (a.1 - a.0) * k as f32 / steps as f32;
        let along =
            Vec3::new(-angle.sin(), 0.0, angle.cos()) * toward;
        m.face(
            [
                at(k, r.0, y.0),
                at(k, r.1, y.0),
                at(k, r.1, y.1),
                at(k, r.0, y.1),
            ],
            along,
            side,
        );
    }
}

/// The platform at the top of the walkway: a broad half ring of
/// planks about the tower's landward side, level with the terrace, on
/// stone run back into the cliff, with a timber rail where it stands
/// over the walkway below and at each end over the cove, the keeper's
/// house on it against the tower, and a lamp, barrels and crates.
fn platform(
    m: &mut Meshing,
    glass: &mut Meshing,
    rng: &mut Rng,
    pal: &Palette,
    spiral: &Spiral,
    ways: [Vec2; 2],
) {
    let (wood, dark) = (pal.timber, pal.timber_dark);
    let top = spiral.rise - 0.01;
    let landward = 1.5 * PI;
    let (from, to) =
        (landward - PLATFORM_SPREAD, landward + PLATFORM_SPREAD);
    let inner = RAMP_OUTER - 0.05;
    sector(
        m,
        (inner, PLATFORM),
        (from, to),
        (top - 0.3, top),
        (wood, dark),
    );
    // Under it, where it meets the rock, it stands on stone run down
    // into the cliff.
    sector(
        m,
        (Cove::HEAD + 0.2, PLATFORM),
        (from, to),
        (top - 3.0, top - 0.3),
        (pal.limestone_shade, pal.limestone_shade),
    );
    // Braces under its inner edge, down to the stone base.
    for k in 0..7 {
        let a = from + (to - from) * (k as f32 + 0.5) / 7.0;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        let (p, q) = (
            out * (BASE - 0.1) + Vec3::Y * (top - 1.3),
            out * (inner + 0.4) + Vec3::Y * (top - 0.3),
        );
        let along = q - p;
        m.rbox(
            (p + q) * 0.5,
            Vec3::new(0.07, along.length() * 0.5, 0.07),
            0.015,
            Quat::from_rotation_arc(Vec3::Y, along.normalize()),
            dark,
            0.0,
        );
    }
    // The rail: along its inner edge past the walkway's end, where
    // the walkway's last turn lies a storey below, and along each
    // end.
    let rail = |p: Vec3, q: Vec3, m: &mut Meshing| {
        for y in [0.45, 0.88] {
            let (a, b) =
                (p + Vec3::Y * (top + y), q + Vec3::Y * (top + y));
            let along = b - a;
            m.rbox(
                (a + b) * 0.5,
                Vec3::new(along.length() * 0.5, 0.035, 0.035),
                0.01,
                Quat::from_rotation_arc(Vec3::X, along.normalize()),
                wood,
                0.0,
            );
        }
        m.rbox(
            p + Vec3::Y * (top + 0.45),
            Vec3::new(0.06, 0.45, 0.06),
            0.015,
            Quat::IDENTITY,
            dark,
            0.0,
        );
    };
    let round =
        |a: f32, r: f32| Vec3::new(a.cos() * r, 0.0, a.sin() * r);
    let posts = 8;
    for k in 0..posts {
        let share = |k: usize| k as f32 / posts as f32;
        let a = |k: usize| {
            landward + 0.2 + (to - landward - 0.2) * share(k)
        };
        rail(
            round(a(k), inner + 0.1),
            round(a(k + 1), inner + 0.1),
            m,
        );
    }
    for a in [from + 0.04, to - 0.04] {
        let spans = 4;
        for k in 0..spans {
            let r = |k: usize| {
                inner
                    + 0.1
                    + (PLATFORM - inner - 0.3) * k as f32
                        / spans as f32
            };
            rail(round(a, r(k)), round(a, r(k + 1)), m);
        }
    }

    // The keeper's house on it, to one side, its back to the tower
    // and its door toward the terrace: a stone ground storey, a
    // timber upper storey jutting over it, and a steep roof of slate.
    let side = landward + 0.85;
    let middle = round(side, 5.0) + Vec3::Y * top;
    let turn = Quat::from_rotation_y(-side + FRAC_PI_2);
    let place = |p: Vec3| middle + turn * p;
    let (hx, hz) = (1.25, 1.0);
    let (ground, upper, eaves) = (1.6, 1.3, 0.25);
    m.rbox(
        place(Vec3::new(0.0, ground * 0.5, 0.0)),
        Vec3::new(hx, ground * 0.5, hz),
        0.04,
        turn,
        pal.rock.lerp(pal.limestone, 0.5),
        0.2,
    );
    let jut = 0.12;
    m.rbox(
        place(Vec3::new(0.0, ground + 0.04, 0.0)),
        Vec3::new(hx + jut + 0.03, 0.06, hz + jut + 0.03),
        0.02,
        turn,
        dark,
        0.0,
    );
    let (ux, uz) = (hx + jut, hz + jut);
    let wall_top = ground + 0.1 + upper;
    m.rbox(
        place(Vec3::new(0.0, (ground + 0.1 + wall_top) * 0.5, 0.0)),
        Vec3::new(ux, upper * 0.5, uz),
        0.03,
        turn,
        pal.plaster,
        0.05,
    );
    for (sx, sz) in
        [(-1.0f32, 1.0f32), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
    {
        let c = Vec3::new(sx * ux, 0.0, sz * uz);
        timber(
            m,
            pal,
            place(c + Vec3::Y * (ground + 0.1)),
            place(c + Vec3::Y * wall_top),
            turn * Vec3::new(sx, 0.0, sz).normalize(),
        );
    }
    let front = turn * Vec3::Z;
    for (x0, x1) in [(-ux, 0.0), (0.0, ux)] {
        timber(
            m,
            pal,
            place(Vec3::new(x0, ground + 0.15, uz)),
            place(Vec3::new(x1, wall_top - 0.05, uz)),
            front,
        );
    }
    let style = TownStyle {
        roof: pal.slate_roof,
        drift: pal.slate_roof * 0.8,
        banner: pal.slate_roof,
    };
    let rise = 1.4 * (ux + eaves);
    let y = wall_top - 0.05;
    for s in [-1.0f32, 1.0] {
        house::tiles(
            m,
            rng,
            [
                [
                    place(Vec3::new(
                        s * (ux + eaves),
                        y,
                        -uz - eaves,
                    )),
                    place(Vec3::new(s * (ux + eaves), y, uz + eaves)),
                ],
                [
                    place(Vec3::new(0.0, y + rise, -uz - eaves)),
                    place(Vec3::new(0.0, y + rise, uz + eaves)),
                ],
            ],
            &style,
            pal,
            (6, 6),
        );
    }
    for s in [-1.0f32, 1.0] {
        let z = s * (uz - 0.02);
        let apex = place(Vec3::new(0.0, y + rise - 0.06, z));
        m.face(
            [
                place(Vec3::new(-ux, wall_top - 0.04, z)),
                place(Vec3::new(ux, wall_top - 0.04, z)),
                apex,
                apex,
            ],
            turn * Vec3::Z * s,
            pal.plaster,
        );
    }
    m.rbox(
        place(Vec3::new(0.0, 0.55, hz + 0.02)),
        Vec3::new(0.3, 0.55, 0.04),
        0.02,
        turn,
        dark * 1.2,
        0.2,
    );
    for x in [-0.75f32, 0.75] {
        house::window(
            m,
            glass,
            pal,
            place(Vec3::new(
                x,
                ground + 0.1 + upper * 0.5,
                uz + 0.01,
            )),
            turn,
            pal.livery[1],
            rng,
        );
    }

    // A lamp on a post, and barrels and crates about the deck.
    let lamp = round(landward - 0.85, PLATFORM - 0.8) + Vec3::Y * top;
    m.tube(lamp, lamp + Vec3::Y * 1.9, 0.05, 0.04, 6, dark, true);
    m.tube(
        lamp + Vec3::Y * 1.85,
        lamp + Vec3::new(0.0, 1.85, 0.0)
            + round(landward - 0.85, -0.35),
        0.03,
        0.03,
        5,
        dark,
        true,
    );
    let hang = lamp + Vec3::Y * 1.62 + round(landward - 0.85, -0.35);
    m.rbox(
        hang + Vec3::Y * 0.17,
        Vec3::new(0.11, 0.03, 0.11),
        0.01,
        Quat::IDENTITY,
        pal.ink,
        0.0,
    );
    glass.rbox(
        hang,
        Vec3::new(0.08, 0.14, 0.08),
        0.02,
        Quat::IDENTITY,
        Vec3::ONE,
        0.0,
    );
    for (a, r) in [(landward - 0.55, 5.6), (landward - 0.62, 6.1)] {
        let at = round(a, r) + Vec3::Y * top;
        m.lathe(
            at,
            &[
                (0.0, 0.0),
                (0.22, 0.0),
                (0.27, 0.3),
                (0.22, 0.6),
                (0.0, 0.6),
            ],
            10,
            |r, _| if r % 2 == 0 { dark } else { wood },
        );
    }
    let crate_at =
        round(landward + 0.35, 6.3) + Vec3::Y * (top + 0.25);
    m.rbox(
        crate_at,
        Vec3::splat(0.25),
        0.02,
        Quat::from_rotation_y(0.4),
        wood * 0.85,
        0.1,
    );

    // The signpost by the way off the platform, an arrow pointing
    // along each of `ways`.
    let sign = sign(spiral);
    m.tube(sign, sign + Vec3::Y * 2.3, 0.06, 0.05, 6, dark, true);
    m.blob(
        sign + Vec3::Y * 2.35,
        Vec3::splat(0.08),
        3,
        0.0,
        0.0,
        |_| pal.brass,
    );
    for (k, way) in ways.into_iter().enumerate() {
        let way = way.normalize_or(Vec2::NEG_Y);
        let turn = Quat::from_rotation_y((-way.y).atan2(way.x));
        let y = 1.95 - k as f32 * 0.38;
        let at =
            sign + Vec3::new(way.x, 0.0, way.y) * 0.45 + Vec3::Y * y;
        let paint = pal.livery[[2, 7][k % 2]];
        m.rbox(
            at,
            Vec3::new(0.42, 0.12, 0.03),
            0.015,
            turn,
            paint,
            0.0,
        );
        // The point of the arrow.
        for s in [-1.0f32, 1.0] {
            m.rbox(
                at + turn * Vec3::new(0.46, s * 0.06, 0.0),
                Vec3::new(0.09, 0.04, 0.03),
                0.01,
                turn * Quat::from_rotation_z(-s * 0.75),
                paint,
                0.0,
            );
        }
        m.rbox(
            at,
            Vec3::new(0.3, 0.025, 0.035),
            0.005,
            turn,
            pal.livery[6],
            0.0,
        );
    }

    // A board for newcomers' notices, facing the tower, pinned with
    // papers.
    let a = landward - 0.32;
    let board = round(a, PLATFORM - 0.6) + Vec3::Y * top;
    let face = Quat::from_rotation_y(FRAC_PI_2 - a + PI);
    for x in [-0.6f32, 0.6] {
        let post = board + face * Vec3::new(x, 0.0, 0.0);
        m.rbox(
            post + Vec3::Y * 0.85,
            Vec3::new(0.05, 0.85, 0.05),
            0.01,
            face,
            dark,
            0.1,
        );
    }
    let middle = board + Vec3::Y * 1.25;
    m.rbox(
        middle,
        Vec3::new(0.62, 0.38, 0.04),
        0.015,
        face,
        dark,
        0.0,
    );
    m.rbox(
        middle + face * Vec3::Z * 0.03,
        Vec3::new(0.55, 0.32, 0.02),
        0.01,
        face,
        pal.leather,
        0.0,
    );
    m.slab(
        [
            middle + face * Vec3::new(-0.72, 0.42, 0.25),
            middle + face * Vec3::new(0.72, 0.42, 0.25),
            middle + face * Vec3::new(0.72, 0.58, -0.12),
            middle + face * Vec3::new(-0.72, 0.58, -0.12),
        ],
        Vec3::Y,
        0.04,
        pal.slate_roof,
    );
    for (x, y, w, h) in [
        (-0.32, 0.1, 0.14, 0.17),
        (0.02, 0.14, 0.12, 0.14),
        (0.3, 0.06, 0.15, 0.12),
        (-0.12, -0.16, 0.13, 0.1),
        (0.26, -0.18, 0.11, 0.1),
    ] {
        m.rbox(
            middle + face * Vec3::new(x, y, 0.055),
            Vec3::new(w, h, 0.006),
            0.002,
            face * Quat::from_rotation_z(rng.sym(0.12)),
            pal.parchment * rng.range(0.92, 1.04),
            0.0,
        );
    }

    // A bench looking out over the terrace, and planters each side of
    // the way off the platform.
    let a = landward - 0.28;
    let bench = round(a, 4.6) + Vec3::Y * top;
    let turn = Quat::from_rotation_y(FRAC_PI_2 - a);
    m.rbox(
        bench + Vec3::Y * 0.42,
        Vec3::new(0.7, 0.04, 0.2),
        0.01,
        turn,
        wood,
        0.0,
    );
    m.rbox(
        bench + turn * Vec3::new(0.0, 0.72, -0.2),
        Vec3::new(0.7, 0.12, 0.03),
        0.01,
        turn,
        wood,
        0.0,
    );
    for x in [-0.6f32, 0.6] {
        m.rbox(
            bench + turn * Vec3::new(x, 0.21, 0.0),
            Vec3::new(0.04, 0.21, 0.17),
            0.01,
            turn,
            dark,
            0.0,
        );
    }
    for x in [-1.1f32, 1.1] {
        let at = Vec3::new(x, top, -(PLATFORM - 0.45));
        m.rbox(
            at + Vec3::Y * 0.2,
            Vec3::new(0.3, 0.2, 0.3),
            0.02,
            Quat::IDENTITY,
            dark,
            0.1,
        );
        for k in 0..5 {
            let p = k as f32 * 1.3 + x;
            m.blob(
                at + Vec3::new(p.cos() * 0.14, 0.45, p.sin() * 0.14),
                Vec3::splat(0.09),
                2,
                0.0,
                0.0,
                |_| pal.flowers[k % pal.flowers.len()],
            );
        }
        m.blob(
            at + Vec3::Y * 0.4,
            Vec3::new(0.26, 0.1, 0.26),
            3,
            0.0,
            0.0,
            |_| pal.foliage,
        );
    }
}

/// Where the signpost stands on the platform, by the way off it, in
/// the tower's frame.
pub(super) fn sign(spiral: &Spiral) -> Vec3 {
    Vec3::new(0.85, spiral.rise - 0.01, -(PLATFORM - 1.0))
}

/// The lamp's two beams, opposite each other, from the lamp's middle
/// out along ±Z: each a cone that widens as it goes.
pub(super) fn beams() -> Mesh {
    let mut meshing = Meshing::new();
    let (length, radius) = BEAM;
    for way in [1.0, -1.0] {
        meshing.tube(
            Vec3::Z * way * 0.6,
            Vec3::Z * way * length,
            0.3,
            radius,
            12,
            Vec3::ONE,
            false,
        );
    }
    meshing.build()
}
