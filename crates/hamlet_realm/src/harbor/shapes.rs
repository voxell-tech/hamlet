//! The harbor as meshes: a plank pier and a decked sailing boat. A
//! pier and a boat have +Z as the way they point out to sea, and rest
//! on the water at `y = 0`; the pier's origin is the Lighthouse's
//! middle.

use bevy::prelude::*;

use crate::meshes::{Meshing, smoothstep};
use crate::palette::Palette;
use crate::terrace::PLINTH;

/// Where the pier sets off from the Lighthouse's plinth and how far
/// out to sea it reaches, from the Lighthouse's middle, and its
/// width.
pub(super) const START: f32 = PLINTH - 0.3;
pub(super) const SEAWARD: f32 = START + 18.0;
const WIDTH: f32 = 2.4;

/// How high the deck lies over the water.
pub(super) const DECK: f32 = 0.75;

/// The boat's length from stern to bow and its greatest half beam,
/// and the way it lies off the pier's side.
const LENGTH: f32 = 8.6;
const BEAM: f32 = 1.35;

/// Half the boat's length and half its beam at the waterline, over
/// which it feels the waves.
pub(super) const HULL: (f32, f32) = (LENGTH * 0.42, BEAM * 0.9);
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

/// Where along the pier its welcome arch stands, how wide it stands
/// and how high its beam is.
pub(super) const ARCH: f32 = START + 1.2;
const ARCH_HALF: f32 = WIDTH * 0.5 + 0.1;
const ARCH_TALL: f32 = 3.1;

/// Where the banner poles stand on the pier, along it and to each
/// side, and how high a banner hangs.
pub(super) const BANNERS: [(f32, f32); 2] = [
    (START + 4.0, -WIDTH * 0.5 - 0.25),
    (START + 4.0, WIDTH * 0.5 + 0.25),
];
pub(super) const BANNER_HIGH: f32 = DECK + 4.2;

/// A pot of flowers standing at `at`.
fn flowers(m: &mut Meshing, pal: &Palette, at: Vec3, salt: usize) {
    m.lathe(
        at,
        &[
            (0.0, 0.0),
            (0.18, 0.0),
            (0.24, 0.32),
            (0.21, 0.34),
            (0.0, 0.34),
        ],
        10,
        |_, _| pal.terracotta,
    );
    for k in 0..6 {
        let a = k as f32 * 2.4 + salt as f32;
        let off = Vec3::new(
            a.cos() * 0.12,
            0.42 + 0.04 * (k % 2) as f32,
            a.sin() * 0.12,
        );
        m.blob(at + off, Vec3::splat(0.085), 2, 0.0, 0.0, |_| {
            pal.flowers[(k + salt) % pal.flowers.len()]
        });
    }
    m.blob(
        at + Vec3::Y * 0.36,
        Vec3::new(0.2, 0.08, 0.2),
        3,
        0.0,
        0.0,
        |_| pal.foliage,
    );
}

/// A lantern hung by its top at `at`, its frame in `m` and its glass
/// in `glass`.
fn lantern(
    m: &mut Meshing,
    glass: &mut Meshing,
    pal: &Palette,
    at: Vec3,
) {
    let (r, h) = (0.09, 0.22);
    let middle = at - Vec3::Y * (h * 0.5 + 0.08);
    crate::lantern::lantern_frame(m, middle, r, h, pal.brass);
    glass.tube(
        middle - Vec3::Y * h * 0.5,
        middle + Vec3::Y * h * 0.5,
        r * 0.93,
        r * 0.93,
        10,
        Vec3::ONE,
        true,
    );
}

/// What welcomes a newcomer stepping off the boat, in the pier's
/// frame: an arch of timber over the pier by the Lighthouse with a
/// painted board under a little roof, lanterns and pots of flowers,
/// the poles the banners fly from, lamp posts along the pier, and
/// bollards with rope by the boat. Apart from them, the glass of the
/// lanterns.
pub(super) fn welcome(pal: &Palette) -> (Meshing, Meshing) {
    let (mut m, mut glass) = (Meshing::new(), Meshing::new());
    let dark = pal.timber_dark;
    let floor = DECK + 0.06;
    // The arch: two posts, a beam across with braces, and a little
    // roof of shingles over it.
    let top = floor + ARCH_TALL;
    for side in [-1.0f32, 1.0] {
        let x = side * ARCH_HALF;
        m.rbox(
            Vec3::new(x, (floor - 0.3 + top) * 0.5, ARCH),
            Vec3::new(0.1, (top - floor + 0.3) * 0.5, 0.1),
            0.02,
            Quat::IDENTITY,
            dark,
            0.1,
        );
        m.rbox(
            Vec3::new(x - side * 0.3, top - 0.32, ARCH),
            Vec3::new(0.04, 0.38, 0.04),
            0.01,
            Quat::from_rotation_z(side * 0.75),
            dark,
            0.0,
        );
        flowers(
            &mut m,
            pal,
            Vec3::new(x + side * 0.12, floor, ARCH - 0.45),
            side as usize,
        );
        lantern(
            &mut m,
            &mut glass,
            pal,
            Vec3::new(x + side * 0.28, top - 0.1, ARCH),
        );
    }
    m.rbox(
        Vec3::new(0.0, top, ARCH),
        Vec3::new(ARCH_HALF + 0.45, 0.09, 0.1),
        0.02,
        Quat::IDENTITY,
        dark,
        0.0,
    );
    for side in [-1.0f32, 1.0] {
        m.slab(
            [
                Vec3::new(
                    -ARCH_HALF - 0.55,
                    top + 0.1,
                    side * 0.45 + ARCH,
                ),
                Vec3::new(
                    ARCH_HALF + 0.55,
                    top + 0.1,
                    side * 0.45 + ARCH,
                ),
                Vec3::new(ARCH_HALF + 0.55, top + 0.45, ARCH),
                Vec3::new(-ARCH_HALF - 0.55, top + 0.45, ARCH),
            ],
            Vec3::new(0.0, 1.0, side),
            0.05,
            pal.slate_roof * (0.95 + 0.05 * side),
        );
    }
    // The board hung under the beam, painted with the Lighthouse.
    let board = Vec3::new(0.0, top - 0.55, ARCH);
    for side in [-0.55f32, 0.55] {
        m.tube(
            board + Vec3::new(side, 0.25, 0.0),
            Vec3::new(side, top - 0.08, ARCH),
            0.012,
            0.012,
            4,
            pal.dirt_shade,
            false,
        );
    }
    m.rbox(
        board,
        Vec3::new(0.82, 0.28, 0.04),
        0.02,
        Quat::IDENTITY,
        dark,
        0.0,
    );
    for z in [-1.0f32, 1.0] {
        let face = board + Vec3::Z * z * 0.03;
        m.rbox(
            face,
            Vec3::new(0.74, 0.21, 0.02),
            0.01,
            Quat::IDENTITY,
            pal.livery[6],
            0.0,
        );
        // The tower, its roof and its light, painted small.
        let paint = face + Vec3::Z * z * 0.012;
        m.rbox(
            paint + Vec3::new(-0.42, -0.04, 0.0),
            Vec3::new(0.05, 0.12, 0.012),
            0.004,
            Quat::IDENTITY,
            pal.limestone_shade,
            0.0,
        );
        m.rbox(
            paint + Vec3::new(-0.42, 0.11, 0.0),
            Vec3::new(0.035, 0.03, 0.012),
            0.004,
            Quat::IDENTITY,
            pal.ochre,
            0.0,
        );
        m.rbox(
            paint + Vec3::new(-0.42, 0.17, 0.0),
            Vec3::new(0.05, 0.03, 0.012),
            0.004,
            Quat::IDENTITY,
            pal.slate_roof,
            0.0,
        );
        // A wave under it, and a row of hearts for the welcome.
        m.rbox(
            paint + Vec3::new(0.12, -0.12, 0.0),
            Vec3::new(0.48, 0.025, 0.012),
            0.004,
            Quat::IDENTITY,
            pal.livery[7],
            0.0,
        );
        for k in 0..4 {
            let x = -0.12 + k as f32 * 0.17;
            m.blob(
                paint + Vec3::new(x, 0.04, 0.0),
                Vec3::new(0.05, 0.05, 0.015),
                2,
                0.0,
                0.0,
                |_| pal.livery[(2 + k) % 8],
            );
        }
    }
    // The poles the banners fly from.
    for (along, across) in BANNERS {
        let foot = Vec3::new(across, floor - 0.4, along);
        m.tube(
            foot,
            Vec3::new(across, BANNER_HIGH + 0.25, along),
            0.06,
            0.045,
            6,
            dark,
            true,
        );
        m.blob(
            Vec3::new(across, BANNER_HIGH + 0.3, along),
            Vec3::splat(0.08),
            3,
            0.0,
            0.0,
            |_| pal.brass,
        );
    }
    // Lamp posts along the pier, on each side by turns.
    for (k, along) in [START + 8.0, START + 12.5, START + 17.0]
        .into_iter()
        .enumerate()
    {
        let side = if k % 2 == 0 { -1.0 } else { 1.0 };
        let x = side * (WIDTH * 0.5 - 0.15);
        let foot = Vec3::new(x, floor, along);
        m.tube(foot, foot + Vec3::Y * 2.0, 0.05, 0.04, 6, dark, true);
        let arm = foot + Vec3::new(-side * 0.35, 1.95, 0.0);
        m.tube(foot + Vec3::Y * 1.95, arm, 0.03, 0.03, 5, dark, true);
        lantern(&mut m, &mut glass, pal, arm);
    }
    // Bollards by the boat, with rope coiled on the deck.
    for along in [MOORED - 3.0, MOORED + 3.0] {
        let at = Vec3::new(WIDTH * 0.5 - 0.25, floor, along);
        m.tube(at, at + Vec3::Y * 0.4, 0.13, 0.11, 8, pal.ink, true);
        m.torus(
            at + Vec3::Y * 0.28,
            Vec3::Y,
            0.13,
            0.035,
            10,
            pal.dirt_shade,
        );
    }
    m.torus(
        Vec3::new(-0.6, floor + 0.05, MOORED),
        Vec3::Y,
        0.22,
        0.06,
        12,
        pal.dirt_shade,
    );
    flowers(&mut m, pal, Vec3::new(-0.75, floor, START + 2.6), 3);
    (m, glass)
}

/// The planks and posts of a pier.
pub(super) fn pier(pal: &Palette) -> Meshing {
    let mut m = Meshing::new();
    let (inland, seaward) = (START, SEAWARD);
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
