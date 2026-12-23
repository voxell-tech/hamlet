//! Robots playing their motions in small sets on level ground
//! (docs/robots.md). The sets are in `sets.rs`.
//!
//! In a window, N to step through: `cargo run --example robot_sheet`
//! Stills: `cargo run --example robot_sheet -- --out <dir>`
//! Of one set: the same with `--set <name>`

#[path = "../common/note.rs"]
mod note;
#[path = "../common/offscreen.rs"]
mod offscreen;

mod sets;
mod show;

use std::path::PathBuf;

use bevy::prelude::*;
use bevy::window::WindowResolution;
use bevy::winit::WinitSettings;
use hamlet_realm::{
    Clock, RealmSystems, WorldCamera, WorldSystems, scene,
};

use self::note::note;
use self::offscreen::Target;
use self::show::{Sets, Show, aim, cast, direct};

const SIZE: UVec2 = UVec2::new(1360, 860);

#[derive(Component)]
struct Hud;

fn main() {
    let mut sets = sets::all();
    if let Some(only) = offscreen::word("--set") {
        sets.retain(|set| set.name == only);
        assert!(!sets.is_empty(), "no set is named {only}");
    }
    let mut app = App::new();
    match offscreen::word("--out").map(PathBuf::from) {
        Some(dir) => {
            std::fs::create_dir_all(&dir).expect("output folder");
            app.add_plugins((
                offscreen::plugins(SIZE),
                scene::plugin,
            ));
            Target::insert(&mut app, SIZE, 1.0);
            app.insert_resource(Stills::of(&sets, dir))
                .add_systems(PostStartup, draw_offscreen)
                .add_systems(
                    Update,
                    shoot.in_set(RealmSystems::Steer).before(cast),
                );
        }
        None => {
            app.add_plugins((
                DefaultPlugins.set(WindowPlugin {
                    primary_window: Some(Window {
                        title: "hamlet: robots".into(),
                        resolution: WindowResolution::new(
                            SIZE.x, SIZE.y,
                        ),
                        ..default()
                    }),
                    ..default()
                }),
                scene::plugin,
            ))
            .insert_resource(WinitSettings::continuous())
            .add_systems(Startup, spawn_hud)
            .add_systems(
                Update,
                (keys.in_set(RealmSystems::Steer).before(cast), hud),
            );
        }
    }
    app.insert_resource(Sets(sets))
        .insert_resource(Show {
            set: 0,
            fresh: true,
        })
        .add_systems(Startup, spawn_ground)
        .add_systems(
            Update,
            (
                (cast, direct).chain().in_set(RealmSystems::Steer),
                aim.after(WorldSystems),
            ),
        )
        .run();
}

fn spawn_ground(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    commands.spawn((
        Mesh3d(
            meshes.add(Plane3d::default().mesh().size(400.0, 400.0)),
        ),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.36, 0.43, 0.22),
            perceptual_roughness: 1.0,
            reflectance: 0.1,
            ..default()
        })),
    ));
}

fn spawn_hud(mut commands: Commands) {
    commands.spawn((Hud, note("", false)));
}

fn hud(
    show: Res<Show>,
    sets: Res<Sets>,
    mut hud: Single<&mut Text, With<Hud>>,
) {
    let line = format!(
        "{}   [N] next set   [R] again   [P] pause   [Esc] quit",
        sets.0[show.set].name
    );
    if hud.0 != line {
        hud.0 = line;
    }
}

fn keys(
    input: Res<ButtonInput<KeyCode>>,
    sets: Res<Sets>,
    mut show: ResMut<Show>,
    mut clock: ResMut<Clock>,
    mut exit: MessageWriter<AppExit>,
) {
    let next = input.just_pressed(KeyCode::KeyN);
    if next {
        show.set = (show.set + 1) % sets.0.len();
    }
    if next || input.just_pressed(KeyCode::KeyR) {
        show.fresh = true;
        clock.t = 0.0;
    }
    if input.just_pressed(KeyCode::KeyP) {
        clock.frozen = !clock.frozen;
    }
    if input.just_pressed(KeyCode::Escape) {
        exit.write(AppExit::Success);
    }
}

/// The stills to save: each set at each of its moments.
#[derive(Resource)]
struct Stills {
    dir: PathBuf,
    /// The set, its name and moment, and the moment's number.
    shots: Vec<(usize, &'static str, f32, usize)>,
    at: usize,
    frame: u32,
}

impl Stills {
    fn of(sets: &[sets::Set], dir: PathBuf) -> Self {
        let shots = sets
            .iter()
            .enumerate()
            .flat_map(|(at, set)| {
                set.moments.iter().enumerate().map(
                    move |(n, moment)| (at, set.name, *moment, n),
                )
            })
            .collect();
        Self {
            dir,
            shots,
            at: 0,
            frame: 0,
        }
    }
}

/// The frames before the first still, for the scene to settle, and
/// before each later one.
const FIRST: u32 = 90;
const LATER: u32 = 14;

/// Steps through the stills with the clock held, saves each, then
/// exits.
fn shoot(
    mut commands: Commands,
    mut stills: ResMut<Stills>,
    mut show: ResMut<Show>,
    mut clock: ResMut<Clock>,
    target: Res<Target>,
    mut exit: MessageWriter<AppExit>,
) {
    let Some(&(set, name, moment, n)) = stills.shots.get(stills.at)
    else {
        // Leave time for the last file to be written.
        stills.frame += 1;
        if stills.frame > 40 {
            exit.write(AppExit::Success);
        }
        return;
    };
    if stills.frame == 0 {
        clock.frozen = true;
        clock.t = moment;
        *show = Show { set, fresh: true };
    }
    stills.frame += 1;
    let settle = if stills.at == 0 { FIRST } else { LATER };
    if stills.frame == settle {
        let path = stills.dir.join(format!("{name}-{n}.png"));
        target.shoot(&mut commands, path);
        stills.at += 1;
        stills.frame = 0;
    }
}

fn draw_offscreen(
    mut commands: Commands,
    target: Res<Target>,
    camera: Single<Entity, With<WorldCamera>>,
) {
    commands
        .entity(*camera)
        .insert((target.drawn(), IsDefaultUiCamera));
}
