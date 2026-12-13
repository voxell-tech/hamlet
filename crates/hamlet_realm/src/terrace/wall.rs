//! The terrace's wall and its stage as meshes. The wall is built
//! about the terrace's middle from the land as it lies, its foot
//! sunk below the ground about it; it stands open where the ramp
//! goes down.

use std::f32::consts::TAU;

use bevy::prelude::*;

use crate::generator::land::{Land, Terrace};
use crate::meshes::Meshing;
use crate::palette::Palette;

/// How many stretches the wall is built in.
const STRETCHES: usize = 96;

/// The thickness of the wall, and how high its parapet stands over
/// the terrace's top.
const THICK: f32 = 0.7;
const PARAPET: f32 = 0.55;

/// The radius of the stage and the height of its top.
pub(super) const STAGE: f32 = 3.2;
pub(super) const STAGE_TOP: f32 = 0.45;

/// True where the wall stands open for the ramp, at `p` on its line.
fn at_ramp(terrace: &Terrace, p: Vec2) -> bool {
    let off = p - terrace.at;
    off.dot(terrace.ramp) > 0.0
        && off.perp_dot(terrace.ramp).abs() < Terrace::RAMP_HALF + 0.9
}

/// The wall about the terrace, measured from its middle at the
/// height of the sea.
pub(super) fn build(land: &Land, pal: &Palette) -> Mesh {
    let mut meshing = Meshing::new();
    let terrace = land.terrace();
    let middle = terrace.radius + Terrace::FACE * 0.5;
    let top = terrace.y + PARAPET;
    let stretch = TAU * middle / STRETCHES as f32;
    for k in 0..STRETCHES {
        let a = (k as f32 + 0.5) / STRETCHES as f32 * TAU;
        let way = Vec2::from_angle(a);
        let p = terrace.at + way * middle;
        if at_ramp(terrace, p) {
            continue;
        }
        // Its foot below the lowest ground before or behind it.
        let outside = terrace.at + way * (middle + THICK + 1.0);
        let foot = land.height(outside).min(land.height(p)) - 0.6;
        let tall = top - foot;
        let colour =
            pal.limestone_shade.lerp(pal.rock, (k % 4) as f32 * 0.08);
        // Its length along the wall's line.
        let along = Quat::from_rotation_y(TAU / 4.0 - a);
        meshing.rbox(
            Vec3::new(
                way.x * middle,
                foot + tall * 0.5,
                way.y * middle,
            ),
            Vec3::new(stretch * 0.52, tall * 0.5, THICK * 0.5),
            0.04,
            along,
            colour,
            0.2,
        );
        // A coping stone along the top.
        meshing.rbox(
            Vec3::new(way.x * middle, top + 0.08, way.y * middle),
            Vec3::new(stretch * 0.5, 0.08, THICK * 0.5 + 0.08),
            0.03,
            along,
            pal.limestone,
            0.0,
        );
    }
    meshing.build()
}

/// The stage before the Hall: a round dais of stone, and apart from
/// it the ring of light set in its top.
pub(super) fn stage(pal: &Palette) -> (Mesh, Mesh) {
    let mut meshing = Meshing::new();
    meshing.lathe(
        Vec3::ZERO,
        &[
            (STAGE, -0.4),
            (STAGE, STAGE_TOP - 0.06),
            (STAGE - 0.08, STAGE_TOP),
            (0.0, STAGE_TOP),
        ],
        32,
        |r, _| {
            if r < 2 {
                pal.limestone_shade
            } else {
                pal.limestone
            }
        },
    );
    let mut ring = Meshing::new();
    ring.lathe(
        Vec3::ZERO,
        &[
            (STAGE - 0.3, STAGE_TOP - 0.02),
            (STAGE - 0.4, STAGE_TOP + 0.04),
            (STAGE - 0.5, STAGE_TOP - 0.02),
        ],
        32,
        |_, _| Vec3::ONE,
    );
    (meshing.build(), ring.build())
}
