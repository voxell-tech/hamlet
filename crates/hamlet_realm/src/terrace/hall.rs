//! The Hall as meshes, built as a hamlet's town hall would have been:
//! a ground storey of stone, a timber-framed upper storey jutting
//! out over it, a steep roof of the same tiles as the houses' with a
//! bell turret on its ridge, and a gabled porch before its doors. Its
//! +Z is the way its doors face.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::math::Affine3A;
use bevy::prelude::*;

use crate::generator::house::{self, TownStyle};
use crate::meshes::{Meshing, Rng};
use crate::palette::Palette;

/// Half the ground storey's width and depth, wall to wall.
pub(super) const HALF: Vec2 = Vec2::new(3.6, 2.0);

/// The height of the vane over the bell turret, the Hall's highest
/// point.
pub(super) const RIDGE: f32 = TOP + RISE + TURRET;

/// Where one stands before its doors, in its frame.
pub(super) const DOOR: Vec2 = Vec2::new(0.0, HALF.y + PORCH + 0.9);

/// The height of the stone base, of the floor of the upper storey
/// and of the top of its walls, and how far it juts out.
const BASE: f32 = 0.35;
const FIRST: f32 = BASE + 1.75;
const TOP: f32 = FIRST + 1.4;
const JUT: f32 = 0.18;

/// How far the roof reaches past the walls, and how high its ridge
/// rises over their top.
const EAVE: f32 = 0.3;
const RISE: f32 = 1.1 * (HALF.y + JUT + EAVE);

/// How far the porch stands out before the front wall, and its half
/// width.
const PORCH: f32 = 1.15;
const PORCH_HALF: f32 = 1.05;

/// How high the bell turret, its spire and vane reach over the
/// ridge.
const TURRET: f32 = 2.7;

/// The tiles of the Hall's roofs, the same as a hamlet's.
fn style(pal: &Palette) -> TownStyle {
    TownStyle {
        roof: pal.terracotta,
        drift: pal.tile_drift,
        banner: pal.terracotta,
    }
}

/// A timber of the frame from `a` to `b` on a wall whose outside
/// faces `out`, standing a little out of it.
pub(super) fn timber(
    meshing: &mut Meshing,
    pal: &Palette,
    a: Vec3,
    b: Vec3,
    out: Vec3,
) {
    let along = b - a;
    let y = along.normalize();
    let z = (out - y * out.dot(y)).normalize();
    let turn = Quat::from_mat3(&Mat3::from_cols(y.cross(z), y, z));
    meshing.rbox(
        (a + b) * 0.5 + out * 0.025,
        Vec3::new(0.065, along.length() * 0.5 + 0.03, 0.035),
        0.012,
        turn,
        pal.timber_dark,
        0.0,
    );
}

/// The stone, plaster, timber and tile of the Hall, and apart from
/// them the glass of its windows, which glow after dark.
pub(super) fn build(pal: &Palette) -> (Mesh, Mesh) {
    let (mut b, mut glass) = (Meshing::new(), Meshing::new());
    let mut rng = Rng::seeded("the Hall");
    let style = style(pal);
    let (stone, shade) = (pal.limestone, pal.limestone_shade);
    let livery = pal.livery[1];
    let upper = HALF + Vec2::splat(JUT);

    // A stone base, sunk so a slope never shows under it, and the
    // ground storey's stone walls on it.
    b.rbox(
        Vec3::new(0.0, BASE * 0.5 - 0.3, 0.0),
        Vec3::new(HALF.x + 0.07, BASE * 0.5 + 0.3, HALF.y + 0.07),
        0.05,
        Quat::IDENTITY,
        shade.lerp(stone, 0.5),
        0.35,
    );
    b.rbox(
        Vec3::new(0.0, (BASE + FIRST) * 0.5, 0.0),
        Vec3::new(HALF.x, (FIRST - BASE) * 0.5 + 0.02, HALF.y),
        0.04,
        Quat::IDENTITY,
        stone,
        0.14,
    );
    // Corner stones, laid long and short by turns.
    for (sx, sz) in
        [(-1.0f32, 1.0f32), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)]
    {
        let mut y = BASE + 0.13;
        let mut k = 0;
        while y < FIRST - 0.1 {
            let long = if k % 2 == 0 {
                (0.26, 0.13)
            } else {
                (0.13, 0.26)
            };
            b.rbox(
                Vec3::new(
                    sx * (HALF.x - long.0 + 0.035),
                    y,
                    sz * (HALF.y - long.1 + 0.035),
                ),
                Vec3::new(long.0, 0.14, long.1),
                0.03,
                rng.wobble(1.5),
                shade.lerp(stone, rng.range(0.2, 0.7)),
                0.1,
            );
            y += 0.3;
            k += 1;
        }
    }

    // The beam the upper storey stands on, with the joists' ends
    // showing under it front and back.
    b.rbox(
        Vec3::new(0.0, FIRST + 0.02, 0.0),
        Vec3::new(upper.x + 0.04, 0.08, upper.y + 0.04),
        0.025,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    let joists = 15;
    for k in 0..joists {
        let x = -HALF.x
            + 0.2
            + k as f32 * (HALF.x * 2.0 - 0.4) / (joists - 1) as f32;
        for side in [-1.0f32, 1.0] {
            b.rbox(
                Vec3::new(
                    x,
                    FIRST - 0.1,
                    side * (HALF.y + JUT * 0.5),
                ),
                Vec3::new(0.055, 0.06, JUT * 0.5 + 0.02),
                0.015,
                Quat::IDENTITY,
                pal.timber_dark * 0.9,
                0.0,
            );
        }
    }
    // The upper storey: plaster between a frame of timber.
    b.rbox(
        Vec3::new(0.0, (FIRST + TOP) * 0.5 + 0.05, 0.0),
        Vec3::new(upper.x, (TOP - FIRST) * 0.5, upper.y),
        0.04,
        Quat::IDENTITY,
        pal.plaster,
        0.08,
    );
    let (low, high) = (FIRST + 0.1, TOP);
    let sill = FIRST + 0.55;
    // Posts and rails on the long walls, braced at each end.
    for side in [-1.0f32, 1.0] {
        let z = side * upper.y;
        let out = Vec3::Z * side;
        let posts = 9;
        for k in 0..posts {
            let x = -upper.x
                + k as f32 * upper.x * 2.0 / (posts - 1) as f32;
            timber(
                &mut b,
                pal,
                Vec3::new(x, low, z),
                Vec3::new(x, high, z),
                out,
            );
        }
        for y in [low + 0.04, sill, high - 0.05] {
            timber(
                &mut b,
                pal,
                Vec3::new(-upper.x, y, z),
                Vec3::new(upper.x, y, z),
                out,
            );
        }
        let bay = upper.x * 2.0 / 8.0;
        for end in [-1.0f32, 1.0] {
            let outer = end * upper.x;
            let inner = end * (upper.x - bay);
            timber(
                &mut b,
                pal,
                Vec3::new(outer, sill, z),
                Vec3::new(inner, high - 0.05, z),
                out,
            );
            timber(
                &mut b,
                pal,
                Vec3::new(inner, sill, z),
                Vec3::new(outer, high - 0.05, z),
                out,
            );
        }
    }
    // And on the ends.
    for side in [-1.0f32, 1.0] {
        let x = side * upper.x;
        let out = Vec3::X * side;
        for z in [-upper.y, -upper.y * 0.33, upper.y * 0.33, upper.y]
        {
            timber(
                &mut b,
                pal,
                Vec3::new(x, low, z),
                Vec3::new(x, high, z),
                out,
            );
        }
        for y in [low + 0.04, sill, high - 0.05] {
            timber(
                &mut b,
                pal,
                Vec3::new(x, y, -upper.y),
                Vec3::new(x, y, upper.y),
                out,
            );
        }
    }

    // The roof: two slopes of tiles from the eaves to the ridge
    // along the Hall, a cap on the ridge, and the gables under it.
    let (ex, ez) = (upper.x + EAVE, upper.y + EAVE);
    let y = TOP - 0.06;
    let p = |x: f32, h: f32, z: f32| Vec3::new(x, y + h, z);
    for side in [-1.0f32, 1.0] {
        house::tiles(
            &mut b,
            &mut rng,
            [
                [
                    p(-ex * side, 0.0, ez * side),
                    p(ex * side, 0.0, ez * side),
                ],
                [p(-ex * side, RISE, 0.0), p(ex * side, RISE, 0.0)],
            ],
            &style,
            pal,
            (11, 24),
        );
    }
    b.rbox(
        p(0.0, RISE + 0.04, 0.0),
        Vec3::new(ex + 0.06, 0.08, 0.13),
        0.04,
        Quat::IDENTITY,
        style.roof * 0.8,
        0.0,
    );
    for side in [-1.0f32, 1.0] {
        let x = side * (upper.x - 0.02);
        let apex = Vec3::new(x, y + RISE - 0.08, 0.0);
        b.face(
            [
                Vec3::new(x, TOP - 0.04, -upper.y),
                Vec3::new(x, TOP - 0.04, upper.y),
                apex,
                apex,
            ],
            Vec3::X * side,
            pal.plaster,
        );
        // A king post up the gable, and a collar across it.
        let out = Vec3::X * side;
        timber(&mut b, pal, Vec3::new(x, TOP, 0.0), apex, out);
        let collar = TOP + RISE * 0.45;
        let reach = upper.y * (1.0 - 0.45);
        timber(
            &mut b,
            pal,
            Vec3::new(x, collar, -reach),
            Vec3::new(x, collar, reach),
            out,
        );
        timber(
            &mut b,
            pal,
            Vec3::new(x, TOP, -upper.y),
            Vec3::new(x, TOP, upper.y),
            out,
        );
    }
    // A chimney through the back slope.
    let stack = Vec3::new(HALF.x - 0.8, TOP, -upper.y * 0.45);
    let reach = RISE * 0.55 + 0.9;
    b.rbox(
        stack + Vec3::Y * reach * 0.5,
        Vec3::new(0.24, reach * 0.5, 0.24),
        0.03,
        Quat::IDENTITY,
        shade,
        0.0,
    );
    b.rbox(
        stack + Vec3::Y * (reach + 0.04),
        Vec3::new(0.3, 0.06, 0.3),
        0.02,
        Quat::IDENTITY,
        stone,
        0.0,
    );

    // The bell turret on the middle of the ridge: a timber lantern
    // open on every side, a bell in it, and a spire over it.
    let ridge = TOP - 0.06 + RISE;
    b.rbox(
        Vec3::new(0.0, ridge + 0.1, 0.0),
        Vec3::new(0.46, 0.32, 0.46),
        0.03,
        Quat::IDENTITY,
        pal.plaster,
        0.0,
    );
    let floor = ridge + 0.42;
    b.rbox(
        Vec3::new(0.0, floor, 0.0),
        Vec3::new(0.5, 0.04, 0.5),
        0.015,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    let roof = floor + 0.75;
    for (sx, sz) in
        [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)]
    {
        b.rbox(
            Vec3::new(sx * 0.42, (floor + roof) * 0.5, sz * 0.42),
            Vec3::new(0.05, (roof - floor) * 0.5, 0.05),
            0.012,
            Quat::IDENTITY,
            pal.timber_dark,
            0.0,
        );
    }
    b.lathe(
        Vec3::new(0.0, floor + 0.04, 0.0),
        &[
            (0.0, 0.0),
            (0.12, 0.02),
            (0.17, 0.2),
            (0.22, 0.38),
            (0.0, 0.42),
        ],
        10,
        |_, _| pal.brass,
    );
    b.rbox(
        Vec3::new(0.0, roof, 0.0),
        Vec3::new(0.52, 0.04, 0.52),
        0.015,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    // The spire is square, turned to sit on the posts.
    let spire = 1.35;
    b.at(Affine3A::from_rotation_y(PI * 0.25));
    b.lathe(
        Vec3::Y * (roof + 0.04),
        &[(0.0, 0.0), (0.78, 0.0), (0.0, spire)],
        4,
        |_, _| pal.slate_roof,
    );
    b.at(Affine3A::IDENTITY);
    let tip = roof + 0.04 + spire;
    b.blob(
        Vec3::Y * (tip + 0.05),
        Vec3::splat(0.07),
        3,
        0.0,
        0.0,
        |_| pal.brass,
    );
    b.tube(
        Vec3::Y * tip,
        Vec3::Y * (tip + 0.55),
        0.025,
        0.015,
        5,
        pal.brass,
        true,
    );
    b.slab(
        [
            Vec3::new(0.0, tip + 0.3, 0.0),
            Vec3::new(0.0, tip + 0.3, 0.34),
            Vec3::new(0.0, tip + 0.48, 0.3),
            Vec3::new(0.0, tip + 0.48, 0.0),
        ],
        Vec3::X,
        0.015,
        pal.brass,
    );

    // The porch before the doors: two posts, a floor of flags and a
    // step, and a small roof of tiles with its gable to the front.
    let (front, reach) = (HALF.y, HALF.y + PORCH);
    let eave_y = FIRST - 0.15;
    let porch_rise = 0.95 * (PORCH_HALF + 0.2);
    b.rbox(
        Vec3::new(
            0.0,
            BASE * 0.5 - 0.2,
            (front + reach) * 0.5 + 0.15,
        ),
        Vec3::new(
            PORCH_HALF + 0.25,
            BASE * 0.5 + 0.2,
            PORCH * 0.5 + 0.2,
        ),
        0.04,
        Quat::IDENTITY,
        shade,
        0.3,
    );
    b.rbox(
        Vec3::new(0.0, BASE * 0.25 - 0.1, reach + 0.55),
        Vec3::new(PORCH_HALF, BASE * 0.25 + 0.1, 0.22),
        0.03,
        Quat::IDENTITY,
        stone,
        0.3,
    );
    for side in [-1.0f32, 1.0] {
        let x = side * (PORCH_HALF - 0.1);
        b.rbox(
            Vec3::new(x, (BASE + eave_y) * 0.5, reach - 0.1),
            Vec3::new(0.09, (eave_y - BASE) * 0.5, 0.09),
            0.02,
            Quat::IDENTITY,
            pal.timber_dark,
            0.1,
        );
        // A brace from each post up to the beam.
        b.rbox(
            Vec3::new(x - side * 0.2, eave_y - 0.22, reach - 0.1),
            Vec3::new(0.035, 0.28, 0.035),
            0.01,
            Quat::from_rotation_z(side * 0.75),
            pal.timber_dark,
            0.0,
        );
    }
    b.rbox(
        Vec3::new(0.0, eave_y + 0.04, reach - 0.1),
        Vec3::new(PORCH_HALF + 0.05, 0.07, 0.08),
        0.02,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    let (px, pz0, pz1) = (PORCH_HALF + 0.25, front, reach + 0.3);
    let q = |x: f32, h: f32, z: f32| Vec3::new(x, eave_y + h, z);
    for side in [-1.0f32, 1.0] {
        let (a, c) = (side * px, 0.0);
        let (near, far) =
            if side > 0.0 { (pz0, pz1) } else { (pz1, pz0) };
        house::tiles(
            &mut b,
            &mut rng,
            [
                [q(a, 0.0, near), q(a, 0.0, far)],
                [q(c, porch_rise, near), q(c, porch_rise, far)],
            ],
            &style,
            pal,
            (5, 6),
        );
    }
    let apex = q(0.0, porch_rise - 0.06, reach - 0.12);
    b.slab(
        [
            q(-PORCH_HALF, 0.02, reach - 0.12),
            q(PORCH_HALF, 0.02, reach - 0.12),
            apex,
            apex,
        ],
        Vec3::Z,
        0.06,
        pal.plaster,
    );
    timber(&mut b, pal, q(0.0, 0.06, reach - 0.1), apex, Vec3::Z);

    // The double doors, in a frame of dressed stone under a lintel.
    let door = Vec3::new(0.0, BASE, front);
    b.rbox(
        door + Vec3::new(0.0, 0.66, 0.0),
        Vec3::new(0.5, 0.68, 0.05),
        0.02,
        Quat::IDENTITY,
        pal.timber_dark * 1.2,
        0.25,
    );
    b.rbox(
        door + Vec3::new(0.0, 0.66, 0.035),
        Vec3::new(0.012, 0.66, 0.02),
        0.005,
        Quat::IDENTITY,
        pal.timber_dark * 0.7,
        0.0,
    );
    for side in [-1.0f32, 1.0] {
        b.rbox(
            door + Vec3::new(side * 0.6, 0.68, 0.03),
            Vec3::new(0.1, 0.72, 0.07),
            0.03,
            Quat::IDENTITY,
            stone,
            0.15,
        );
        b.blob(
            door + Vec3::new(side * 0.12, 0.66, 0.07),
            Vec3::splat(0.04),
            3,
            0.0,
            0.0,
            |_| pal.brass,
        );
    }
    b.rbox(
        door + Vec3::new(0.0, 1.46, 0.03),
        Vec3::new(0.72, 0.1, 0.09),
        0.03,
        Quat::IDENTITY,
        stone,
        0.0,
    );

    // Windows: on the ground storey to each side of the porch and at
    // the back, and a row along the upper storey all round.
    let ground = BASE + 0.95;
    let upstairs = sill + 0.38;
    let mut spots = Vec::new();
    for x in [-2.75f32, -1.75, 1.75, 2.75] {
        spots.push((Vec3::new(x, ground, HALF.y + 0.005), 0.0));
    }
    for x in [-2.4f32, -0.8, 0.8, 2.4] {
        spots.push((Vec3::new(x, ground, -HALF.y - 0.005), PI));
    }
    let bay = upper.x * 2.0 / 8.0;
    for k in [1, 2, 3, 4, 5, 6] {
        let x = -upper.x + (k as f32 + 0.5) * bay;
        spots.push((Vec3::new(x, upstairs, upper.y + 0.03), 0.0));
        spots.push((Vec3::new(x, upstairs, -upper.y - 0.03), PI));
    }
    for side in [-1.0f32, 1.0] {
        spots.push((
            Vec3::new(side * (HALF.x + 0.005), ground, 0.0),
            side * FRAC_PI_2,
        ));
        for z in [-upper.y * 0.66, upper.y * 0.66] {
            spots.push((
                Vec3::new(side * (upper.x + 0.03), upstairs, z),
                side * FRAC_PI_2,
            ));
        }
    }
    for (at, turn) in spots {
        house::window(
            &mut b,
            &mut glass,
            pal,
            at,
            Quat::from_rotation_y(turn),
            livery,
            &mut rng,
        );
    }
    (b.build(), glass.build())
}
