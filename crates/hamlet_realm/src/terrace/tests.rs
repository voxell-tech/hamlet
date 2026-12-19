use bevy::transform::TransformPlugin;
use hamlet_core::client::ClientPlugin;
use hamlet_core::client::realm::Profile;
use hamlet_core::protocol::client as protocol;

use super::newcomers::{Homebound, Newcomer};
use super::stage::Hologram;
use super::*;
use crate::generator::society::Society;
use crate::generator::testing::rehearse;
use crate::harbor::Harbor;
use crate::pick::PickSettings;
use crate::sky::Quality;

fn profile(id: u64, arrival: protocol::Arrival) -> Profile {
    Profile(protocol::Profile {
        agents: Vec::new(),
        arrival,
        arrival_by: None,
        chief: String::new(),
        id: protocol::ProfileId(id),
        left: None,
        name: format!("profile {id}"),
        since: 0,
        skills: Vec::new(),
        versions: Vec::new(),
    })
}

fn terrace() -> App {
    let mut app = App::new();
    rehearse(&mut app);
    app.add_plugins((
        TransformPlugin,
        ClientPlugin { server: None },
        crate::harbor::plugin,
        plugin,
    ))
    .init_resource::<Society>()
    .init_resource::<Quality>()
    .init_resource::<PickSettings>();
    app
}

fn count<T: Component>(app: &mut App) -> usize {
    let world = app.world_mut();
    world.query::<&T>().iter(world).count()
}

#[test]
fn the_lighthouse_and_the_hall_are_raised_once() {
    let mut app = terrace();
    for _ in 0..3 {
        app.update();
    }
    assert_eq!(count::<Lighthouse>(&mut app), 1);
    assert_eq!(count::<Hall>(&mut app), 1);
    let claims = &app.world().resource::<Society>().claims;
    assert_eq!(
        claims.iter().filter(|c| c.place == Ground::Terrace).count(),
        1
    );
}

#[test]
fn a_waiting_profile_stands_on_the_pier_until_it_is_let_in() {
    let mut app = terrace();
    let waiting = app
        .world_mut()
        .spawn((
            Name::new("a"),
            profile(1, protocol::Arrival::Waiting),
        ))
        .id();
    app.update();
    app.update();

    let on_pier = |app: &mut App| {
        let slot = app.world().resource::<Harbor>().queue(0);
        let world = app.world_mut();
        world
            .query_filtered::<&Transform, With<Newcomer>>()
            .iter(world)
            .filter(|at| at.translation.xz().distance(slot) < 1.0)
            .count()
    };
    assert_eq!(on_pier(&mut app), 1);

    // Let in, it leaves the pier and walks to the Hall.
    app.world_mut()
        .entity_mut(waiting)
        .insert(profile(1, protocol::Arrival::Housed));
    app.update();
    app.update();
    assert_eq!(count::<Newcomer>(&mut app), 0);
    let world = app.world_mut();
    let walkers = world
        .query_filtered::<(), With<Homebound>>()
        .iter(world)
        .count();
    assert_eq!(walkers, 1);
}

#[test]
fn a_staged_profile_comes_out_as_a_hologram_and_goes_back_in() {
    let mut app = terrace();
    app.world_mut().spawn((
        Name::new("a"),
        profile(1, protocol::Arrival::Housed),
    ));
    app.update();
    app.update();
    assert_eq!(count::<Hologram>(&mut app), 0);

    app.world_mut().resource_mut::<Staged>().0 =
        Some(protocol::ProfileId(1));
    app.update();
    assert_eq!(count::<Hologram>(&mut app), 1);

    // Unstaged, it walks back into the Hall and is taken down.
    app.world_mut().resource_mut::<Staged>().0 = None;
    app.update();
    let world = app.world_mut();
    assert!(world.query::<&Hologram>().iter(world).all(|h| h.back));
    app.world_mut().resource_mut::<Clock>().t += 1000.0;
    app.update();
    assert_eq!(count::<Hologram>(&mut app), 0);
}

#[test]
fn the_way_onto_the_stage_never_leaves_the_feet_under_its_top() {
    use crate::generator::Robot;
    use crate::generator::land::Land;

    let mut app = terrace();
    app.update();
    let land = app.world().resource::<Land>();
    let stage = stage_at(land);
    // From several sides, as the way in and the way out.
    for from in [
        door(land),
        stage + Vec2::new(7.0, 1.0),
        stage + Vec2::new(-4.0, -5.0),
    ] {
        for (a, b) in [(from, stage), (stage, from)] {
            let way = stage::walk(land, a, b);
            for pair in way.windows(2) {
                for step in 0..=20 {
                    let p = pair[0].lerp(pair[1], step as f32 / 20.0);
                    if p.xz().distance(stage) < stage::STAGE - 0.1 {
                        let top = Robot::ground(land, p.xz())
                            + stage::STAGE_TOP;
                        assert!(p.y >= top - 0.02, "{p} under {top}");
                    }
                }
            }
        }
    }
}
