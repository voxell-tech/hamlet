//! The Lighthouse as meshes: a tapering stone tower banded in red,
//! with a gallery under its lantern room and a domed cap, and the
//! beams its lamp throws while the Hand works. Its +Z is the way its
//! door faces.

use std::f32::consts::{PI, TAU};

use bevy::prelude::*;

use crate::meshes::Meshing;
use crate::palette::Palette;

/// The height of the tower to the top of its cap, and of the lamp in
/// its lantern room.
pub(super) const HEIGHT: f32 = 27.5;
pub(super) const LAMP: f32 = 23.2;

/// The radius of the shaft at its foot, which is also the reach of
/// the box the tower is picked by.
pub(super) const FOOT: f32 = 3.4;

/// The radius of the lowest step of its footing, the widest it is.
pub(super) const FOOTING: f32 = 5.6;

/// The height of the top of that lowest step.
const LOWER_TIER: f32 = 0.4;

/// The heights the shaft rises between, and its radius at the top.
const SHAFT: (f32, f32) = (1.0, 20.5);
const TOP: f32 = 2.3;

/// The length of a beam and its radius at its far end.
const BEAM: (f32, f32) = (46.0, 3.2);

/// The shaft's radius at a height.
fn shaft(y: f32) -> f32 {
    let (low, high) = SHAFT;
    FOOT + (TOP - FOOT) * ((y - low) / (high - low)).clamp(0.0, 1.0)
}

/// The stone, paint and brass of the tower, and apart from them the
/// glass of its windows and its lantern room, which burn while the
/// Hand works.
pub(super) fn build(pal: &Palette) -> (Mesh, Mesh) {
    let (mut meshing, mut glass) = (Meshing::new(), Meshing::new());
    let (stone, shade) = (pal.limestone, pal.limestone_shade);
    let red = pal.terracotta;
    // A footing of two steps, and the shaft rising from it.
    meshing.lathe(
        Vec3::ZERO,
        &[
            (FOOTING, 0.0),
            (FOOTING, LOWER_TIER),
            (4.6, LOWER_TIER),
            (4.6, 0.9),
            (FOOT + 0.6, 0.9),
        ],
        20,
        |r, s| shade.lerp(stone, ((r + s) % 3) as f32 * 0.2),
    );
    // Bands of white and red up the shaft.
    let rings = [1.0, 5.0, 8.8, 12.6, 16.6, 20.5];
    for (k, pair) in rings.windows(2).enumerate() {
        let paint = if k % 2 == 1 { red } else { stone };
        meshing.lathe(
            Vec3::ZERO,
            &[(shaft(pair[0]), pair[0]), (shaft(pair[1]), pair[1])],
            18,
            |_, s| paint.lerp(shade, (s % 2) as f32 * 0.05),
        );
    }
    // The door, under a lintel, and the step before it.
    meshing.rbox(
        Vec3::new(0.0, 1.95, shaft(1.9) - 0.04),
        Vec3::new(0.85, 1.05, 0.12),
        0.04,
        Quat::IDENTITY,
        pal.timber_dark,
        0.0,
    );
    meshing.rbox(
        Vec3::new(0.0, 3.1, shaft(3.0) - 0.02),
        Vec3::new(1.1, 0.12, 0.2),
        0.03,
        Quat::IDENTITY,
        shade,
        0.0,
    );
    let bottom = LOWER_TIER - 0.02;
    meshing.rbox(
        Vec3::new(0.0, (0.66 + bottom) * 0.5, 4.95),
        Vec3::new(1.4, (0.66 - bottom) * 0.5, 0.5),
        0.02,
        Quat::IDENTITY,
        stone,
        0.0,
    );
    // Small windows up the shaft, each turned a little from the one
    // below, with a glowing pane in each. The frame stands out of the
    // faceted wall, and the glass out of the frame, so that no face
    // of one lies on a face of another.
    for (k, y) in [6.8f32, 10.7, 14.6, 18.4].into_iter().enumerate() {
        let turn = Quat::from_rotation_y(PI + k as f32 * 1.3);
        let out = shaft(y);
        meshing.rbox(
            turn * Vec3::new(0.0, y, out + 0.02),
            Vec3::new(0.3, 0.6, 0.14),
            0.03,
            turn,
            pal.timber_dark,
            0.0,
        );
        glass.rbox(
            turn * Vec3::new(0.0, y, out + 0.19),
            Vec3::new(0.2, 0.48, 0.03),
            0.08,
            turn,
            Vec3::ONE,
            0.0,
        );
    }
    // The gallery on corbels, with a rail about it.
    meshing.lathe(
        Vec3::ZERO,
        &[
            (shaft(20.5), 20.2),
            (3.5, 20.9),
            (3.8, 21.0),
            (3.8, 21.4),
            (3.5, 21.4),
        ],
        20,
        |r, _| if r < 2 { shade } else { stone },
    );
    let posts = 16;
    let post = |k: usize| {
        let a = k as f32 / posts as f32 * TAU;
        Vec3::new(a.cos() * 3.6, 21.4, a.sin() * 3.6)
    };
    for k in 0..posts {
        meshing.tube(
            post(k),
            post(k) + Vec3::Y * 1.0,
            0.06,
            0.05,
            6,
            pal.steel,
            true,
        );
        meshing.tube(
            post(k) + Vec3::Y * 1.0,
            post(k + 1) + Vec3::Y * 1.0,
            0.05,
            0.05,
            5,
            pal.steel,
            false,
        );
    }
    // The lantern room: glass all round between brass mullions, on a
    // low wall, under a ring of brass.
    meshing.lathe(
        Vec3::ZERO,
        &[(2.2, 21.4), (2.2, 21.9), (2.35, 21.95), (2.35, 22.05)],
        16,
        |_, _| red,
    );
    glass.lathe(
        Vec3::ZERO,
        &[(2.05, 22.0), (2.05, 24.6)],
        16,
        |_, _| Vec3::ONE,
    );
    for k in 0..8 {
        let a = k as f32 / 8.0 * TAU;
        let at = Vec3::new(a.cos() * 2.12, 0.0, a.sin() * 2.12);
        meshing.tube(
            at + Vec3::Y * 22.0,
            at + Vec3::Y * 24.6,
            0.06,
            0.06,
            5,
            pal.brass,
            false,
        );
    }
    meshing.lathe(
        Vec3::ZERO,
        &[(2.0, 24.55), (2.45, 24.6), (2.45, 24.85), (2.0, 24.9)],
        16,
        |_, _| pal.brass,
    );
    // The cap: a red dome, a ball and a vane over it.
    let dome = (0..=7)
        .map(|k| {
            let a = k as f32 / 7.0 * PI * 0.5;
            (2.35 * a.cos(), 24.85 + 1.9 * a.sin())
        })
        .collect::<Vec<_>>();
    meshing.lathe(Vec3::ZERO, &dome, 16, |_, s| {
        red.lerp(shade, (s % 2) as f32 * 0.06)
    });
    meshing.blob(
        Vec3::Y * (HEIGHT - 0.55),
        Vec3::splat(0.3),
        3,
        0.0,
        0.0,
        |_| pal.brass,
    );
    meshing.tube(
        Vec3::Y * (HEIGHT - 0.3),
        Vec3::Y * (HEIGHT + 0.9),
        0.05,
        0.01,
        5,
        pal.brass,
        true,
    );
    // The lamp itself, a ball of glowing glass in the middle of the
    // room.
    glass.blob(
        Vec3::Y * LAMP,
        Vec3::splat(0.65),
        4,
        0.0,
        0.0,
        |_| Vec3::ONE,
    );
    (meshing.build(), glass.build())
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
            0.35,
            radius,
            12,
            Vec3::ONE,
            false,
        );
    }
    meshing.build()
}
