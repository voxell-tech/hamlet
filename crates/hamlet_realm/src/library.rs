//! The library in the world: a buttressed hall of stone with a stair
//! turret, on the terrace beside the Hall. It stands for the skills
//! every agent shares.

mod build;
mod librarian;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::window::RequestRedraw;
use hamlet_society::pick::Thing;

pub use self::librarian::Librarian;
use self::librarian::{ATTENDS, LOOK, STANDS, sage};
use crate::chief::mascot::{self, Rig};
use crate::generator::land::Land;
use crate::generator::society::{Claim, Ground, Society};
use crate::lantern::NightLight;
use crate::palette::Palette;
use crate::pick::{self, Footprint, Named, hit_box};
use crate::terrace::LIBRARY;
use crate::{Clock, RealmSystems, Sky, Stock};

pub(crate) fn plugin(app: &mut App) {
    app.add_observer(librarian::called).add_systems(
        Update,
        (
            raise.in_set(Raising),
            librarian::tend.before(mascot::stand),
            shine,
        )
            .in_set(RealmSystems::Act),
    );
}

/// The systems that stand the library on its ground, before any town
/// is founded.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct Raising;

/// The radius of the ground the library stands on.
pub(crate) const GROUNDS: f32 = 5.0;

/// Reach of the library from its middle and its height, for the box
/// it is picked by, the ring about it and the name over it.
const SIZE: (f32, f32) = (3.9, 7.1);

/// The library.
#[derive(Component, Clone, Copy, Debug)]
pub struct Library;

/// Stands the library on its spot on the terrace.
fn raise(
    mut commands: Commands,
    land: Res<Land>,
    pal: Res<Palette>,
    stock: Res<Stock>,
    mut society: ResMut<Society>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    libraries: Query<(), With<Library>>,
) {
    if !libraries.is_empty() {
        return;
    }
    let terrace = land.terrace();
    let at = terrace.place(LIBRARY);
    society.claims.push(Claim {
        place: Ground::Library,
        at,
        radius: GROUNDS,
    });
    // The door faces the terrace's middle.
    let toward = (terrace.at - at).normalize_or(Vec2::Y);
    let (walls, glass) = build::build(&pal);
    let glow = pal.glass_lit.to_linear();
    let lit = materials.add(StandardMaterial {
        base_color: pal.glass_lit,
        emissive: glow * 2.5,
        ..default()
    });
    let rune = Color::linear_rgb(pal.rune.x, pal.rune.y, pal.rune.z);
    let library = commands
        .spawn((
            Library,
            Windows {
                glass: lit.clone(),
                glow,
            },
            Mesh3d(meshes.add(walls)),
            MeshMaterial3d(stock.matte.clone()),
            Transform::from_translation(land.on_ground(at))
                .with_rotation(Quat::from_rotation_y(
                    toward.x.atan2(toward.y),
                )),
            Visibility::Inherited,
            children![(
                Mesh3d(meshes.add(glass)),
                MeshMaterial3d(lit),
                NotShadowCaster,
            )],
        ))
        .id();
    // A light over the dome that flares when the librarian is
    // called on, by day or by night.
    commands.spawn((
        Beacon,
        PointLight {
            color: rune,
            intensity: 0.0,
            range: BEACON_REACH,
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::from_xyz(0.0, build::RIDGE + 1.2, 0.0),
        ChildOf(library),
    ));
    // The lanterns by the door, lit after dark.
    let warm = pal.glass_lit;
    let front = build::HALF.y + 0.2;
    for (at, lumens) in [
        (Vec3::new(0.85, 1.85, front), LAMP),
        (Vec3::new(-0.85, 1.85, front), LAMP),
    ] {
        commands.spawn((
            NightLight(lumens),
            PointLight {
                color: warm,
                intensity: 0.0,
                range: LAMP_REACH,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(at),
            ChildOf(library),
        ));
    }
    let (wide, tall) = SIZE;
    let boxed = commands
        .spawn((
            // The steps reach out before the door, and the turret
            // stands out behind.
            hit_box(
                Thing::Library,
                Vec3::new(
                    build::HALF.x * 2.0 + 1.6,
                    tall,
                    build::HALF.y * 2.0 + 2.0,
                ),
                Vec3::new(0.0, tall * 0.5, 0.2),
                &mut meshes,
            ),
            ChildOf(library),
        ))
        .id();
    // Its name is shown over it, and its ring is as wide as it is.
    commands.entity(boxed).insert((
        Named,
        Footprint {
            radius: wide,
            height: tall,
            lift: tall * 0.5,
        },
    ));
    pick::watch(&mut commands, boxed);

    // The librarian, on the porch before its doors.
    let light = pal.wicks[LOOK.light as usize % pal.wicks.len()];
    let flame = materials.add(StandardMaterial {
        base_color: Color::linear_rgb(light.x, light.y, light.z),
        unlit: true,
        fog_enabled: false,
        ..default()
    });
    let keeper = commands
        .spawn((
            Transform::from_translation(STANDS),
            Visibility::Inherited,
            ChildOf(library),
        ))
        .id();
    let wick = stock.wick.clone();
    let rig = Rig::spawn(
        &mut commands,
        keeper,
        &stock.matte,
        (wick, flame),
    );
    let dressed = mascot::parts(&pal, LOOK)
        .each()
        .map(|meshing| meshes.add(meshing.build()));
    for (entity, which) in rig.dressed() {
        commands
            .entity(entity)
            .insert(Mesh3d(dressed[which].clone()));
    }
    let (head, staff, (stone, tip)) = sage(&pal);
    for (mesh, on) in [(head, rig.head), (staff, rig.figure)] {
        commands.spawn((
            Mesh3d(meshes.add(mesh.build())),
            MeshMaterial3d(stock.matte.clone()),
            ChildOf(on),
        ));
    }
    // The stone in the staff glows and lights what is near it.
    let (burn, lumens, reach) = STONE;
    let shine = Color::linear_rgb(light.x, light.y, light.z);
    commands.spawn((
        Mesh3d(meshes.add(stone.build())),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: shine,
            emissive: LinearRgba::from_vec3(light * burn),
            ..default()
        })),
        NotShadowCaster,
        ChildOf(rig.figure),
        children![(
            PointLight {
                color: shine,
                intensity: lumens,
                range: reach,
                shadow_maps_enabled: false,
                ..default()
            },
            Transform::from_translation(tip),
        )],
    ));
    commands
        .entity(keeper)
        .insert((Librarian { called: None }, rig));
}

/// The light of one of its lamps after dark, and how far it
/// reaches.
const LAMP: f32 = 90_000.0;
const LAMP_REACH: f32 = 11.0;

/// The glass of the library's windows, and its light at rest.
#[derive(Component, Clone, Debug)]
struct Windows {
    glass: Handle<StandardMaterial>,
    glow: LinearRgba,
}

/// The light over the dome that flares when the librarian is
/// called on.
#[derive(Component)]
struct Beacon;

/// The beacon's light at its brightest and how far it reaches, and
/// how many times brighter the windows burn with it.
const BEACON: f32 = 900_000.0;
const BEACON_REACH: f32 = 26.0;
const FLASH: f32 = 9.0;

/// Brightness of the windows' glass and of the lamps by day, and the
/// gain after dark.
const GLASS: (f32, f32) = (1.2, 16.0);

/// Brightness of the stone in the librarian's staff, the light it
/// throws and its reach.
const STONE: (f32, f32, f32) = (14.0, 30_000.0, 4.5);

/// Brightness of the library `since` seconds after a call: up at
/// once, wavering while the librarian attends, and down again.
fn flare(since: f32) -> f32 {
    if !(0.0..ATTENDS).contains(&since) {
        return 0.0;
    }
    let up = (since / 0.25).min(1.0);
    let down = ((ATTENDS - since) / 1.8).min(1.0);
    up * down * (0.82 + 0.18 * (since * 9.0).sin())
}

/// Burns the beacon and the windows while the librarian is called
/// on.
fn shine(
    clock: Res<Clock>,
    sky: Res<Sky>,
    librarians: Query<&Librarian>,
    windows: Query<&Windows>,
    mut beacons: Query<&mut PointLight, With<Beacon>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let level = librarians
        .iter()
        .filter_map(|librarian| librarian.called)
        .map(|at| flare(clock.t - at))
        .fold(0.0, f32::max);
    for mut beacon in &mut beacons {
        let lumens = BEACON * level;
        if beacon.intensity != lumens {
            beacon.intensity = lumens;
        }
    }
    for window in &windows {
        // Dim by day, glowing after dark, and brighter still
        // while the librarian is called on.
        let (day, night) = GLASS;
        let to = window.glow
            * (day + night * sky.look.candle + FLASH * level);
        // Read first, so that the glass is not marked changed
        // every frame it is at rest.
        let differs = materials
            .get(&window.glass)
            .is_some_and(|glass| glass.emissive != to);
        if differs
            && let Some(mut glass) = materials.get_mut(&window.glass)
        {
            glass.emissive = to;
        }
    }
    if level > 0.0 {
        redraw.write(RequestRedraw);
    }
}

/// The spot of one who comes to the library, from its middle: at the
/// foot of the steps, to the side the librarian is not on.
pub(crate) const VISITOR: Vec3 = Vec3::new(-1.0, 0.0, 4.0);
