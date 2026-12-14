//! The harbor as meshes: a plank pier, the stone stair up from it to
//! the Lighthouse, and a decked sailing boat. A pier and a boat have
//! +Z as the way they point out to sea, and rest on the water at
//! `y = 0`.

use bevy::prelude::*;

use crate::generator::land::Land;
use crate::meshes::{Meshing, smoothstep};
use crate::palette::Palette;

/// How far a pier reaches inland of the coast and out to sea, and
/// its width.
pub(super) const INLAND: f32 = 3.0;
pub(super) const SEAWARD: f32 = 18.0;
const WIDTH: f32 = 2.4;

/// How high the deck lies over the water.
pub(super) const DECK: f32 = 0.75;

/// The boat's length from stern to bow and its greatest half beam,
/// and the way it lies off the pier's side.
const LENGTH: f32 = 8.6;
const BEAM: f32 = 1.35;
pub(super) const ALONGSIDE: f32 = WIDTH * 0.5 + BEAM + 0.25;

/// Where the boat lies on a pier, along it.
pub(super) const MOORED: f32 = SEAWARD - LENGTH * 0.5 - 0.6;

/// How high the boat's bulwark stands over its deck, and how thick
/// it is.
const BULWARK: f32 = 0.34;
const BULWARK_THICK: f32 = 0.08;

/// Where along the boat its stern lies, as a share of its length
/// behind its middle point at `z = 0`.
const STERN: f32 = 0.42;

/// The half width of the stair, how far each step falls below the
/// last, and the least depth of a tread.
pub(super) const STAIR_HALF: f32 = 0.85;
const STEP_RISE: f32 = 0.24;
const MIN_TREAD: f32 = 0.24;

/// The planks and posts of a pier.
pub(super) fn pier(pal: &Palette) -> Meshing {
    let mut m = Meshing::new();
    let (inland, seaward) = (-INLAND, SEAWARD);
    let half = WIDTH * 0.5;
    // Planks across, with a hair of gap between them.
    let count = ((seaward - inland) / 0.56) as usize;
    for k in 0..count {
        let z = inland + (k as f32 + 0.5) * 0.56;
        let shade = 0.9 + 0.1 * ((k * 7) % 5) as f32 / 4.0;
        m.rbox(
            Vec3::new(0.0, DECK, z),
            Vec3::new(half, 0.06, 0.25),
            0.02,
            Quat::IDENTITY,
            pal.timber * shade,
            0.0,
        );
    }
    // Beams under the deck, along it.
    let mid = (inland + seaward) * 0.5;
    let long = (seaward - inland) * 0.5;
    for side in [-1.0, 1.0] {
        m.rbox(
            Vec3::new(side * (half - 0.2), DECK - 0.17, mid),
            Vec3::new(0.08, 0.1, long),
            0.02,
            Quat::IDENTITY,
            pal.timber_dark,
            0.0,
        );
    }
    // Posts down to the bed, in pairs, the last ones taller.
    let mut z = inland + 0.8;
    while z <= seaward - 0.2 {
        let end = z + 3.0 > seaward - 0.2;
        for side in [-1.0, 1.0] {
            let at = Vec3::new(side * (half + 0.1), 0.0, z);
            let top = DECK + if end { 0.95 } else { 0.4 };
            m.tube(
                at - Vec3::Y * 2.6,
                at + Vec3::Y * top,
                0.12,
                0.11,
                7,
                pal.bark,
                true,
            );
        }
        z += 3.0;
    }
    // A crate and a coil of rope at the head.
    m.rbox(
        Vec3::new(-0.55, DECK + 0.38, seaward - 1.5),
        Vec3::new(0.34, 0.32, 0.34),
        0.03,
        Quat::from_rotation_y(0.3),
        pal.timber_dark,
        0.0,
    );
    m.rbox(
        Vec3::new(0.5, DECK + 0.14, seaward - 2.4),
        Vec3::new(0.28, 0.1, 0.28),
        0.06,
        Quat::IDENTITY,
        pal.dirt_shade,
        0.0,
    );
    m
}

/// The stone stair from `top` down the ground toward `foot`, in the
/// world's frame, to the height `deck`: a flight of steps each
/// [`STEP_RISE`] below the last, laid where the ground has fallen
/// that far, so that its treads are long where the ground is gentle
/// and short down a cliff. Where the ground falls faster than a step
/// a tread, the stair stands out of it on stone, and past the water's
/// edge it runs on down to the deck.
pub(super) fn stair(
    land: &Land,
    pal: &Palette,
    (top, foot): (Vec2, Vec2),
    deck: f32,
) -> Meshing {
    let mut m = Meshing::new();
    let Some(along) = (foot - top).try_normalize() else {
        return m;
    };
    let aside = Vec2::new(along.y, -along.x);
    let ground = |s: f32, x: f32| {
        land.height(top + along * s + aside * x).max(deck)
    };
    let turn = Quat::from_rotation_y(along.x.atan2(along.y));
    let mut piece = |(from, to): (f32, f32),
                     x: f32,
                     half: f32,
                     high: f32,
                     colour: Vec3| {
        let low = ground(from, x).min(ground(to, x)) - 0.6;
        let middle = top + along * (from + to) * 0.5 + aside * x;
        m.rbox(
            Vec3::new(middle.x, (high + low) * 0.5, middle.y),
            Vec3::new(half, (high - low) * 0.5, (to - from) * 0.5),
            0.03,
            turn,
            colour,
            0.3,
        );
    };
    for (k, (from, to, level)) in
        treads(land, (top, foot), deck).into_iter().enumerate()
    {
        let shade = 0.92 + 0.08 * (k % 3) as f32 / 2.0;
        piece(
            (from, to),
            0.0,
            STAIR_HALF,
            level,
            pal.limestone * shade,
        );
        // A low kerb of darker stone along each side.
        for side in [-1.0, 1.0] {
            let x = side * STAIR_HALF;
            piece(
                (from, to),
                x,
                0.16,
                level + 0.18,
                pal.limestone_shade,
            );
        }
    }
    m
}

/// The treads of the stair from `top` toward `foot` down to `deck`:
/// for each, how far along the way it begins and ends, and the
/// height of its top.
pub(super) fn treads(
    land: &Land,
    (top, foot): (Vec2, Vec2),
    deck: f32,
) -> Vec<(f32, f32, f32)> {
    const SAMPLE: f32 = 0.05;
    let way = foot - top;
    let run = way.length();
    let along = way.normalize_or_zero();
    let ground = |s: f32| land.height(top + along * s).max(deck);
    let mut out = Vec::new();
    let (mut level, mut from, mut s) = (ground(0.0), 0.0, 0.0);
    while level > deck + 0.01 && from < run && out.len() < 120 {
        let next = (level - STEP_RISE).max(deck);
        while s < run && ground(s) > next {
            s += SAMPLE;
        }
        let to = s.min(run).max(from + MIN_TREAD);
        out.push((from, to, level + 0.06));
        (from, level) = (to, next);
    }
    out
}

/// The hull's measures at `t`, 0 at the stern and 1 at the bow: its
/// half beam and the heights of its gunwale, its deck and its keel
/// over the water.
fn hull(t: f32) -> (f32, f32, f32, f32) {
    let fore = ((t - 0.4) / 0.6).clamp(0.0, 1.0);
    let taper = (1.0 - fore.powf(2.2)).max(0.0).powf(0.65);
    let half = BEAM * taper * (0.8 + 0.2 * smoothstep(0.0, 0.4, t));
    let aft = (1.0 - t / 0.4).max(0.0);
    let sheer = 1.25 + 0.5 * fore * fore + 0.12 * aft * aft;
    let keel = -0.78 + 0.6 * fore.powf(2.5);
    (half, sheer, sheer - BULWARK, keel)
}

/// The share of the boat's length from its stern of a place `z` along
/// it.
fn share(z: f32) -> f32 {
    z / LENGTH + STERN
}

/// The height of the deck at `z` along the boat.
fn deck_at(z: f32) -> f32 {
    hull(share(z)).2
}

/// A decked sailing boat of the coast, its sail furled on its boom,
/// with a cabin aft, in the hull colour `paint`. Its deck stands
/// well over the swell, so that the sea never shows inside it.
pub(super) fn boat(pal: &Palette, paint: Vec3) -> Meshing {
    let mut m = Meshing::new();
    const STATIONS: usize = 15;
    let bottom = pal.terracotta * 0.7;
    // A cross-section of the outside, from the gunwale on the left,
    // down to the keel and up to the gunwale on the right.
    let outer = |t: f32| -> [Vec3; 9] {
        let (w, sheer, _, keel) = hull(t);
        let z = (t - STERN) * LENGTH;
        let side = [
            Vec3::new(w, sheer, z),
            Vec3::new(w * 0.99, 0.12, z),
            Vec3::new(w * 0.9, -0.05, z),
            Vec3::new(w * 0.55, keel * 0.8, z),
        ];
        let left = |p: Vec3| Vec3::new(-p.x, p.y, p.z);
        [
            left(side[0]),
            left(side[1]),
            left(side[2]),
            left(side[3]),
            Vec3::new(0.0, keel, z),
            side[3],
            side[2],
            side[1],
            side[0],
        ]
    };
    // The bulwark's inside, at its top and at the deck, on the right;
    // the left is its mirror.
    let inner = |t: f32| -> (Vec3, Vec3) {
        let (w, sheer, deck, _) = hull(t);
        let z = (t - STERN) * LENGTH;
        let x = (w - BULWARK_THICK).max(0.0);
        (Vec3::new(x, sheer, z), Vec3::new(x, deck, z))
    };
    let band = |j: usize| match j.min(7 - j) {
        0 => paint,
        1 => pal.whitewash,
        _ => bottom,
    };
    let station = |i: usize| i as f32 / (STATIONS - 1) as f32;
    for i in 0..STATIONS - 1 {
        let (ta, tb) = (station(i), station(i + 1));
        let (a, b) = (outer(ta), outer(tb));
        for j in 0..8 {
            let mid = (a[j] + b[j + 1]) * 0.5;
            m.face(
                [a[j], a[j + 1], b[j + 1], b[j]],
                mid - Vec3::new(0.0, 0.3, mid.z),
                band(j),
            );
        }
        let ((at, ad), (bt, bd)) = (inner(ta), inner(tb));
        let left = |p: Vec3| Vec3::new(-p.x, p.y, p.z);
        for side in [-1.0f32, 1.0] {
            let s = |p: Vec3| if side < 0.0 { left(p) } else { p };
            let (o, p) = if side < 0.0 {
                (a[0], b[0])
            } else {
                (a[8], b[8])
            };
            // The bulwark's inside, facing the middle.
            m.face(
                [s(at), s(ad), s(bd), s(bt)],
                Vec3::X * -side,
                paint * 0.9,
            );
            // Its rail, from the outside over to the inside.
            m.face([o, s(at), s(bt), p], Vec3::Y, pal.timber_dark);
        }
        // The deck, in planks along the boat.
        const PLANKS: usize = 7;
        for k in 0..PLANKS {
            let u = |p: Vec3, f: f32| {
                Vec3::new(p.x * (f * 2.0 - 1.0), p.y, p.z)
            };
            let (f0, f1) = (
                k as f32 / PLANKS as f32,
                (k + 1) as f32 / PLANKS as f32,
            );
            let shade = 0.9 + 0.1 * ((k * 3) % 4) as f32 / 3.0;
            m.face(
                [u(ad, f0), u(ad, f1), u(bd, f1), u(bd, f0)],
                Vec3::Y,
                pal.timber * shade,
            );
        }
    }
    // The transom, closing the stern from the keel to the rail, and
    // the bulwark's inside across it.
    let (ring, z0) = (outer(0.0), -STERN * LENGTH);
    let (_, sheer, deck, keel) = hull(0.0);
    let centre = m.v(
        Vec3::new(0.0, (sheer + keel) * 0.5, z0),
        Vec3::NEG_Z,
        paint,
    );
    for j in 0..9 {
        let (p, q) = (ring[j], ring[(j + 1) % 9]);
        let c = if j == 8 { paint } else { band(j) };
        let ids = [m.v(p, Vec3::NEG_Z, c), m.v(q, Vec3::NEG_Z, c)];
        m.tri(centre, ids[0], ids[1]);
    }
    let (top, low) = inner(0.0);
    m.face(
        [
            Vec3::new(-top.x, sheer, z0 + 0.01),
            Vec3::new(top.x, sheer, z0 + 0.01),
            Vec3::new(low.x, deck, z0 + 0.01),
            Vec3::new(-low.x, deck, z0 + 0.01),
        ],
        Vec3::Z,
        paint * 0.9,
    );
    // The rudder hung on the transom, and the tiller over the deck.
    m.rbox(
        Vec3::new(0.0, (keel + deck) * 0.5, z0 - 0.12),
        Vec3::new(0.05, (deck - keel) * 0.5 + 0.1, 0.3),
        0.02,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    m.tube(
        Vec3::new(0.0, deck + 0.45, z0 - 0.1),
        Vec3::new(0.0, deck + 0.3, z0 + 1.2),
        0.04,
        0.03,
        6,
        pal.timber_dark,
        true,
    );
    // The cabin aft, with a window each side and a door forward.
    let (cz, ch) = (-1.55, 0.95);
    let cy = deck_at(cz);
    m.rbox(
        Vec3::new(0.0, cy + ch * 0.5, cz),
        Vec3::new(0.72, ch * 0.5, 0.95),
        0.04,
        Quat::IDENTITY,
        pal.whitewash,
        0.2,
    );
    m.rbox(
        Vec3::new(0.0, cy + ch + 0.05, cz),
        Vec3::new(0.84, 0.07, 1.08),
        0.03,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    for side in [-1.0f32, 1.0] {
        for z in [cz - 0.45, cz + 0.4] {
            m.rbox(
                Vec3::new(side * 0.72, cy + ch * 0.6, z),
                Vec3::new(0.04, 0.16, 0.2),
                0.02,
                Quat::IDENTITY,
                pal.brass,
                0.0,
            );
            m.rbox(
                Vec3::new(side * 0.74, cy + ch * 0.6, z),
                Vec3::new(0.03, 0.12, 0.16),
                0.01,
                Quat::IDENTITY,
                pal.ink,
                0.0,
            );
        }
    }
    m.rbox(
        Vec3::new(0.0, cy + 0.38, cz + 0.96),
        Vec3::new(0.28, 0.38, 0.03),
        0.02,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    // The mast, the boom aft over the cabin with the sail furled
    // along it, and the bowsprit.
    let mz = 1.25;
    let (foot, head) = (
        Vec3::new(0.0, deck_at(mz), mz),
        Vec3::new(0.0, deck_at(mz) + 7.2, mz),
    );
    m.tube(foot, head, 0.09, 0.06, 8, pal.bark, true);
    let gooseneck = foot + Vec3::Y * 1.75;
    let boom_end = Vec3::new(0.0, gooseneck.y - 0.1, z0 + 0.3);
    m.tube(gooseneck, boom_end, 0.05, 0.045, 6, pal.bark, true);
    m.tube(
        gooseneck + Vec3::new(0.0, 0.16, -0.2),
        boom_end + Vec3::new(0.0, 0.14, 0.5),
        0.15,
        0.1,
        8,
        pal.parchment,
        true,
    );
    let ties = 5;
    for k in 1..ties {
        let at = gooseneck.lerp(boom_end, k as f32 / ties as f32)
            + Vec3::Y * 0.15;
        m.torus(
            at,
            boom_end - gooseneck,
            0.14,
            0.025,
            8,
            pal.dirt_shade,
        );
    }
    let (_, bow_sheer, _, _) = hull(1.0);
    let bow = Vec3::new(0.0, bow_sheer, (1.0 - STERN) * LENGTH);
    let sprit = bow + Vec3::new(0.0, 0.12, 1.6);
    m.tube(bow - Vec3::Z * 0.6, sprit, 0.06, 0.04, 6, pal.bark, true);
    // The stays: forward to the bowsprit, and back to each side.
    let rope = pal.dirt_shade;
    m.tube(head, sprit, 0.018, 0.018, 4, rope, false);
    for side in [-1.0f32, 1.0] {
        let (w, sheer, _, _) = hull(share(mz));
        m.tube(
            head - Vec3::Y * 0.4,
            Vec3::new(side * w, sheer, mz - 0.2),
            0.016,
            0.016,
            4,
            rope,
            false,
        );
        let (w, sheer, _, _) = hull(0.05);
        m.tube(
            head,
            Vec3::new(side * w * 0.9, sheer, z0 + 0.4),
            0.016,
            0.016,
            4,
            rope,
            false,
        );
    }
    // A hatch forward, a coil of rope and a crate on the deck, and a
    // lamp on the cabin.
    let hz = 2.6;
    m.rbox(
        Vec3::new(0.0, deck_at(hz) + 0.12, hz),
        Vec3::new(0.45, 0.12, 0.45),
        0.03,
        Quat::IDENTITY,
        pal.timber_dark,
        0.1,
    );
    m.torus(
        Vec3::new(0.35, deck_at(3.6) + 0.06, 3.6),
        Vec3::Y,
        0.2,
        0.06,
        10,
        pal.dirt_shade,
    );
    m.rbox(
        Vec3::new(-0.5, deck_at(0.2) + 0.25, 0.2),
        Vec3::new(0.25, 0.25, 0.25),
        0.03,
        Quat::from_rotation_y(0.4),
        pal.timber,
        0.1,
    );
    m.blob(
        Vec3::new(0.5, cy + ch + 0.3, cz + 0.7),
        Vec3::splat(0.12),
        3,
        0.0,
        0.0,
        |_| pal.brass,
    );
    // Fenders hung over the side toward the pier.
    for z in [-2.0, 0.6, 2.8] {
        let (w, sheer, _, _) = hull(share(z));
        m.blob(
            Vec3::new(-w - 0.1, sheer - 0.75, z),
            Vec3::new(0.12, 0.26, 0.12),
            3,
            0.0,
            0.0,
            |_| pal.whitewash,
        );
        m.tube(
            Vec3::new(-w - 0.1, sheer - 0.5, z),
            Vec3::new(-w + 0.02, sheer + 0.02, z),
            0.015,
            0.015,
            4,
            rope,
            false,
        );
    }
    m
}
