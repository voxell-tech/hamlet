//! The library as meshes, built as the libraries of its time were: a
//! long hall of dressed stone held by buttresses, lit by tall windows
//! between them, under a steep roof of slate, its door and a round
//! window in the gable toward +Z, and a round stair turret with a
//! pointed roof at a back corner.

use std::f32::consts::PI;

use bevy::prelude::*;

use crate::generator::house::{self, TownStyle};
use crate::meshes::{Meshing, Rng};
use crate::palette::Palette;

/// Half the library's width and length, wall to wall.
pub(super) const HALF: Vec2 = Vec2::new(1.6, 2.6);

/// The height of its stone base and of the top of its walls.
const BASE: f32 = 0.3;
const TOP: f32 = 3.0;

/// How far the roof reaches past the walls, and how high its ridge
/// rises over their top.
const EAVE: f32 = 0.22;
const RISE: f32 = 1.3 * (HALF.x + EAVE);

/// The height of the ridge.
pub(super) const RIDGE: f32 = TOP + RISE;

/// The stair turret: its middle, its radius and the height of its
/// wall and of its spire's tip.
const TURRET: Vec2 = Vec2::new(-HALF.x, -HALF.y);
const TURRET_RADIUS: f32 = 0.72;
const TURRET_WALL: f32 = 4.5;
const TURRET_TIP: f32 = 6.9;

/// A tall window in the long wall at `at`, looking along `out`: a
/// stone surround under a pointed hood, glass between a mullion and
/// transoms of lead.
fn window(
    m: &mut Meshing,
    glass: &mut Meshing,
    pal: &Palette,
    at: Vec3,
    out: Vec3,
) {
    let turn = Quat::from_rotation_y(out.x.atan2(out.z));
    let (w, h) = (0.26, 0.7);
    let place =
        |x: f32, y: f32, z: f32| at + turn * Vec3::new(x, y, z);
    m.rbox(
        place(0.0, 0.0, 0.0),
        Vec3::new(w + 0.09, h + 0.08, 0.06),
        0.03,
        turn,
        pal.limestone_shade,
        0.0,
    );
    glass.rbox(
        place(0.0, 0.0, 0.05),
        Vec3::new(w, h, 0.02),
        0.01,
        turn,
        Vec3::ONE,
        0.0,
    );
    // The lead: a mullion and two transoms.
    m.rbox(
        place(0.0, 0.0, 0.075),
        Vec3::new(0.018, h, 0.012),
        0.005,
        turn,
        pal.ink,
        0.0,
    );
    for y in [-h * 0.33, h * 0.33] {
        m.rbox(
            place(0.0, y, 0.075),
            Vec3::new(w, 0.015, 0.012),
            0.005,
            turn,
            pal.ink,
            0.0,
        );
    }
    // The pointed hood, two stones leaning together, and a sill.
    for side in [-1.0f32, 1.0] {
        m.rbox(
            place(side * 0.16, h + 0.2, 0.06),
            Vec3::new(0.21, 0.06, 0.07),
            0.02,
            turn * Quat::from_rotation_z(-side * 0.62),
            pal.limestone,
            0.0,
        );
    }
    m.rbox(
        place(0.0, -h - 0.1, 0.07),
        Vec3::new(w + 0.14, 0.05, 0.09),
        0.02,
        turn,
        pal.limestone,
        0.0,
    );
}

/// The stone, timber and slate of the library, and apart from them
/// the glass of its windows, which glow after dark.
pub(super) fn build(pal: &Palette) -> (Mesh, Mesh) {
    let (mut m, mut glass) = (Meshing::new(), Meshing::new());
    let mut rng = Rng::seeded("the library");
    let (stone, shade) = (pal.limestone, pal.limestone_shade);
    let style = TownStyle {
        roof: pal.slate_roof,
        drift: pal.slate_roof * 0.8,
        banner: pal.slate_roof,
    };
    let (hx, hz) = (HALF.x, HALF.y);

    // The base, sunk so a slope never shows under it, and the walls.
    m.rbox(
        Vec3::new(0.0, BASE * 0.5 - 0.3, 0.0),
        Vec3::new(hx + 0.08, BASE * 0.5 + 0.3, hz + 0.08),
        0.05,
        Quat::IDENTITY,
        shade,
        0.35,
    );
    m.rbox(
        Vec3::new(0.0, (BASE + TOP) * 0.5, 0.0),
        Vec3::new(hx, (TOP - BASE) * 0.5 + 0.02, hz),
        0.04,
        Quat::IDENTITY,
        stone,
        0.14,
    );
    // A string course of darker stone at the sills, and another
    // under the eaves.
    for (y, h) in [(BASE + 0.75, 0.05), (TOP - 0.08, 0.07)] {
        m.rbox(
            Vec3::new(0.0, y, 0.0),
            Vec3::new(hx + 0.04, h, hz + 0.04),
            0.02,
            Quat::IDENTITY,
            shade,
            0.0,
        );
    }
    // Buttresses along the long walls and at the front corners, each
    // in two stages, the upper set back.
    let bays = [-hz, -hz / 3.0, hz / 3.0, hz];
    for side in [-1.0f32, 1.0] {
        for &z in &bays[1..] {
            let z = if z == hz { hz - 0.2 } else { z };
            for (lo, hi, out) in [(0.0, 1.6, 0.42), (1.6, 2.55, 0.26)]
            {
                m.rbox(
                    Vec3::new(
                        side * (hx + out * 0.5),
                        (lo + hi) * 0.5,
                        z,
                    ),
                    Vec3::new(out * 0.5 + 0.02, (hi - lo) * 0.5, 0.2),
                    0.03,
                    Quat::IDENTITY,
                    stone * rng.value(0.04),
                    0.15,
                );
                // A sloping cap on each stage.
                m.rbox(
                    Vec3::new(side * (hx + out * 0.4), hi + 0.04, z),
                    Vec3::new(out * 0.45, 0.06, 0.22),
                    0.02,
                    Quat::from_rotation_z(side * -0.5),
                    shade,
                    0.0,
                );
            }
        }
    }
    // Tall windows between the buttresses.
    for side in [-1.0f32, 1.0] {
        for pair in bays.windows(2) {
            let z = (pair[0] + pair[1]) * 0.5;
            window(
                &mut m,
                &mut glass,
                pal,
                Vec3::new(side * (hx + 0.01), BASE + 1.55, z),
                Vec3::X * side,
            );
        }
    }

    // The roof: two slopes of slate from the eaves to the ridge along
    // the library, a cap on the ridge, and stone gables with coping.
    let (ex, ez) = (hx + EAVE, hz + 0.12);
    let y = TOP - 0.06;
    for side in [-1.0f32, 1.0] {
        house::tiles(
            &mut m,
            &mut rng,
            [
                [
                    Vec3::new(side * ex, y, -ez),
                    Vec3::new(side * ex, y, ez),
                ],
                [
                    Vec3::new(0.0, y + RISE, -ez),
                    Vec3::new(0.0, y + RISE, ez),
                ],
            ],
            &style,
            pal,
            (10, 14),
        );
    }
    m.rbox(
        Vec3::new(0.0, y + RISE + 0.04, 0.0),
        Vec3::new(0.11, 0.07, ez + 0.04),
        0.03,
        Quat::IDENTITY,
        style.roof * 0.8,
        0.0,
    );
    for end in [-1.0f32, 1.0] {
        let z = end * (hz + 0.14);
        let apex = Vec3::new(0.0, y + RISE + 0.1, z);
        m.slab(
            [
                Vec3::new(-hx, TOP - 0.1, z),
                Vec3::new(hx, TOP - 0.1, z),
                apex,
                apex,
            ],
            Vec3::Z * end,
            0.3,
            stone,
        );
        // Coping stones up each edge of the gable, and a finial at
        // its peak.
        for side in [-1.0f32, 1.0] {
            let foot = Vec3::new(
                side * (hx + 0.12),
                TOP - 0.02,
                z - end * 0.13,
            );
            let peak = apex + Vec3::new(0.0, 0.1, -end * 0.13);
            let along = peak - foot;
            m.rbox(
                (foot + peak) * 0.5,
                Vec3::new(along.length() * 0.5 + 0.05, 0.08, 0.2),
                0.02,
                Quat::from_rotation_z(along.y.atan2(along.x)),
                shade,
                0.0,
            );
        }
        m.blob(
            apex + Vec3::new(0.0, 0.32, -end * 0.13),
            Vec3::splat(0.14),
            3,
            0.0,
            0.0,
            |_| shade,
        );
    }
    // The round window in the front gable, with tracery across it.
    let rose = Vec3::new(0.0, TOP + RISE * 0.42, hz + 0.15);
    m.torus(rose, Vec3::Z, 0.46, 0.07, 20, shade);
    glass.tube(
        rose - Vec3::Z * 0.05,
        rose + Vec3::Z * 0.02,
        0.44,
        0.44,
        20,
        Vec3::ONE,
        true,
    );
    for k in 0..3 {
        let turn = Quat::from_rotation_z(k as f32 * PI / 3.0);
        m.rbox(
            rose + Vec3::Z * 0.04,
            Vec3::new(0.44, 0.02, 0.015),
            0.005,
            turn,
            pal.ink,
            0.0,
        );
    }

    // The door: two leaves of oak under a pointed arch of stone, and
    // steps up to it.
    let door = Vec3::new(0.0, BASE, hz);
    m.rbox(
        door + Vec3::new(0.0, 0.68, 0.0),
        Vec3::new(0.42, 0.7, 0.05),
        0.02,
        Quat::IDENTITY,
        pal.timber_dark * 1.15,
        0.25,
    );
    m.rbox(
        door + Vec3::new(0.0, 0.68, 0.035),
        Vec3::new(0.012, 0.68, 0.02),
        0.005,
        Quat::IDENTITY,
        pal.timber_dark * 0.7,
        0.0,
    );
    for side in [-1.0f32, 1.0] {
        m.rbox(
            door + Vec3::new(side * 0.53, 0.7, 0.05),
            Vec3::new(0.11, 0.74, 0.09),
            0.03,
            Quat::IDENTITY,
            stone,
            0.15,
        );
        m.rbox(
            door + Vec3::new(side * 0.27, 1.66, 0.05),
            Vec3::new(0.36, 0.1, 0.1),
            0.03,
            Quat::from_rotation_z(-side * 0.55),
            stone,
            0.0,
        );
        m.blob(
            door + Vec3::new(side * 0.1, 0.7, 0.07),
            Vec3::splat(0.04),
            3,
            0.0,
            0.0,
            |_| pal.brass,
        );
        // A lantern on a bracket by the door.
        let lamp = door + Vec3::new(side * 0.85, 1.55, 0.2);
        m.tube(
            lamp - Vec3::new(0.0, -0.18, 0.2),
            lamp + Vec3::Y * 0.18,
            0.02,
            0.02,
            4,
            pal.ink,
            false,
        );
        m.rbox(
            lamp + Vec3::Y * 0.17,
            Vec3::new(0.1, 0.03, 0.1),
            0.01,
            Quat::IDENTITY,
            pal.ink,
            0.0,
        );
        glass.rbox(
            lamp,
            Vec3::new(0.07, 0.13, 0.07),
            0.02,
            Quat::IDENTITY,
            Vec3::ONE,
            0.0,
        );
    }
    for (k, depth) in [(0, 0.3), (1, 0.6)] {
        let h = BASE * (1.0 - k as f32 * 0.5);
        m.rbox(
            Vec3::new(0.0, h * 0.5 - 0.15, hz + depth * 0.5 + 0.05),
            Vec3::new(
                0.85 - k as f32 * 0.1,
                h * 0.5 + 0.15,
                depth * 0.5,
            ),
            0.03,
            Quat::IDENTITY,
            shade.lerp(stone, 0.5),
            0.3,
        );
    }

    // The stair turret at a back corner, with slits up it and a
    // pointed roof of slate.
    let at = Vec3::new(TURRET.x, 0.0, TURRET.y);
    m.lathe(
        at,
        &[(TURRET_RADIUS + 0.06, -0.3), (TURRET_RADIUS + 0.06, BASE)],
        14,
        |_, _| shade,
    );
    m.lathe(
        at,
        &[(TURRET_RADIUS, BASE - 0.02), (TURRET_RADIUS, TURRET_WALL)],
        14,
        |_, s| stone * (0.97 + 0.03 * (s % 2) as f32),
    );
    m.lathe(
        at,
        &[
            (TURRET_RADIUS - 0.1, TURRET_WALL - 0.05),
            (TURRET_RADIUS + 0.12, TURRET_WALL),
            (TURRET_RADIUS + 0.12, TURRET_WALL + 0.1),
            (0.0, TURRET_TIP),
        ],
        14,
        |r, _| if r < 2 { shade } else { pal.slate_roof },
    );
    m.blob(
        at + Vec3::Y * (TURRET_TIP + 0.06),
        Vec3::splat(0.08),
        3,
        0.0,
        0.0,
        |_| pal.brass,
    );
    for (k, y) in [1.4f32, 2.6, 3.8].into_iter().enumerate() {
        let a = PI * 0.75 + k as f32 * 0.5;
        let out = Vec3::new(a.sin(), 0.0, a.cos());
        let turn = Quat::from_rotation_y(a);
        m.rbox(
            at + out * (TURRET_RADIUS - 0.02) + Vec3::Y * y,
            Vec3::new(0.08, 0.26, 0.06),
            0.02,
            turn,
            pal.ink,
            0.0,
        );
    }
    (m.build(), glass.build())
}
