//! The set on show: its cast, their scripts and the camera on them.

use bevy::prelude::*;
use hamlet_realm::keeper::{
    Act, Keeper, Kit, Motion, Trip, spawn_agent,
};
use hamlet_realm::sky::SkySettings;
use hamlet_realm::{Clock, Hour, Stage, WorldCamera};

use crate::sets;

#[derive(Resource)]
pub struct Sets(pub Vec<sets::Set>);

/// The set on show.
#[derive(Resource)]
pub struct Show {
    pub set: usize,
    /// Its cast has yet to be spawned.
    pub fresh: bool,
}

/// The motions a robot has yet to play, each with its clock time.
#[derive(Component)]
pub struct Script {
    lines: Vec<(f32, Act)>,
    next: usize,
}

/// Swaps the cast when the set changes.
pub fn cast(
    mut commands: Commands,
    mut show: ResMut<Show>,
    sets: Res<Sets>,
    mut kit: ResMut<Kit>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    motion: Res<Motion>,
    sky: Res<SkySettings>,
    mut hour: ResMut<Hour>,
    mut stage: ResMut<Stage>,
    robots: Query<Entity, With<Script>>,
) {
    if !show.fresh {
        return;
    }
    show.fresh = false;
    for robot in &robots {
        commands.entity(robot).despawn();
    }
    let set = &sets.0[show.set];
    hour.0 = Some(sky.held(set.night));
    stage.night = set.night;
    kit.lamps_cast_light = true;
    let ground = |at: Vec2| Vec3::new(at.x, 0.0, at.y);
    for actor in &set.cast {
        let at = Transform::from_translation(ground(actor.at))
            .with_rotation(Quat::from_rotation_y(actor.yaw));
        let robot = spawn_agent(
            &mut commands,
            &kit,
            &mut materials,
            actor.who,
            at,
            actor.born,
        );
        commands.entity(robot).insert(Script {
            lines: actor.script.clone(),
            next: 0,
        });
        if let Some((way, depart)) = &actor.trip {
            let way = std::iter::once(actor.at)
                .chain(way.iter().copied())
                .map(ground)
                .collect::<Vec<_>>();
            let mut trip = Trip::new(way, *depart, &motion);
            if let Some(haste) = actor.haste {
                trip.speed = haste;
            }
            commands.entity(robot).insert(trip);
        }
    }
}

/// Plays each robot's script up to the present.
pub fn direct(
    clock: Res<Clock>,
    mut robots: Query<(&mut Keeper, &mut Script)>,
) {
    for (mut keeper, mut script) in &mut robots {
        while let Some(&(at, act)) = script.lines.get(script.next)
            && at <= clock.t
        {
            keeper.play(act, at);
            script.next += 1;
        }
    }
}

/// Points the camera at the set on show.
pub fn aim(
    show: Res<Show>,
    sets: Res<Sets>,
    camera: Single<
        (&mut Transform, &mut DistanceFog),
        With<WorldCamera>,
    >,
) {
    let set = &sets.0[show.set];
    let pitch = set.pitch.to_radians();
    let back = Vec3::new(
        set.orbit.sin() * pitch.cos(),
        pitch.sin(),
        set.orbit.cos() * pitch.cos(),
    );
    let (mut at, mut fog) = camera.into_inner();
    *at = Transform::from_translation(set.focus + set.dist * back)
        .looking_at(set.focus, Vec3::Y);
    fog.falloff = FogFalloff::Linear {
        start: set.dist * 1.15,
        end: set.dist * 1.15 + 62.0,
    };
}
