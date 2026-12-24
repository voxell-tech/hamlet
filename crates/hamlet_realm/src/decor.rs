//! What a skin puts about the world: a Santa hat, and the things a
//! hamlet's common is decorated with. A skin's file lists those it
//! wants under `decorations`.

use std::f32::consts::TAU;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use serde::Deserialize;

use crate::generator::Common;
use crate::generator::land::Land;
use crate::meshes::{Meshing, Rng};
use crate::skin::Worn;
use crate::stock::Stock;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decoration {
    /// A decorated tree with a star.
    Tree,
    /// Strings of coloured lights around the common and on the tree.
    Lights,
    Presents,
    Snowman,
}

/// Where the tree and the snowman stand on a common, clear of its
/// board, its lantern and the way to the hall.
/// The height of the ground everything here is modelled on.
const GROUND: f32 = 0.1;

const TREE: Vec3 = Vec3::new(2.5, GROUND, 1.7);
const SNOWMAN: Vec3 = Vec3::new(-1.7, GROUND, 3.1);

/// The radius of the ring of posts, and how high they are.
const RING: f32 = 4.9;
const POST: f32 = 2.6;

const RED: Vec3 = Vec3::new(0.55, 0.022, 0.018);
const GOLD: Vec3 = Vec3::new(0.85, 0.5, 0.06);
const GREEN: Vec3 = Vec3::new(0.025, 0.17, 0.07);
const BLUE: Vec3 = Vec3::new(0.03, 0.16, 0.6);
const SNOW: Vec3 = Vec3::splat(0.82);
const WOOD: Vec3 = Vec3::new(0.09, 0.045, 0.02);

/// The tree's tiers: the height of each one's skirt, its radius and
/// how far it rises.
const TIERS: [(f32, f32, f32); 4] = [
    (0.45, 1.15, 1.15),
    (1.15, 0.92, 1.05),
    (1.8, 0.68, 0.95),
    (2.4, 0.44, 0.85),
];

/// A Santa hat with its base at the origin, its band 0.22 out, and
/// its point flopped to one side.
pub(crate) fn santa_hat(cloth: &mut Meshing) {
    let fur = Vec3::splat(0.86);
    let cone = [
        (0.182, 0.02),
        (0.158, 0.09),
        (0.115, 0.165),
        (0.07, 0.225),
        (0.0, 0.245),
    ];
    cloth.lathe(Vec3::ZERO, &cone, 16, |_, _| RED);
    let band = [
        (0.17, -0.006),
        (0.21, 0.0),
        (0.218, 0.03),
        (0.205, 0.058),
        (0.165, 0.064),
    ];
    cloth.lathe(Vec3::ZERO, &band, 18, |_, s| {
        fur * if s % 2 == 0 { 1.0 } else { 0.93 }
    });
    let bend = Vec3::new(0.1, 0.27, -0.01);
    let end = Vec3::new(0.235, 0.18, -0.02);
    cloth.tube(Vec3::Y * 0.2, bend, 0.082, 0.047, 10, RED, false);
    cloth.tube(bend, end, 0.047, 0.02, 10, RED, false);
    cloth.blob(end, Vec3::splat(0.056), 5, 0.1, 3.0, |_| fur);
}

fn ball(m: &mut Meshing, at: Vec3, r: f32, colour: Vec3) {
    m.blob(at, Vec3::splat(r), 4, 0.0, 0.0, |_| colour);
}

fn tree(m: &mut Meshing) {
    m.tube(TREE, TREE + Vec3::Y * 0.6, 0.16, 0.12, 8, WOOD, true);
    for (y, r, rise) in TIERS {
        let at = TREE + Vec3::Y * y;
        let cone = [(0.0, 0.0), (r, 0.0), (0.0, rise)];
        m.lathe(at, &cone, 12, |_, s| {
            GREEN * if s % 2 == 0 { 1.0 } else { 0.8 }
        });
        // Snow lying along the skirt.
        for i in 0..12 {
            let a = i as f32 / 12.0 * TAU;
            let p = Vec3::new(a.cos(), 0.0, a.sin()) * r * 0.95;
            ball(m, at + p + Vec3::Y * 0.04, 0.07, SNOW);
        }
        // Baubles halfway up.
        for i in 0..6 {
            let a = i as f32 / 6.0 * TAU + y * 3.0;
            let p = Vec3::new(a.cos(), 0.0, a.sin()) * r * 0.62;
            let colour = [RED, GOLD, BLUE][i % 3];
            ball(m, at + p + Vec3::Y * rise * 0.38, 0.085, colour);
        }
    }
}

/// The star over the tree, which shines.
fn star(glow: &mut Meshing) {
    let top = TREE + Vec3::Y * 3.4;
    let shine = Vec3::new(3.0, 2.1, 0.5);
    ball(glow, top, 0.1, shine);
    for i in 0..5 {
        let a = i as f32 / 5.0 * TAU;
        let out = Vec3::new(a.sin(), a.cos(), 0.0);
        glow.tube(top, top + out * 0.34, 0.07, 0.004, 4, shine, true);
    }
}

/// A bulb's colour, by its place in a string.
fn bulb(i: usize) -> Vec3 {
    [
        Vec3::new(3.0, 0.15, 0.1),
        Vec3::new(3.0, 1.8, 0.2),
        Vec3::new(0.15, 2.2, 0.4),
        Vec3::new(0.2, 0.7, 3.0),
    ][i % 4]
}

fn tree_lights(glow: &mut Meshing) {
    for i in 0..44 {
        let k = i as f32 / 44.0;
        let y = 0.6 + k * 2.4;
        let r = 1.13 - k * 0.95;
        let a = k * TAU * 4.0;
        let p = Vec3::new(a.cos() * r, y, a.sin() * r);
        ball(glow, TREE + p, 0.045, bulb(i));
    }
}

fn string_lights(m: &mut Meshing, glow: &mut Meshing) {
    const POSTS: usize = 8;
    let post = |i: usize| {
        let a = (i as f32 + 0.5) / POSTS as f32 * TAU;
        Vec3::new(a.cos() * RING, GROUND, a.sin() * RING)
    };
    for i in 0..POSTS {
        let (a, b) = (post(i), post((i + 1) % POSTS));
        let top = Vec3::Y * POST;
        m.tube(a, a + top, 0.05, 0.035, 6, WOOD, true);
        ball(m, a + top, 0.07, SNOW);
        let hung = |k: f32| {
            (a + top).lerp(b + top, k) - Vec3::Y * 1.6 * k * (1.0 - k)
        };
        for part in 0..8 {
            let (from, to) =
                (part as f32 / 8.0, (part + 1) as f32 / 8.0);
            let wire = WOOD * 0.3;
            m.tube(hung(from), hung(to), 0.01, 0.01, 4, wire, false);
            if part > 0 {
                let at = hung(from) - Vec3::Y * 0.08;
                ball(glow, at, 0.075, bulb(i * 7 + part));
            }
        }
    }
}

fn presents(m: &mut Meshing) {
    let mut rng = Rng::seeded("presents");
    let each = [
        (Vec3::new(-1.25, 0.0, 0.25), 0.26, RED, GOLD),
        (Vec3::new(-0.75, 0.0, 0.95), 0.2, BLUE, SNOW),
        (Vec3::new(0.2, 0.0, 1.3), 0.24, GOLD, RED),
        (Vec3::new(0.85, 0.0, 0.95), 0.17, SNOW, GREEN),
    ];
    for (from_tree, half, paper, ribbon) in each {
        let turn = Quat::from_rotation_y(rng.range(0.0, TAU));
        let at = TREE + from_tree + Vec3::Y * half;
        m.rbox(at, Vec3::splat(half), 0.02, turn, paper, 0.0);
        for wide in [
            Vec3::new(half + 0.008, half + 0.008, 0.045),
            Vec3::new(0.045, half + 0.008, half + 0.008),
        ] {
            m.rbox(at, wide, 0.004, turn, ribbon, 0.0);
        }
        ball(m, at + Vec3::Y * (half + 0.05), 0.07, ribbon);
    }
}

fn snowman(m: &mut Meshing) {
    let at = |y: f32| SNOWMAN + Vec3::Y * y;
    ball(m, at(0.42), 0.48, SNOW);
    ball(m, at(1.05), 0.34, SNOW);
    ball(m, at(1.55), 0.25, SNOW);
    // Its face looks toward the middle of the common.
    let face = (-SNOWMAN.with_y(0.0)).normalize();
    let side = face.cross(Vec3::Y);
    let coal = Vec3::splat(0.01);
    for k in [-1.0f32, 1.0] {
        ball(
            m,
            at(1.62) + face * 0.23 + side * k * 0.08,
            0.035,
            coal,
        );
        m.tube(
            at(1.1) + side * k * 0.28,
            at(1.4) + side * k * 0.72,
            0.028,
            0.018,
            5,
            WOOD,
            true,
        );
    }
    for y in [0.95, 1.13] {
        ball(m, at(y) + face * 0.33, 0.035, coal);
    }
    let carrot = Vec3::new(0.8, 0.22, 0.01);
    m.tube(
        at(1.54) + face * 0.22,
        at(1.52) + face * 0.46,
        0.045,
        0.004,
        6,
        carrot,
        true,
    );
    m.torus(at(1.33), Vec3::Y, 0.22, 0.06, 14, RED);
    let brim = [(0.0, 0.0), (0.27, 0.0), (0.0, 0.03)];
    m.lathe(at(1.74), &brim, 14, |_, _| coal);
    m.tube(at(1.74), at(2.02), 0.16, 0.17, 12, coal, true);
}

/// The meshes every common shares: what stands there, and what
/// shines.
#[derive(Resource)]
struct Dressing {
    solid: Handle<Mesh>,
    glow: Option<(Handle<Mesh>, Handle<StandardMaterial>)>,
}

fn prepare(
    mut commands: Commands,
    worn: Res<Worn>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let has = |what| worn.decorations().contains(&what);
    let (mut solid, mut glow) = (Meshing::new(), Meshing::new());
    if has(Decoration::Tree) {
        tree(&mut solid);
        star(&mut glow);
    }
    if has(Decoration::Lights) {
        string_lights(&mut solid, &mut glow);
        if has(Decoration::Tree) {
            tree_lights(&mut glow);
        }
    }
    if has(Decoration::Presents) {
        presents(&mut solid);
    }
    if has(Decoration::Snowman) {
        snowman(&mut solid);
    }
    if solid.is_empty() {
        return;
    }
    let glow = (!glow.is_empty()).then(|| {
        let unlit = StandardMaterial {
            unlit: true,
            ..default()
        };
        (meshes.add(glow.build()), materials.add(unlit))
    });
    commands.insert_resource(Dressing {
        solid: meshes.add(solid.build()),
        glow,
    });
}

fn dress(
    mut commands: Commands,
    dressing: Res<Dressing>,
    stock: Res<Stock>,
    land: Res<Land>,
    commons: Query<Entity, Added<Common>>,
) {
    let paving = land.set.town.plaza_lift - GROUND;
    let at = Transform::from_xyz(0.0, paving, 0.0);
    for common in &commons {
        commands.spawn((
            Mesh3d(dressing.solid.clone()),
            MeshMaterial3d(stock.matte.clone()),
            at,
            ChildOf(common),
        ));
        if let Some((mesh, shine)) = &dressing.glow {
            commands.spawn((
                Mesh3d(mesh.clone()),
                MeshMaterial3d(shine.clone()),
                NotShadowCaster,
                at,
                ChildOf(common),
            ));
        }
    }
}

pub fn plugin(app: &mut App) {
    app.add_systems(Startup, prepare).add_systems(
        Update,
        dress.run_if(resource_exists::<Dressing>),
    );
}
