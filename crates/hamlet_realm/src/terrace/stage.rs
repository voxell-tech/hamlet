//! The stage before the Hall. The profile a chief has chosen on the
//! Hub's Hall tab comes out as a hologram of its robot: it walks from
//! the Hall's door and stands on the stage, and walks back in when
//! another is chosen or none is.

use bevy::prelude::*;
use hamlet_client::realm::Profile;
use hamlet_protocol::client::{Arrival, ProfileId};

use super::{door, stage_at};
use crate::Clock;
use crate::generator::land::Land;
use crate::harbor::overland;
use crate::keeper::{self, Kit, Motion, Trip, Who};
use crate::meshes::Meshing;
use crate::palette::Palette;
use crate::pick::{self, Named, PickSettings, Thing, hit_box};

/// The radius of the stage and the height of its top.
const STAGE: f32 = 2.6;
const STAGE_TOP: f32 = 0.35;

/// The stage as meshes: a low round of stone, and apart from it the
/// ring of light set in its top.
pub(super) fn dais(pal: &Palette) -> (Mesh, Mesh) {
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
            (STAGE - 0.25, STAGE_TOP - 0.02),
            (STAGE - 0.33, STAGE_TOP + 0.03),
            (STAGE - 0.41, STAGE_TOP - 0.02),
        ],
        32,
        |_, _| Vec3::ONE,
    );
    (meshing.build(), ring.build())
}

/// The profile chosen on the Hall tab, whose hologram stands on the
/// stage; none while no profile is chosen there.
#[derive(Resource, Default, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Staged(pub Option<ProfileId>);

/// The hologram of a profile, on its way to the stage or back in.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Hologram {
    pub(super) profile: ProfileId,
    /// Whether it is going back into the Hall.
    pub(super) back: bool,
}

/// A hologram whose parts are not yet drawn in the glow.
#[derive(Component)]
pub(super) struct Unlit;

/// The glow every hologram is drawn in.
#[derive(Resource)]
pub(super) struct Glow(Handle<StandardMaterial>);

/// How strongly a hologram glows, and how much of what is behind it
/// shows through.
const GLOW: f32 = 2.4;
const OPACITY: f32 = 0.55;

pub(super) fn prepare(
    mut commands: Commands,
    pal: Res<Palette>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let hue = pal.rune;
    commands.insert_resource(Glow(materials.add(StandardMaterial {
        base_color: Color::linear_rgba(hue.x, hue.y, hue.z, OPACITY),
        emissive: LinearRgba::rgb(hue.x, hue.y, hue.z) * GLOW,
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        ..default()
    })));
}

/// The way on foot from `from` to `to` on the terrace's top, stepping
/// up onto the stage where it crosses it.
fn walk(land: &Land, from: Vec2, to: Vec2) -> Vec<Vec3> {
    let stage = stage_at(land);
    let mut way = overland(land, from, to);
    for point in &mut way {
        if point.xz().distance(stage) < STAGE - 0.2 {
            point.y += STAGE_TOP;
        }
    }
    way
}

/// Sends the hologram of a profile no longer chosen back into the
/// Hall, and brings the chosen one out to the stage.
pub(super) fn call(
    mut commands: Commands,
    staged: Res<Staged>,
    clock: Res<Clock>,
    motion: Res<Motion>,
    land: Res<Land>,
    kit: Res<Kit>,
    pick: Res<PickSettings>,
    profiles: Query<(Entity, &Profile)>,
    mut holograms: Query<(Entity, &mut Hologram, &Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let door = door(&land);
    for (entity, mut hologram, at) in &mut holograms {
        if hologram.back || staged.0 == Some(hologram.profile) {
            continue;
        }
        hologram.back = true;
        let mut way = vec![at.translation];
        way.extend(
            walk(&land, at.translation.xz(), door)
                .into_iter()
                .skip(1),
        );
        commands
            .entity(entity)
            .insert(Trip::journey(way, clock.t, &motion));
    }
    let Some(chosen) = staged.0 else {
        return;
    };
    if holograms.iter().any(|(_, hologram, _)| {
        !hologram.back && hologram.profile == chosen
    }) {
        return;
    }
    // Only a profile that lives in the Hall comes out of it.
    let Some((profile, _)) = profiles.iter().find(|(_, profile)| {
        profile.0.id == chosen
            && profile.0.arrival == Arrival::Housed
            && profile.0.left.is_none()
    }) else {
        return;
    };
    let way = walk(&land, door, stage_at(&land));
    let Some(&start) = way.first() else {
        return;
    };
    let robot = keeper::spawn_agent(
        &mut commands,
        &kit,
        &mut materials,
        Who::agent(chosen.0 as u32 * 5 + 1),
        Transform::from_translation(start),
        None,
    );
    commands.entity(robot).insert((
        Hologram {
            profile: chosen,
            back: false,
        },
        Unlit,
        Trip::journey(way, clock.t, &motion),
    ));
    let boxed = commands
        .spawn((
            hit_box(
                Thing::Profile(profile),
                pick.robot_box,
                Vec3::Y * pick.robot_box.y * 0.5,
                &mut meshes,
            ),
            Named,
            ChildOf(robot),
        ))
        .id();
    pick::watch(&mut commands, boxed);
}

/// Draws every part of a new hologram in the glow, once its parts
/// are there.
pub(super) fn light(
    mut commands: Commands,
    glow: Res<Glow>,
    unlit: Query<Entity, (With<Hologram>, With<Unlit>)>,
    children: Query<&Children>,
    mut parts: Query<&mut MeshMaterial3d<StandardMaterial>>,
) {
    for hologram in &unlit {
        let mut lit = false;
        for part in children.iter_descendants(hologram) {
            if let Ok(mut material) = parts.get_mut(part) {
                if material.0 != glow.0 {
                    material.0 = glow.0.clone();
                }
                lit = true;
            }
        }
        if lit {
            commands.entity(hologram).remove::<Unlit>();
        }
    }
}

/// Takes down a hologram that has gone back into the Hall.
pub(super) fn leave(
    mut commands: Commands,
    clock: Res<Clock>,
    holograms: Query<(Entity, &Hologram, &Trip)>,
) {
    for (entity, hologram, trip) in &holograms {
        if hologram.back && trip.has_arrived(clock.t) {
            commands.entity(entity).despawn();
        }
    }
}
