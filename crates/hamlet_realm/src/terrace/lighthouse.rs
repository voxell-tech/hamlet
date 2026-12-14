//! The Lighthouse as meshes, built as the stone lighthouses of a
//! coast were: a whitewashed tower that tapers as it rises from a
//! round plinth, a stone gallery on corbels with an iron rail about
//! it, the lantern room of glass between iron bars under a red domed
//! roof with its ventilator ball and vane, and the keeper's cottage
//! against its landward side. Every part is a closed solid, so that
//! none shows a hole from any side. Its +Z is the way its door
//! faces, through the cottage. The beams its lamp throws while the
//! Hand works are apart.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use bevy::prelude::*;

use super::hall::timber;
use crate::generator::house::{self, TownStyle};
use crate::meshes::{Meshing, Rng};
use crate::palette::Palette;

/// The height of the tower to the top of its vane, and of the lamp
/// in its lantern room.
pub(super) const HEIGHT: f32 = 15.6;
pub(super) const LAMP: f32 = 12.6;

/// The radius of the shaft at its foot, which is also the reach of
/// the box the tower is picked by.
pub(super) const FOOT: f32 = 1.7;

/// The radius of the plinth, the widest the tower is.
pub(super) const FOOTING: f32 = 2.5;

/// The height of the top of the plinth.
const PLINTH: f32 = 0.35;

/// The height the shaft rises to, and its radius there.
const SHAFT_TOP: f32 = 10.3;
const TOP: f32 = 1.1;

/// The heights of the gallery's floor and of its top, its radius and
/// that of its rail.
const GALLERY: (f32, f32) = (10.85, 11.05);
const GALLERY_RADIUS: f32 = 2.05;
const RAIL: f32 = 1.95;

/// The lantern room: the radius and top of its wall, the radius of
/// its glass and the height the glass rises to.
const PEDESTAL: (f32, f32) = (1.05, 11.85);
const GLASS: (f32, f32) = (0.98, 13.3);

/// The sides of the lantern room.
const SIDES: usize = 10;

/// The length of a beam and its radius at its far end.
const BEAM: (f32, f32) = (40.0, 2.6);

/// The keeper's cottage: half its width and depth, the height of its
/// walls, and where its middle stands out from the tower's.
const COTTAGE: Vec2 = Vec2::new(1.25, 1.05);
const COTTAGE_WALL: f32 = 1.75;
const COTTAGE_AT: f32 = FOOT + 0.75;

/// The shaft's radius at a height: wide at its foot and drawing in
/// as it rises, the curve of a tower built to stand the wind.
fn shaft(y: f32) -> f32 {
    let u = ((y - PLINTH) / (SHAFT_TOP - PLINTH)).clamp(0.0, 1.0);
    TOP + (FOOT - TOP) * (1.0 - u).powf(1.35)
}

/// The stone, whitewash, iron and paint of the tower and its
/// cottage, and apart from them the glass of its windows and its
/// lantern room, which burn while the Hand works.
pub(super) fn build(pal: &Palette) -> (Mesh, Mesh) {
    let (mut m, mut glass) = (Meshing::new(), Meshing::new());
    let mut rng = Rng::seeded("the Lighthouse");
    let (stone, shade) = (pal.limestone, pal.limestone_shade);
    let (white, red, iron) = (pal.whitewash, pal.terracotta, pal.ink);

    // The plinth, sunk so that no slope shows under it, its top
    // running in under the shaft.
    m.lathe(
        Vec3::ZERO,
        &[(FOOTING, -0.6), (FOOTING, PLINTH - 0.05)],
        24,
        |_, s| shade.lerp(stone, (s % 3) as f32 * 0.2),
    );
    m.lathe(
        Vec3::ZERO,
        &[
            (FOOTING, PLINTH - 0.05),
            (FOOTING - 0.05, PLINTH),
            (FOOT - 0.2, PLINTH),
        ],
        24,
        |_, _| stone,
    );
    // The shaft in courses of whitewash, each a hair from the next,
    // closed at its top under the gallery.
    let courses = 14;
    for k in 0..courses {
        let (y0, y1) = (
            PLINTH + (SHAFT_TOP - PLINTH) * k as f32 / courses as f32,
            PLINTH
                + (SHAFT_TOP - PLINTH) * (k + 1) as f32
                    / courses as f32,
        );
        let tint = white * (0.96 + 0.04 * (k % 2) as f32);
        m.lathe(
            Vec3::ZERO,
            &[(shaft(y0), y0), (shaft(y1), y1)],
            24,
            |_, _| tint,
        );
    }
    // A course of stone at its foot.
    m.lathe(
        Vec3::ZERO,
        &[
            (FOOT + 0.06, PLINTH),
            (FOOT + 0.06, PLINTH + 0.3),
            (shaft(PLINTH + 0.3), PLINTH + 0.36),
        ],
        24,
        |_, _| shade,
    );
    // The cornice, flaring out under the gallery, and the gallery's
    // floor, closed over the top.
    let (floor, deck) = GALLERY;
    m.lathe(
        Vec3::ZERO,
        &[
            (shaft(SHAFT_TOP) - 0.02, SHAFT_TOP - 0.1),
            (TOP + 0.25, SHAFT_TOP + 0.12),
            (TOP + 0.55, floor - 0.1),
            (GALLERY_RADIUS - 0.1, floor),
        ],
        24,
        |_, _| stone,
    );
    m.lathe(
        Vec3::ZERO,
        &[
            (GALLERY_RADIUS - 0.12, floor),
            (GALLERY_RADIUS, floor),
            (GALLERY_RADIUS, deck),
            (0.0, deck),
        ],
        24,
        |r, _| if r == 0 { shade } else { stone },
    );
    // Corbels under its edge, one under each stanchion.
    let posts = 16;
    let around = |k: usize, r: f32, y: f32| {
        let a = (k as f32 + 0.5) / posts as f32 * TAU;
        Vec3::new(a.cos() * r, y, a.sin() * r)
    };
    for k in 0..posts {
        let a = (k as f32 + 0.5) / posts as f32 * TAU;
        let at = around(k, GALLERY_RADIUS - 0.35, floor - 0.2);
        m.rbox(
            at,
            Vec3::new(0.3, 0.18, 0.08),
            0.03,
            Quat::from_rotation_y(-a),
            shade,
            0.1,
        );
    }
    // The rail: stanchions and two rails, all of iron.
    for k in 0..posts {
        m.tube(
            around(k, RAIL, deck),
            around(k, RAIL, deck + 0.85),
            0.028,
            0.024,
            6,
            iron,
            true,
        );
    }
    for y in [deck + 0.45, deck + 0.85] {
        m.torus(Vec3::Y * y, Vec3::Y, RAIL, 0.03, 48, iron);
    }

    // The lantern room's low wall, closed over its top under the
    // glass, with a ring of vents.
    let (wall, sill) = PEDESTAL;
    m.lathe(
        Vec3::ZERO,
        &[
            (wall, deck - 0.02),
            (wall, sill - 0.06),
            (wall + 0.07, sill - 0.02),
        ],
        SIDES * 2,
        |_, _| red,
    );
    m.lathe(
        Vec3::ZERO,
        &[
            (wall + 0.07, sill - 0.02),
            (wall + 0.07, sill),
            (0.0, sill),
        ],
        SIDES * 2,
        |_, _| red * 0.85,
    );
    for k in 0..SIDES {
        let a = (k as f32 + 0.5) / SIDES as f32 * TAU;
        let out = Vec3::new(a.cos(), 0.0, a.sin());
        m.tube(
            out * (wall - 0.04) + Vec3::Y * (deck + 0.38),
            out * (wall + 0.04) + Vec3::Y * (deck + 0.38),
            0.07,
            0.07,
            8,
            pal.brass,
            true,
        );
    }
    // The glass, and the iron bars between its panes: one up each
    // corner and a band round its middle.
    let (pane, head) = GLASS;
    glass.lathe(
        Vec3::ZERO,
        &[(pane, sill - 0.01), (pane, head)],
        SIDES,
        |_, _| Vec3::ONE,
    );
    let corner = pane + 0.02;
    for k in 0..SIDES {
        let a = k as f32 / SIDES as f32 * TAU;
        let at = Vec3::new(a.cos() * corner, 0.0, a.sin() * corner);
        m.tube(
            at + Vec3::Y * (sill - 0.02),
            at + Vec3::Y * (head + 0.02),
            0.035,
            0.035,
            5,
            iron,
            true,
        );
    }
    m.torus(
        Vec3::Y * (sill + head) * 0.5,
        Vec3::Y,
        corner,
        0.025,
        SIDES * 4,
        iron,
    );
    // The roof: a rim out over the glass, and a red dome, closed at
    // its crown under the ventilator.
    let mut roof = vec![
        (pane - 0.1, head - 0.04),
        (pane + 0.26, head),
        (pane + 0.26, head + 0.12),
    ];
    let dome = 0.92;
    for k in 1..=8 {
        let a = k as f32 / 8.0 * FRAC_PI_2;
        roof.push((
            (pane + 0.18) * a.cos(),
            head + 0.12 + dome * a.sin(),
        ));
    }
    m.lathe(Vec3::ZERO, &roof, SIDES * 2, |r, _| {
        if r < 2 { iron } else { red }
    });
    // The ventilator ball, and the rod with the vane over it.
    let crown = head + 0.12 + dome;
    m.tube(
        Vec3::Y * (crown - 0.05),
        Vec3::Y * (crown + 0.12),
        0.09,
        0.07,
        8,
        iron,
        true,
    );
    m.blob(
        Vec3::Y * (crown + 0.3),
        Vec3::splat(0.22),
        4,
        0.0,
        0.0,
        |_| pal.brass,
    );
    m.tube(
        Vec3::Y * (crown + 0.45),
        Vec3::Y * HEIGHT,
        0.03,
        0.015,
        5,
        iron,
        true,
    );
    let vane = HEIGHT - 0.45;
    m.slab(
        [
            Vec3::new(0.0, vane, -0.45),
            Vec3::new(0.0, vane, 0.35),
            Vec3::new(0.0, vane + 0.2, 0.45),
            Vec3::new(0.0, vane + 0.2, -0.3),
        ],
        Vec3::X,
        0.02,
        iron,
    );

    // Small windows up the shaft, where its stair climbs round it,
    // each in a stone surround.
    for (k, y) in [3.4f32, 5.9, 8.3].into_iter().enumerate() {
        let turn = Quat::from_rotation_y(PI * 0.75 + k as f32 * 1.9);
        let out = shaft(y);
        m.rbox(
            turn * Vec3::new(0.0, y, out - 0.02),
            Vec3::new(0.22, 0.36, 0.1),
            0.03,
            turn,
            shade,
            0.0,
        );
        glass.rbox(
            turn * Vec3::new(0.0, y, out + 0.06),
            Vec3::new(0.13, 0.26, 0.03),
            0.03,
            turn,
            Vec3::ONE,
            0.0,
        );
    }

    cottage(&mut m, &mut glass, &mut rng, pal);
    (m.build(), glass.build())
}

/// The keeper's cottage against the tower's landward side, its gable
/// and door toward +Z.
fn cottage(
    m: &mut Meshing,
    glass: &mut Meshing,
    rng: &mut Rng,
    pal: &Palette,
) {
    let style = TownStyle {
        roof: pal.terracotta,
        drift: pal.tile_drift,
        banner: pal.terracotta,
    };
    let (hx, hz) = (COTTAGE.x, COTTAGE.y);
    let z0 = COTTAGE_AT;
    let base = 0.3;
    let top = base + COTTAGE_WALL;
    // A stone base and whitewashed walls, run back into the tower.
    m.rbox(
        Vec3::new(0.0, base * 0.5 - 0.3, z0),
        Vec3::new(hx + 0.06, base * 0.5 + 0.3, hz + 0.06),
        0.04,
        Quat::IDENTITY,
        pal.limestone_shade,
        0.3,
    );
    m.rbox(
        Vec3::new(0.0, (base + top) * 0.5, z0),
        Vec3::new(hx, (top - base) * 0.5, hz),
        0.04,
        Quat::IDENTITY,
        pal.whitewash,
        0.14,
    );
    // Its roof, the ridge running out from the tower, with a gable at
    // the front and a chimney at the back.
    let eave = 0.22;
    let (ex, front, back) = (hx + eave, z0 + hz + eave, z0 - hz);
    let rise = 1.05 * ex;
    let y = top - 0.06;
    for side in [-1.0f32, 1.0] {
        house::tiles(
            m,
            rng,
            [
                [
                    Vec3::new(side * ex, y, back),
                    Vec3::new(side * ex, y, front),
                ],
                [
                    Vec3::new(0.0, y + rise, back),
                    Vec3::new(0.0, y + rise, front),
                ],
            ],
            &style,
            pal,
            (6, 7),
        );
    }
    m.rbox(
        Vec3::new(0.0, y + rise + 0.04, (front + back) * 0.5),
        Vec3::new(0.1, 0.07, (front - back) * 0.5 + 0.05),
        0.03,
        Quat::IDENTITY,
        style.roof * 0.8,
        0.0,
    );
    let gable = z0 + hz - 0.02;
    let apex = Vec3::new(0.0, y + rise - 0.06, gable);
    m.face(
        [
            Vec3::new(-hx, top - 0.04, gable),
            Vec3::new(hx, top - 0.04, gable),
            apex,
            apex,
        ],
        Vec3::Z,
        pal.whitewash,
    );
    timber(
        m,
        pal,
        Vec3::new(-hx, top, gable),
        Vec3::new(hx, top, gable),
        Vec3::Z,
    );
    let stack = Vec3::new(hx * 0.5, top, back + 0.35);
    let reach = rise * 0.6 + 0.6;
    m.rbox(
        stack + Vec3::Y * reach * 0.5,
        Vec3::new(0.17, reach * 0.5, 0.17),
        0.03,
        Quat::IDENTITY,
        pal.limestone_shade,
        0.0,
    );
    // The door in the gable, in a stone frame, and a step before it.
    let door = Vec3::new(0.0, base, z0 + hz);
    m.rbox(
        door + Vec3::new(0.0, 0.52, 0.0),
        Vec3::new(0.28, 0.54, 0.04),
        0.02,
        Quat::IDENTITY,
        pal.livery[4],
        0.25,
    );
    for side in [-1.0f32, 1.0] {
        m.rbox(
            door + Vec3::new(side * 0.36, 0.54, 0.02),
            Vec3::new(0.08, 0.58, 0.06),
            0.03,
            Quat::IDENTITY,
            pal.limestone,
            0.15,
        );
    }
    m.rbox(
        door + Vec3::new(0.0, 1.15, 0.02),
        Vec3::new(0.48, 0.08, 0.07),
        0.03,
        Quat::IDENTITY,
        pal.limestone,
        0.0,
    );
    m.rbox(
        door + Vec3::new(0.0, -0.1, 0.3),
        Vec3::new(0.45, 0.12, 0.22),
        0.03,
        Quat::IDENTITY,
        pal.limestone_shade,
        0.3,
    );
    // A window each side.
    for side in [-1.0f32, 1.0] {
        house::window(
            m,
            glass,
            pal,
            Vec3::new(side * (hx + 0.005), base + 0.9, z0 + 0.2),
            Quat::from_rotation_y(side * FRAC_PI_2),
            pal.livery[4],
            rng,
        );
    }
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
