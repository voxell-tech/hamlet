//! The bazaar's place in the world: where it is pitched, and that it
//! keeps the towns off its ground.

use super::*;
use crate::chief::ChiefSettings;
use crate::generator::land::Land;
use crate::generator::society::{Ground, Society};
use crate::generator::testing::rehearse;
use crate::palette::Palette;
use crate::pick::Selected;

/// A world with the first town founded and the bazaar's systems,
/// with nothing drawn.
fn app() -> App {
    let mut app = App::new();
    rehearse(&mut app);
    app.init_resource::<Society>()
        .init_resource::<Palette>()
        .init_resource::<ChiefSettings>()
        .init_resource::<Selected>()
        .add_plugins(plugin);
    found(&mut app);
    app
}

fn found(app: &mut App) {
    app.world_mut()
        .resource_scope(|world, mut land: Mut<Land>| {
            world.resource_mut::<Society>().found_town(&mut land);
        });
}

fn bazaars(app: &mut App) -> Vec<Vec2> {
    let world = app.world_mut();
    world
        .query::<&Bazaar>()
        .iter(world)
        .map(|bazaar| bazaar.held)
        .collect()
}

#[test]
fn towns_founded_after_the_bazaar_keep_off_its_ground() {
    let mut app = app();
    app.update();
    let [at] = bazaars(&mut app)[..] else {
        panic!("one bazaar");
    };
    let world = app.world();
    let (land, society) =
        (world.resource::<Land>(), world.resource::<Society>());
    let terrace = land.terrace();
    assert!(
        at.distance(terrace.at)
            >= terrace.radius + terrace.slope + GROUNDS
    );
    for (k, site) in land.sites.iter().enumerate() {
        assert!(
            !site.buildable
                || site.at.distance(at) >= land.claim(k) + GROUNDS,
            "a site at {} on the bazaar's ground at {at}",
            site.at
        );
    }
    let (_, radius) = society.stands(land, Ground::Bazaar).unwrap();
    assert!(radius >= GROUNDS);

    for _ in 0..6 {
        found(&mut app);
    }
    let world = app.world();
    let (land, society) =
        (world.resource::<Land>(), world.resource::<Society>());
    for town in &society.towns {
        let site = land.sites[town.site].at;
        let room = land.claim(town.site);
        assert!(
            site.distance(at) >= room + radius - 1e-3,
            "a town at {site} on the bazaar's ground at {at}"
        );
    }
}
