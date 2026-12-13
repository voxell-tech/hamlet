//! The Hall as meshes: a long hall of plaster on a stone plinth,
//! under a slate roof that sweeps down over a porch of columns at its
//! front. Its +Z is the way its door faces.

use bevy::prelude::*;

use crate::meshes::Meshing;
use crate::palette::Palette;

/// Half the hall's width and depth, wall to wall.
pub(super) const HALF: Vec2 = Vec2::new(8.0, 5.0);

/// The height of its ridge.
pub(super) const RIDGE: f32 = 9.0;

/// Where one stands before its door, in its frame.
pub(super) const DOOR: Vec2 = Vec2::new(0.0, 6.0);

/// The height of the plinth, the top of the walls and the eave over
/// the porch, and how far out the porch reaches.
const PLINTH: f32 = 0.6;
const EAVE: f32 = 5.0;
const PORCH_EAVE: f32 = 4.4;
const PORCH: f32 = 7.2;

/// The roof's height `z` out from the ridge toward the porch, or
/// back from it when `z` is below zero.
fn roof(z: f32) -> f32 {
    if z >= 0.0 {
        RIDGE - (RIDGE - PORCH_EAVE) * z / PORCH
    } else {
        RIDGE - (RIDGE - EAVE) * -z / (HALF.y + 0.6)
    }
}

/// A slab of the roof from the ridge down to `z`, `over` past the
/// gables.
fn slope(meshing: &mut Meshing, z: f32, over: f32, colour: Vec3) {
    let (low, high) = (Vec2::new(z, roof(z)), Vec2::new(0.0, RIDGE));
    let middle = (low + high) * 0.5;
    let run = low - high;
    let tilt = (-run.y).atan2(run.x.abs()) * z.signum();
    meshing.rbox(
        Vec3::new(0.0, middle.y + 0.12, middle.x),
        Vec3::new(HALF.x + over, 0.14, run.length() * 0.5 + 0.1),
        0.04,
        Quat::from_rotation_x(tilt),
        colour,
        0.0,
    );
}

/// A window on the wall at `at`, facing `out`, with a pane of glass.
fn window(
    meshing: &mut Meshing,
    glass: &mut Meshing,
    pal: &Palette,
    at: Vec3,
    out: Vec3,
) {
    let turn = Quat::from_rotation_arc(Vec3::Z, out);
    meshing.rbox(
        at + out * 0.06,
        Vec3::new(0.72, 0.95, 0.1),
        0.03,
        turn,
        pal.timber_dark,
        0.0,
    );
    glass.rbox(
        at + out * 0.18,
        Vec3::new(0.56, 0.78, 0.03),
        0.05,
        turn,
        Vec3::ONE,
        0.0,
    );
}

/// The stone, plaster, timber and slate of the hall, and apart from
/// them the glass of its windows, which glow after dark.
pub(super) fn build(pal: &Palette) -> (Mesh, Mesh) {
    let (mut meshing, mut glass) = (Meshing::new(), Meshing::new());
    let (stone, shade) = (pal.limestone, pal.limestone_shade);
    // The plinth, under the hall and its porch, and a step before it.
    let (back, front) = (-HALF.y - 0.9, PORCH + 0.4);
    meshing.rbox(
        Vec3::new(0.0, PLINTH * 0.5, (back + front) * 0.5),
        Vec3::new(HALF.x + 0.9, PLINTH * 0.5, (front - back) * 0.5),
        0.05,
        Quat::IDENTITY,
        shade,
        0.4,
    );
    meshing.rbox(
        Vec3::new(0.0, PLINTH * 0.25, front + 0.45),
        Vec3::new(2.6, PLINTH * 0.25, 0.45),
        0.03,
        Quat::IDENTITY,
        stone,
        0.2,
    );
    // The walls, and a timber post at each corner.
    let tall = EAVE - PLINTH;
    meshing.rbox(
        Vec3::new(0.0, PLINTH + tall * 0.5, 0.0),
        Vec3::new(HALF.x, tall * 0.5, HALF.y),
        0.05,
        Quat::IDENTITY,
        pal.plaster,
        0.3,
    );
    for (x, z) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
    {
        let at = Vec3::new(x * HALF.x, 0.0, z * HALF.y);
        meshing.tube(
            at + Vec3::Y * PLINTH,
            at + Vec3::Y * EAVE,
            0.22,
            0.22,
            6,
            pal.timber_dark,
            false,
        );
    }
    // The gables, filling the walls up under the roof.
    for x in [-HALF.x, HALF.x] {
        let low = -HALF.y;
        meshing.face(
            [
                Vec3::new(x, EAVE, low),
                Vec3::new(x, EAVE, HALF.y),
                Vec3::new(x, roof(HALF.y), HALF.y),
                Vec3::new(x, RIDGE, 0.0),
            ],
            Vec3::X * x.signum(),
            pal.plaster_worn,
        );
    }
    // The roof, and a ridge of darker slate.
    slope(&mut meshing, PORCH + 0.3, 0.6, pal.slate_roof);
    slope(&mut meshing, -HALF.y - 0.6, 0.6, pal.slate_roof);
    meshing.tube(
        Vec3::new(-HALF.x - 0.7, RIDGE + 0.2, 0.0),
        Vec3::new(HALF.x + 0.7, RIDGE + 0.2, 0.0),
        0.2,
        0.2,
        6,
        shade,
        true,
    );
    // The porch's columns, from the plinth up to the roof.
    let line = (HALF.y + PORCH) * 0.5 + 0.6;
    for x in [-6.0, -2.4, 2.4, 6.0] {
        meshing.tube(
            Vec3::new(x, PLINTH, line),
            Vec3::new(x, roof(line), line),
            0.3,
            0.26,
            10,
            stone,
            false,
        );
    }
    // The double door, with a fanlight over it.
    meshing.rbox(
        Vec3::new(0.0, PLINTH + 1.7, HALF.y + 0.05),
        Vec3::new(1.3, 1.7, 0.1),
        0.03,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    glass.rbox(
        Vec3::new(0.0, PLINTH + 3.75, HALF.y + 0.12),
        Vec3::new(1.1, 0.28, 0.03),
        0.05,
        Quat::IDENTITY,
        Vec3::ONE,
        0.0,
    );
    // Windows: two beside the door, four at the back, one at each
    // end.
    let y = PLINTH + 2.4;
    for x in [-5.2, 5.2] {
        let at = Vec3::new(x, y, HALF.y);
        window(&mut meshing, &mut glass, pal, at, Vec3::Z);
    }
    for x in [-5.4, -1.8, 1.8, 5.4] {
        let at = Vec3::new(x, y, -HALF.y);
        window(&mut meshing, &mut glass, pal, at, Vec3::NEG_Z);
    }
    for x in [-HALF.x, HALF.x] {
        let out = Vec3::X * x.signum();
        window(
            &mut meshing,
            &mut glass,
            pal,
            Vec3::new(x, y, 0.0),
            out,
        );
    }
    (meshing.build(), glass.build())
}
