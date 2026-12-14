//! The endless world from far-apart places, with no window
//! (docs/islands.md): many towns, the land a long way from any
//! of them, and a town picked up and set down somewhere else.
//!
//! Stills: `cargo run --release --example far_lands -- --out <dir>`
//! Timing: `cargo run --release --example far_lands -- --bench`

#![expect(
    clippy::print_stdout,
    reason = "it prints its usage and its measurements"
)]

#[path = "../common/offscreen.rs"]
mod offscreen;

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::audio::AudioPlugin;
use bevy::prelude::*;
use bevy::time::TimeUpdateStrategy;
use hamlet_client::realm::{Busy, HandId, Identity, Profile};
use hamlet_protocol::client as protocol;
use hamlet_realm::generator::land::Land;
use hamlet_realm::generator::society::{Ground, Society, TownId};
use hamlet_realm::generator::{GeneratorView, Loading, Tally};
use hamlet_realm::harbor::Harbor;
use hamlet_realm::moving::{self, Carrying};
use hamlet_realm::pick::{Centre, Glide, Orbit, Reach};
use hamlet_realm::sky::{CameraSettings, SkySettings};
use hamlet_realm::sound::SoundSettings;
use hamlet_realm::terrace::Staged;
use hamlet_realm::{
    Clock, Hour, RealmPlugin, Stage, WorldCamera, chief,
};

use self::offscreen::Target;

/// The frame, in pixels.
const SIZE: UVec2 = UVec2::new(1360, 860);

/// Seconds a frame lasts.
const FRAME: f32 = 1.0 / 60.0;

/// One thing the run does, in order.
#[derive(Clone)]
enum Step {
    /// Founds towns with this many houses each.
    Found(Vec<usize>),
    /// Looks at a place from a distance, turned and tilted.
    Look {
        at: Spot,
        dist: f32,
        yaw: f32,
        pitch: f32,
    },
    Night(bool),
    /// Gives the Hall profiles, each with the agents that live and
    /// whether it has left, as the server would send them.
    Profiles(Vec<(usize, bool)>),
    /// Gives the Hall this many profiles waiting on the pier, some of
    /// them turned away.
    Newcomers(usize),
    /// Lets the first profile waiting on the pier into the Hall.
    LetIn,
    /// Stands the `k`th profile on the stage, or none.
    Stage(Option<u64>),
    /// Sets the Hand to work, or to rest.
    Hand(bool),
    /// Saves a still under this name once everything is built.
    Shot(&'static str),
    /// Waits until everything is built.
    Settle,
    /// Saves a still of this very frame.
    Snap(&'static str),
    /// Takes a town in hand and points at a place.
    Carry(u32, Spot),
    /// Sets a town down at a place, as the record would.
    Move(u32, Spot),
    PutBack,
    /// Lets the clock run this many seconds, or holds it.
    Run(f32),
    Hold,
    /// Slides the view this far over so many frames and reports the
    /// frames' times.
    Slide(&'static str, Vec2, u32),
    /// Reports what is drawn.
    Count(&'static str),
}

/// A place in the world, some of them found when they are needed.
#[derive(Clone, Copy)]
enum Spot {
    /// A place on the terrace, in its frame, whose +Z is seaward.
    Terrace(Vec2),
    /// A place on the island.
    Island(Vec2),
    /// Halfway between the terrace and the island's middle.
    Mid,
    /// The middle of the pier.
    Pier,
    /// The boat moored at the pier.
    Boat,
    /// The Lighthouse's middle.
    Lighthouse,
    /// The site of a town, and so far to its side.
    Town(u32, Vec2),
    /// The nearest ground to a point that the carried or moved town
    /// fits on.
    FitNear(Vec2),
    /// The nearest water to a point, measured as that is.
    WaterNear(Vec2),
    /// The last place that was found.
    Last,
}

#[derive(Resource)]
struct Run {
    steps: Vec<Step>,
    at: usize,
    /// Frames spent on the step.
    frames: u32,
    /// Frames since everything was built.
    settled: u32,
    /// The clock time a `Run` began at.
    since: f32,
    timing: bool,
    out: Option<PathBuf>,
    last: Vec2,
    town: u32,
    began: Instant,
    times: Vec<f32>,
    shots: u32,
}

fn look(at: Spot, dist: f32) -> Step {
    Step::Look {
        at,
        dist,
        yaw: 0.0,
        pitch: 40.0,
    }
}

/// The stills: the island, the terrace, the home ground,
/// many towns, and a move.
fn stills() -> Vec<Step> {
    use Spot::*;
    use Step::*;
    let home = Town(0, Vec2::ZERO);
    vec![
        Found(vec![9, 5, 12, 6, 8, 4, 7, 10]),
        Hold,
        Look {
            at: Mid,
            dist: 1500.0,
            yaw: 0.0,
            pitch: 55.0,
        },
        Shot("01-the-island"),
        Profiles(vec![(2, false), (1, false), (0, false), (0, true)]),
        Newcomers(3),
        Hand(true),
        look(Terrace(Vec2::new(-2.0, 8.0)), 130.0),
        Shot("02-the-terrace"),
        Look {
            at: Lighthouse,
            dist: 80.0,
            yaw: 2.6,
            pitch: 10.0,
        },
        Shot("02a-from-the-sea"),
        Look {
            at: Lighthouse,
            dist: 75.0,
            yaw: 1.4,
            pitch: 4.0,
        },
        Shot("02b-the-lighthouse"),
        Look {
            at: Lighthouse,
            dist: 30.0,
            yaw: 2.2,
            pitch: 32.0,
        },
        Shot("02b2-the-ramp"),
        Look {
            at: Terrace(Vec2::new(0.0, -11.0)),
            dist: 26.0,
            yaw: 0.35,
            pitch: 18.0,
        },
        Shot("02c-the-hall"),
        Look {
            at: Terrace(Vec2::new(-14.0, -4.0)),
            dist: 20.0,
            yaw: 0.9,
            pitch: 18.0,
        },
        Shot("02i-the-library"),
        Look {
            at: Terrace(Vec2::new(10.0, -3.0)),
            dist: 45.0,
            yaw: -0.5,
            pitch: 35.0,
        },
        Shot("02j-the-hearth"),
        Stage(Some(0)),
        Look {
            at: Terrace(Vec2::new(0.0, -4.0)),
            dist: 14.0,
            yaw: 0.2,
            pitch: 30.0,
        },
        Settle,
        Run(12.0),
        Snap("02h-on-the-stage"),
        Hold,
        Look {
            at: Pier,
            dist: 45.0,
            yaw: 0.9,
            pitch: 22.0,
        },
        Shot("02e-the-pier"),
        Look {
            at: Pier,
            dist: 13.0,
            yaw: 0.5,
            pitch: 14.0,
        },
        Shot("02l-the-welcome"),
        Look {
            at: Lighthouse,
            dist: 19.0,
            yaw: 2.4,
            pitch: 36.0,
        },
        Shot("02m-the-platform"),
        Look {
            at: Boat,
            dist: 16.0,
            yaw: 1.2,
            pitch: 20.0,
        },
        Shot("02k-the-boat"),
        Look {
            at: Lighthouse,
            dist: 34.0,
            yaw: 0.6,
            pitch: 22.0,
        },
        Settle,
        LetIn,
        Run(3.5),
        Snap("02g-up-the-ramp"),
        Run(2.5),
        Snap("02g2-up-the-ramp"),
        Hold,
        Night(true),
        look(Terrace(Vec2::new(-2.0, 8.0)), 115.0),
        Shot("02d-the-terrace-at-night"),
        Night(false),
        look(home, 78.0),
        Shot("03-home"),
        look(home, 330.0),
        Shot("04-eight-towns"),
        look(home, 1150.0),
        Shot("05-as-far-as-the-camera-goes"),
        Look {
            at: home,
            dist: 120.0,
            yaw: 0.9,
            pitch: 14.0,
        },
        Shot("06-toward-the-horizon"),
        Night(true),
        look(home, 300.0),
        Shot("09-night"),
        Night(false),
        // A town in hand: over ground that takes it, over water and
        // over another town.
        look(Town(2, Vec2::ZERO), 150.0),
        Shot("10-before-the-move"),
        Carry(2, FitNear(Vec2::new(250.0, 160.0))),
        look(Last, 170.0),
        Shot("11-in-hand-fits"),
        Carry(2, WaterNear(Vec2::new(60.0, 20.0))),
        look(Last, 170.0),
        Shot("12-in-hand-water"),
        Carry(2, Town(1, Vec2::new(14.0, 6.0))),
        look(Last, 170.0),
        Shot("13-in-hand-on-a-town"),
        PutBack,
        // Set down: while it goes, and after.
        look(Town(2, Vec2::ZERO), 150.0),
        Settle,
        Run(0.05),
        Move(2, FitNear(Vec2::new(250.0, 160.0))),
        // The trees about the two sites are replanted meanwhile, so
        // the still waits for them.
        Run(0.22),
        Settle,
        Snap("14-going"),
        look(Last, 150.0),
        Run(0.95),
        Snap("15-arriving"),
        Run(3.0),
        Hold,
        Shot("16-after-the-move"),
        look(home, 420.0),
        Shot("17-roads-after-the-move"),
        look(Town(4, Vec2::ZERO), 110.0),
        Shot("18-where-it-stood"),
        // More towns than the land began with sites for.
        Found(vec![3; 34]),
        look(home, 1150.0),
        Shot("19-forty-two-towns"),
        look(Town(41, Vec2::ZERO), 240.0),
        Shot("20-the-outermost-town"),
        Look {
            at: Mid,
            dist: 2600.0,
            yaw: 0.0,
            pitch: 55.0,
        },
        Shot("21-the-island-grown"),
        // Low over broken ground, where tiles of several sizes meet.
        Look {
            at: Island(Vec2::new(-300.0, 200.0)),
            dist: 230.0,
            yaw: 0.6,
            pitch: 15.0,
        },
        Shot("22-low-over-the-hills"),
        // While the view slides fast, with the ground still coming:
        // the tiles in by then depend on the threads that build
        // them, so this still differs from run to run.
        look(home, 330.0),
        Shot("23-before-a-slide"),
        Slide("a slide for a still", Vec2::new(900.0, 500.0), 45),
        Snap("24-in-a-fast-slide"),
    ]
}

/// The timings: what is drawn from near and from far, and the
/// frames while the view slides.
fn bench() -> Vec<Step> {
    use Spot::*;
    use Step::*;
    let home = Town(0, Vec2::ZERO);
    vec![
        Found(vec![9, 5, 12, 6, 8, 4, 7, 10]),
        Run(0.0),
        look(home, 78.0),
        Count("8 towns, near"),
        Slide("8 towns, near, still", Vec2::ZERO, 240),
        Slide(
            "8 towns, near, sliding 60 a second",
            Vec2::X * 240.0,
            240,
        ),
        Slide("the same, 400 a second", Vec2::X * 1600.0, 240),
        look(home, 330.0),
        Count("8 towns, all in view"),
        Slide("8 towns, all in view, still", Vec2::ZERO, 240),
        Slide(
            "the same, sliding 400 a second",
            Vec2::Y * 1600.0,
            240,
        ),
        look(home, 1150.0),
        Count("8 towns, from as far as it goes"),
        Slide("the same, still", Vec2::ZERO, 240),
        Slide(
            "the same, sliding 2000 a second",
            Vec2::X * 8000.0,
            240,
        ),
        Found(vec![12; 34]),
        look(home, 78.0),
        Count("42 towns, near"),
        Slide("42 towns, near, still", Vec2::ZERO, 240),
        look(home, 1150.0),
        Count("42 towns, from as far as it goes"),
        Slide("the same, still", Vec2::ZERO, 240),
        look(Mid, 78.0),
        Count("42 towns, looking at the sea between the islands"),
        Slide("the same, still", Vec2::ZERO, 240),
    ]
}

fn main() {
    let timing = std::env::args().any(|a| a == "--bench");
    let out = offscreen::word("--out").map(PathBuf::from);
    if !timing && out.is_none() {
        println!("far_lands -- --out <dir> | --bench");
        return;
    }
    if let Some(dir) = &out {
        std::fs::create_dir_all(dir).expect("output folder");
    }

    let mut app = App::new();
    app.add_plugins((
        offscreen::plugins(SIZE).disable::<AudioPlugin>(),
        RealmPlugin,
    ));
    Target::insert(&mut app, SIZE, 1.0);
    // A chief, so that the Hearth stands on the terrace.
    chief::arrive(app.world_mut(), "chief", chief::Look::default());
    // A held hour: with the clock running the sky would follow the
    // wall clock.
    let noon = app.world().resource::<SkySettings>().held(false);
    app.insert_resource(Hour(Some(noon)))
        .insert_resource(SoundSettings {
            muted: true,
            ..default()
        })
        .insert_resource(TimeUpdateStrategy::ManualDuration(
            Duration::from_secs_f32(FRAME),
        ))
        .insert_resource(Run {
            steps: if timing { bench() } else { stills() },
            at: 0,
            frames: 0,
            settled: 0,
            since: 0.0,
            timing,
            out,
            last: Vec2::ZERO,
            town: 0,
            began: Instant::now(),
            times: Vec::new(),
            shots: 0,
        })
        .add_systems(PostStartup, draw_offscreen)
        .add_systems(Update, run);
    app.run();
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

/// The place of a spot, for the town the run is busy with.
fn place(
    spot: Spot,
    run: &Run,
    land: &Land,
    society: &Society,
) -> Vec2 {
    let around = |near: Vec2, fits: &dyn Fn(Vec2) -> bool| {
        (0..4000)
            .map(|i| {
                near + Vec2::from_angle(i as f32 * 2.4)
                    * (i as f32 * 0.6)
            })
            .find(|&p| fits(p))
            .unwrap_or(near)
    };
    match spot {
        Spot::Terrace(local) => land.terrace().place(local),
        Spot::Island(at) => at,
        Spot::Mid => land.terrace().at * 0.5,
        Spot::Pier => Harbor::of(land).spot(8.0, 0.0),
        Spot::Boat => Harbor::of(land).spot(16.8, 2.8),
        Spot::Lighthouse => Harbor::of(land).tower(),
        Spot::Town(town, off) => society
            .town(TownId(town))
            .map_or(off, |town| land.sites[town.site].at + off),
        Spot::FitNear(near) => around(near, &|p| {
            society
                .fits(land, Ground::Town(TownId(run.town)), p)
                .is_ok()
        }),
        Spot::WaterNear(near) => around(near, &|p| land.is_water(p)),
        Spot::Last => run.last,
    }
}

/// Takes the camera to `to` through the hand's own orbit, which the
/// realm frames its view from: it measures the pan from the middle
/// of the places and the distance from the stand it takes to see them
/// all, which the view it made last frame gives back.
fn steer(
    to: GeneratorView,
    seen: &GeneratorView,
    centre: &Centre,
    camera: &CameraSettings,
    orbit: &mut Orbit,
    glide: &mut Glide,
) {
    let base = seen.dist / glide.0.zoom;
    let held = Orbit {
        pan: to.focus - centre.0,
        zoom: to.dist / base,
        yaw: to.yaw,
        pitch: (to.pitch - camera.pitch).to_radians(),
    };
    *orbit = held;
    glide.0 = held;
}

fn run(
    mut commands: Commands,
    mut run: ResMut<Run>,
    target: Res<Target>,
    loading: Res<Loading>,
    tally: Option<Res<Tally>>,
    mut land: ResMut<Land>,
    mut society: ResMut<Society>,
    view: Res<GeneratorView>,
    (mut orbit, mut glide, centre, camera_settings): (
        ResMut<Orbit>,
        ResMut<Glide>,
        Res<Centre>,
        Res<CameraSettings>,
    ),
    (mut stage, sky, mut hour, mut pace): (
        ResMut<Stage>,
        Res<SkySettings>,
        ResMut<Hour>,
        ResMut<TimeUpdateStrategy>,
    ),
    mut clock: ResMut<Clock>,
    mut reach: ResMut<Reach>,
    mut carrying: ResMut<Carrying>,
    camera: Single<&Transform, With<WorldCamera>>,
    (entities, profiles): (Query<Entity>, Query<(Entity, &Profile)>),
    mut exit: MessageWriter<AppExit>,
) {
    run.settled = if loading.is_done() {
        run.settled + 1
    } else {
        0
    };
    run.frames += 1;
    // Time stands still while the world is built, so that a still
    // does not depend on how long the building took. A slide and a
    // timing are of the building itself.
    let waits = !run.timing
        && !loading.is_done()
        && !matches!(run.steps.get(run.at), Some(Step::Slide(..)));
    let frame = if waits { 0.0 } else { FRAME };
    *pace = TimeUpdateStrategy::ManualDuration(
        Duration::from_secs_f32(frame),
    );
    let Some(step) = run.steps.get(run.at).cloned() else {
        // Leave time for the last file to be written.
        if run.frames > 60 {
            exit.write(AppExit::Success);
        }
        return;
    };
    let first = run.frames == 1;
    let mut done = true;
    match step {
        Step::Found(sizes) => {
            for size in sizes {
                let town = society.found_town(&mut land);
                for _ in 0..size {
                    society.add_agent(&land, town);
                }
            }
        }
        Step::Look {
            at,
            dist,
            yaw,
            pitch,
        } => {
            let focus = place(at, &run, &land, &society);
            let to = GeneratorView {
                focus,
                dist,
                yaw,
                pitch,
            };
            steer(
                to,
                &view,
                &centre,
                &camera_settings,
                &mut orbit,
                &mut glide,
            );
        }
        Step::Night(night) => {
            stage.night = night;
            hour.0 = Some(sky.held(night));
        }
        Step::Profiles(profiles) => {
            for (k, (count, left)) in profiles.into_iter().enumerate()
            {
                let id = 100 + k as u64;
                let agents = (0..count as u64)
                    .map(|n| protocol::AgentId(1000 + id * 10 + n))
                    .collect::<Vec<_>>();
                for agent in &agents {
                    commands.spawn(Identity(*agent));
                }
                commands.spawn((
                    Name::new(format!("Profile {k}")),
                    Profile(protocol::Profile {
                        agents,
                        arrival: protocol::Arrival::Housed,
                        arrival_by: None,
                        chief: String::new(),
                        id: protocol::ProfileId(id),
                        left: left.then(|| protocol::ProfileLeft {
                            at: 0,
                            by: String::new(),
                            reason: String::new(),
                        }),
                        name: format!("Profile {k}"),
                        since: 0,
                        skills: Vec::new(),
                        versions: Vec::new(),
                    }),
                ));
            }
        }
        Step::Newcomers(count) => {
            for k in 0..count {
                let id = 200 + k as u64;
                commands.spawn((
                    Name::new(format!("Newcomer {k}")),
                    Profile(protocol::Profile {
                        agents: Vec::new(),
                        arrival: if k % 2 == 0 {
                            protocol::Arrival::Waiting
                        } else {
                            protocol::Arrival::Turned
                        },
                        arrival_by: None,
                        chief: String::new(),
                        id: protocol::ProfileId(id),
                        left: None,
                        name: format!("Newcomer {k}"),
                        since: 0,
                        skills: Vec::new(),
                        versions: Vec::new(),
                    }),
                ));
            }
        }
        Step::LetIn => {
            if let Some((entity, profile)) =
                profiles.iter().find(|(_, s)| {
                    s.0.arrival == protocol::Arrival::Waiting
                })
            {
                let mut let_in = profile.0.clone();
                let_in.arrival = protocol::Arrival::Housed;
                commands.entity(entity).insert(Profile(let_in));
            }
        }
        Step::Stage(k) => {
            let id = k.map(|k| protocol::ProfileId(100 + k));
            commands.insert_resource(Staged(id));
        }
        Step::Hand(busy) => {
            let hand = protocol::AgentId(9000);
            commands.insert_resource(HandId(hand));
            let mut agent = commands.spawn(Identity(hand));
            if busy {
                agent.insert(Busy);
            }
        }
        Step::Hold => clock.frozen = true,
        Step::Run(secs) => {
            clock.frozen = false;
            if first {
                run.since = clock.t;
            }
            done = clock.t - run.since >= secs;
        }
        Step::Carry(town, at) => {
            run.town = town;
            let to = place(at, &run, &land, &society);
            run.last = to;
            commands.queue(move |world: &mut World| {
                moving::pick_up(world, Ground::Town(TownId(town)));
            });
            // The pointer, over that ground.
            let eye = camera.translation;
            let toward = land.on_ground(to) - eye;
            reach.at = Some(SIZE.as_vec2() * 0.5);
            reach.ray = Dir3::new(toward)
                .ok()
                .map(|toward| Ray3d::new(eye, toward));
        }
        Step::PutBack => {
            carrying.0 = None;
            reach.at = None;
            reach.ray = None;
        }
        Step::Move(town, at) => {
            run.town = town;
            let to = place(at, &run, &land, &society);
            run.last = to;
            let moved =
                society.move_town(&mut land, TownId(town), to);
            info!("town {town} to {to}: {moved:?}");
        }
        Step::Shot(name) => {
            // The first still waits for pipelines too.
            let wait = if run.shots == 0 { 120 } else { 12 };
            done = false;
            if run.settled == wait
                && let Some(dir) = &run.out
            {
                let path = dir.join(format!("{name}.png"));
                info!("saving {}", path.display());
                target.shoot(&mut commands, path);
            }
            if run.settled >= wait + 4 {
                run.shots += 1;
                done = true;
            }
        }
        Step::Settle => done = run.settled >= 12,
        Step::Snap(name) => {
            if let Some(dir) = &run.out {
                target.shoot(
                    &mut commands,
                    dir.join(format!("{name}.png")),
                );
            }
        }
        Step::Count(name) => {
            done = run.settled >= 30;
            if done {
                let tally =
                    tally.as_deref().copied().unwrap_or_default();
                let megabytes = |bytes: usize| bytes as f32 / 1e6;
                println!(
                    "{name}: built in {:.2} s; {} patches of \
                     ground, far trees in {:.1} MB, {} trees \
                     standing, {} towns, {} houses in {:.1} MB, {} \
                     roads in {:.1} MB, {} entities",
                    run.began.elapsed().as_secs_f32(),
                    tally.tiles,
                    megabytes(loading.bytes()),
                    tally.trees,
                    tally.towns,
                    tally.houses,
                    megabytes(tally.house_bytes),
                    tally.roads,
                    megabytes(tally.road_bytes),
                    entities.iter().count(),
                );
            }
        }
        Step::Slide(name, by, frames) => {
            if first {
                run.began = Instant::now();
                run.times.clear();
            } else {
                let now = run.began.elapsed().as_secs_f32();
                run.times.push(now);
            }
            let step = by / frames as f32;
            orbit.pan += step;
            glide.0.pan += step;
            done = run.frames > frames;
            if done {
                let mut each = run
                    .times
                    .windows(2)
                    .map(|w| (w[1] - w[0]) * 1000.0)
                    .collect::<Vec<_>>();
                each.sort_by(f32::total_cmp);
                let mean =
                    each.iter().sum::<f32>() / each.len() as f32;
                println!(
                    "{name}: mean {mean:.2} ms, median {:.2}, 99th \
                     {:.2}, worst {:.2}",
                    each[each.len() / 2],
                    each[each.len() * 99 / 100],
                    each[each.len() - 1],
                );
                orbit.pan -= by;
                glide.0.pan -= by;
            }
        }
    }
    if done {
        run.at += 1;
        run.frames = 0;
        run.settled = 0;
        if matches!(run.steps.get(run.at), Some(Step::Count(_))) {
            run.began = Instant::now();
        }
    }
}
