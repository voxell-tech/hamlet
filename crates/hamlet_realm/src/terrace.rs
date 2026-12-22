//! The terrace's own buildings: the Hall, where the profiles live,
//! with the stage before it, and the Lighthouse, where the Hand
//! works, in the cove cut into the terrace's seaward side, its ramp
//! leading up to the terrace. The library and the Hearth stand beside
//! the Hall, and newcomers wait on the pier.

mod hall;
mod lighthouse;
mod newcomers;
mod stage;
#[cfg(test)]
mod tests;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use hamlet_core::client::realm::{
    Busy, Faulted, HandId, Identity, Left,
};
pub use hamlet_society::pick::Staged;
use hamlet_society::pick::{Following, GlideToTerrace, Thing};

pub(crate) use self::lighthouse::{LANDING, PLINTH, Spiral};
use crate::generator::land::Land;
use crate::generator::society::{Claim, Ground, Society};
use crate::harbor::{Harbor, overland};
use crate::keeper::{self, Keeper, KeeperState, Kit, Who};
use crate::library::Raising;
use crate::palette::Palette;
use crate::pick::{self, Footprint, Named, glide_to, hit_box};
use crate::{Clock, RealmSystems, Sky, Stock};

pub(crate) fn plugin(app: &mut App) {
    app.init_resource::<Staged>()
        .add_observer(
            |_: On<GlideToTerrace>, mut commands: Commands| {
                commands.queue(glide_to_terrace);
            },
        )
        .add_systems(Startup, (glass, stage::prepare))
        .add_systems(
            Update,
            (
                raise,
                newcomers::wait,
                newcomers::arrive,
                stage::call,
                stage::light,
                stage::leave,
                shine,
                tend,
            )
                .chain()
                .after(Raising)
                .in_set(RealmSystems::Act),
        );
}

/// Where each thing stands on the terrace, in its frame, whose +Z
/// is the way out to sea: the Hall at the back, the stage before
/// it, and the library and the first Hearth to either side.
const HALL: Vec2 = Vec2::new(0.0, -12.0);
const STAGE: Vec2 = Vec2::new(0.0, -3.0);
pub(crate) const LIBRARY: Vec2 = Vec2::new(-14.0, -4.0);
pub(crate) const HEARTH: Vec2 = Vec2::new(14.0, 4.0);

/// The way past the stage, on its side toward the bridge, that one
/// walking from the pier to the Hall takes.
const PAST_STAGE: Vec2 = Vec2::new(-6.0, -3.0);

/// The place before the Hall's door.
pub(crate) fn door(land: &Land) -> Vec2 {
    land.terrace().place(HALL + hall::DOOR)
}

/// The middle of the stage.
fn stage_at(land: &Land) -> Vec2 {
    land.terrace().place(STAGE)
}

/// The way on foot from the pier, up the ramp about the Lighthouse,
/// off its landing and past the stage to the Hall's door.
pub(crate) fn to_hall(land: &Land, harbor: &Harbor) -> Vec<Vec3> {
    let terrace = land.terrace();
    let mut way = harbor.way_up(land);
    let stops =
        [harbor.landing(), terrace.place(PAST_STAGE), door(land)];
    for pair in stops.windows(2) {
        let leg = overland(land, pair[0], pair[1]);
        let skip = usize::from(!way.is_empty());
        way.extend(leg.into_iter().skip(skip));
    }
    way
}

/// The Lighthouse, where the Hand works.
#[derive(Component, Clone, Copy, Debug)]
pub struct Lighthouse;

/// The Hall, where the profiles live.
#[derive(Component, Clone, Copy, Debug)]
pub struct Hall;

/// The Hand's robot, on the Lighthouse's gallery.
#[derive(Component)]
struct HandRobot;

/// The light in the Lighthouse's lantern room, which burns while the
/// Hand works.
#[derive(Component)]
struct Lamp;

/// The beams of the lamp, which turn while it burns.
#[derive(Component)]
struct Beams;

/// The glass of the terrace's buildings, each made once.
#[derive(Resource, Clone)]
pub(crate) struct Glass {
    /// The Hall's windows, and the harbor's lanterns, which glow
    /// after dark.
    pub(crate) windows: Handle<StandardMaterial>,
    /// The Lighthouse's windows and lantern room.
    lamp: Handle<StandardMaterial>,
    /// The beams, seen only while the lamp burns.
    beams: Handle<StandardMaterial>,
    /// The ring of light in the stage.
    ring: Handle<StandardMaterial>,
}

fn glass(
    mut commands: Commands,
    pal: Res<Palette>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let glowing = StandardMaterial {
        base_color: pal.glass_lit,
        ..default()
    };
    let rune = pal.rune;
    commands.insert_resource(Glass {
        windows: materials.add(glowing.clone()),
        lamp: materials.add(glowing),
        beams: materials.add(StandardMaterial {
            base_color: pal.glass_lit.with_alpha(0.0),
            unlit: true,
            alpha_mode: AlphaMode::Add,
            cull_mode: None,
            ..default()
        }),
        ring: materials.add(StandardMaterial {
            base_color: Color::linear_rgb(rune.x, rune.y, rune.z),
            emissive: LinearRgba::rgb(rune.x, rune.y, rune.z) * 3.0,
            unlit: true,
            ..default()
        }),
    });
}

/// Builds the Lighthouse, the Hall and the stage once the land is
/// laid, and claims the terrace's ground.
fn raise(
    mut commands: Commands,
    land: Res<Land>,
    pal: Res<Palette>,
    stock: Res<Stock>,
    glass: Res<Glass>,
    kit: Option<Res<Kit>>,
    mut society: ResMut<Society>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    raised: Query<(), With<Lighthouse>>,
) {
    if !raised.is_empty() {
        return;
    }
    let terrace = *land.terrace();
    society.claims.push(Claim {
        place: Ground::Terrace,
        at: terrace.at,
        radius: terrace.radius + terrace.slope,
    });
    let on_top = |local: Vec2| {
        let at = terrace.place(local);
        Vec3::new(at.x, terrace.y, at.y)
    };
    let facing = |way: Vec2| Quat::from_rotation_y(terrace.turn(way));

    // The Lighthouse in the harbor, which the harbor moves should the
    // coast move.
    // Its signpost points the way to the Hall and to the library.
    let spiral = Harbor::spiral(&land);
    let place = Harbor::of(&land).lighthouse(&land);
    let sign = place.transform_point(lighthouse::sign(&spiral)).xz();
    let ways = [door(&land), terrace.place(LIBRARY)].map(|to| {
        let way =
            place.rotation.inverse() * (to - sign).extend(0.0).xzy();
        way.xz()
    });
    let (walls, glazing) = lighthouse::build(&pal, &spiral, ways);
    let lamp = lighthouse::lamp(&spiral);
    let tower = commands
        .spawn((
            Lighthouse,
            Mesh3d(meshes.add(walls)),
            MeshMaterial3d(stock.matte.clone()),
            Harbor::of(&land).lighthouse(&land),
            Visibility::Inherited,
            children![(
                Mesh3d(meshes.add(glazing)),
                MeshMaterial3d(glass.lamp.clone()),
                NotShadowCaster,
            )],
        ))
        .id();
    commands.spawn((
        Lamp,
        PointLight {
            color: pal.glass_lit,
            intensity: 0.0,
            range: LAMP_REACH,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(0.0, lamp, 0.0),
        ChildOf(tower),
    ));
    commands.spawn((
        Beams,
        Mesh3d(meshes.add(lighthouse::beams())),
        MeshMaterial3d(glass.beams.clone()),
        Transform::from_xyz(0.0, lamp, 0.0),
        NotShadowCaster,
        ChildOf(tower),
    ));
    // The Hand's robot on the gallery, looking out to sea.
    if let Some(kit) = kit {
        let robot = keeper::spawn_agent(
            &mut commands,
            &kit,
            &mut materials,
            Who::hand(),
            Transform::from_translation(lighthouse::lookout(&spiral)),
            None,
        );
        commands.entity(robot).insert((HandRobot, ChildOf(tower)));
    }
    let (wide, tall) =
        (lighthouse::REACH, lighthouse::height(&spiral) + 1.0);
    let boxed = commands
        .spawn((
            hit_box(
                Thing::Hand,
                Vec3::new(wide * 2.0, tall, wide * 2.0),
                Vec3::Y * tall * 0.5,
                &mut meshes,
            ),
            ChildOf(tower),
        ))
        .id();
    // Its name is shown over it, and its ring lies just outside its
    // plinth.
    commands.entity(boxed).insert((
        Named,
        Footprint {
            radius: lighthouse::REACH + 1.0,
            height: tall,
            lift: tall * 0.5,
        },
    ));
    pick::watch(&mut commands, boxed);

    // The Hall, its door toward the stage and the sea.
    let (walls, glazing) = hall::build(&pal);
    let building = commands
        .spawn((
            Hall,
            Mesh3d(meshes.add(walls)),
            MeshMaterial3d(stock.matte.clone()),
            Transform::from_translation(on_top(HALL))
                .with_rotation(facing(Vec2::Y)),
            Visibility::Inherited,
            children![(
                Mesh3d(meshes.add(glazing)),
                MeshMaterial3d(glass.windows.clone()),
                NotShadowCaster,
            )],
        ))
        .id();
    let size = Vec3::new(
        hall::HALF.x * 2.0 + 1.0,
        hall::RIDGE,
        hall::HALF.y * 2.0 + 3.0,
    );
    let boxed = commands
        .spawn((
            hit_box(
                Thing::Hall,
                size,
                Vec3::Y * size.y * 0.5,
                &mut meshes,
            ),
            ChildOf(building),
        ))
        .id();
    commands.entity(boxed).insert((
        Named,
        Footprint {
            radius: hall::HALF.length() + 1.0,
            height: size.y,
            lift: size.y * 0.5,
        },
    ));
    pick::watch(&mut commands, boxed);

    // The stage.
    let (dais, ring) = stage::dais(&pal);
    commands.spawn((
        Mesh3d(meshes.add(dais)),
        MeshMaterial3d(stock.matte.clone()),
        Transform::from_translation(on_top(STAGE)),
        Visibility::Inherited,
        children![(
            Mesh3d(meshes.add(ring)),
            MeshMaterial3d(glass.ring.clone()),
            NotShadowCaster,
        )],
    ));
}

/// Glides the camera to the terrace, and releases any thing it was
/// following.
pub fn glide_to_terrace(world: &mut World) {
    let at = world.resource::<Land>().terrace().at;
    world.resource_mut::<Following>().0 = None;
    glide_to(world, at);
}

/// The reach of the lamp's light, and its brightness at its fullest.
const LAMP_REACH: f32 = 90.0;
const LAMP_LUMENS: f32 = 6_000_000.0;

/// Seconds the light takes to come up or go down.
const EASE: f32 = 1.2;

/// How bright the Lighthouse's glass is at rest by day, and the gains
/// after dark and while the Hand works.
const TOWER: (f32, f32, f32) = (3.0, 12.0, 14.0);

/// The brightness of a glowing window by day and the gain after
/// dark.
const WINDOWS: (f32, f32) = (1.2, 16.0);

/// The beams' opacity at their brightest, and their turns a second.
const BEAMS: (f32, f32) = (0.22, 0.12);

/// Sets the Hand's robot to what the Hand is at.
fn tend(
    hand: Option<Res<HandId>>,
    agents: Query<
        (&Identity, Has<Busy>, Has<Faulted>),
        Without<Left>,
    >,
    mut robots: Query<&mut Keeper, With<HandRobot>>,
) {
    let Some(hand) = hand else {
        return;
    };
    let state = match agents.iter().find(|(id, ..)| id.0 == hand.0) {
        Some((_, _, true)) => KeeperState::Fault,
        Some((_, true, _)) => KeeperState::Working,
        _ => KeeperState::Rest,
    };
    for mut robot in &mut robots {
        if robot.state != state {
            robot.state = state;
        }
    }
}

/// Burns the lamp and turns its beams while the Hand works, and
/// lights the Hall's windows after dark.
fn shine(
    time: Res<Time>,
    clock: Res<Clock>,
    sky: Res<Sky>,
    pal: Res<Palette>,
    glass: Res<Glass>,
    hand: Option<Res<HandId>>,
    agents: Query<(&Identity, Has<Busy>), Without<Left>>,
    mut lamps: Query<&mut PointLight, With<Lamp>>,
    mut beams: Query<&mut Transform, With<Beams>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut redraw: MessageWriter<RequestRedraw>,
    mut level: Local<f32>,
) {
    let busy = hand.is_some_and(|hand| {
        agents.iter().any(|(id, busy)| busy && id.0 == hand.0)
    });
    let target = if busy { 1.0 } else { 0.0 };
    let step = time.delta_secs() / EASE;
    *level += (target - *level).clamp(-step, step);
    // A flame wavers a little.
    let burn = *level * (0.93 + 0.07 * (clock.t * 5.0).sin());
    for mut lamp in &mut lamps {
        let lumens = LAMP_LUMENS * burn;
        if lamp.intensity != lumens {
            lamp.intensity = lumens;
        }
    }
    let (opacity, pace) = BEAMS;
    if *level > 0.0 {
        let turn = Quat::from_rotation_y(
            clock.t * pace * std::f32::consts::TAU,
        );
        for mut beam in &mut beams {
            beam.rotation = turn;
        }
    }
    let beam = pal.glass_lit.with_alpha(opacity * *level);
    let differs = materials
        .get(&glass.beams)
        .is_some_and(|glass| glass.base_color != beam);
    if differs
        && let Some(mut glass) = materials.get_mut(&glass.beams)
    {
        glass.base_color = beam;
    }
    let glow = pal.glass_lit.to_linear();
    let (rest, dark, full) = TOWER;
    let (day, night) = WINDOWS;
    for (handle, gain) in [
        (&glass.lamp, rest + dark * sky.look.candle + full * burn),
        (&glass.windows, day + night * sky.look.candle),
    ] {
        let to = glow * gain;
        // Read first, so that the glass is not marked changed every
        // frame it is at rest.
        let differs = materials
            .get(handle)
            .is_some_and(|glass| glass.emissive != to);
        if differs && let Some(mut glass) = materials.get_mut(handle)
        {
            glass.emissive = to;
        }
    }
    if *level > 0.0 || busy {
        redraw.write(RequestRedraw);
    }
}
