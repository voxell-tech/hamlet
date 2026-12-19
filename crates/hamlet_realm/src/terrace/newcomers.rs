//! The profiles that are not let into the Hall yet, each a small
//! figure standing on the pier until it is let in, when it walks up
//! the stair to the Lighthouse and on into the Hall.

use bevy::prelude::*;
use hamlet_core::client::realm::Profile;
use hamlet_core::protocol::client::Arrival;
use hamlet_society::pick::Thing;

use super::to_hall;
use crate::Clock;
use crate::generator::land::Land;
use crate::harbor::Harbor;
use crate::keeper::{self, Kit, Motion, Trip, Who};
use crate::pick::{self, Named, PickSettings, hit_box};

/// The figure of a profile waiting on the pier.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Newcomer(pub(super) Entity);

/// The figure of a profile that was let in, walking to the Hall.
#[derive(Component, Clone, Copy, Debug)]
pub(super) struct Homebound;

/// Stands a figure on the pier for each profile that waits, in the
/// order of their ids, sends the figure of one that is let in to the
/// Hall and despawns the figure of one that has left.
pub(super) fn wait(
    mut commands: Commands,
    clock: Res<Clock>,
    motion: Res<Motion>,
    harbor: Option<Res<Harbor>>,
    land: Res<Land>,
    kit: Res<Kit>,
    pick: Res<PickSettings>,
    profiles: Query<(Entity, &Profile)>,
    mut figures: Query<(Entity, &Newcomer, &mut Transform)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let Some(harbor) = harbor else {
        return;
    };
    let mut waiting = profiles
        .iter()
        .filter(|(_, profile)| {
            matches!(
                profile.0.arrival,
                Arrival::Waiting | Arrival::Turned
            ) && profile.0.left.is_none()
        })
        .map(|(entity, profile)| (profile.0.id.0, entity))
        .collect::<Vec<_>>();
    waiting.sort();
    for (entity, figure, at) in &figures {
        if waiting.iter().any(|(_, profile)| *profile == figure.0) {
            continue;
        }
        let let_in =
            profiles.get(figure.0).is_ok_and(|(_, profile)| {
                profile.0.left.is_none()
                    && profile.0.arrival == Arrival::Housed
            });
        if !let_in {
            commands.entity(entity).despawn();
            continue;
        }
        // From where it stands along the pier to the stair, then up
        // to the Hall.
        let mut way = vec![at.translation];
        way.extend(to_hall(&land, &harbor));
        commands.entity(entity).remove::<Newcomer>().insert((
            Homebound,
            Trip::journey(way, clock.t, &motion),
        ));
    }
    let deck = land.set.land.water_y + Harbor::DECK;
    for (slot, (number, profile)) in waiting.into_iter().enumerate() {
        let at = harbor.queue(slot);
        // Facing the land, as one waits to be let in.
        let facing = harbor.seaward()
            + std::f32::consts::PI
            + 0.25 * (slot as f32 % 3.0 - 1.0);
        let stands = Transform::from_xyz(at.x, deck, at.y)
            .with_rotation(Quat::from_rotation_y(facing));
        if let Some((_, _, mut transform)) = figures
            .iter_mut()
            .find(|(_, figure, _)| figure.0 == profile)
        {
            transform.set_if_neq(stands);
            continue;
        }
        let robot = keeper::spawn_agent(
            &mut commands,
            &kit,
            &mut materials,
            Who::agent(number as u32 * 5 + 1),
            stands,
            None,
        );
        commands.entity(robot).insert(Newcomer(profile));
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
}

/// Despawns the figure of a profile that has reached the Hall.
pub(super) fn arrive(
    mut commands: Commands,
    clock: Res<Clock>,
    walkers: Query<(Entity, &Trip), With<Homebound>>,
) {
    for (entity, trip) in &walkers {
        if trip.has_arrived(clock.t) {
            commands.entity(entity).despawn();
        }
    }
}
