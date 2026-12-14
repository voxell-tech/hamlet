use std::time::{Duration, Instant};

use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::state::app::StatesPlugin;
use bevy::window::RequestRedraw;

use super::{Attire, Attires, Swing, skinned};
use crate::generator::house::{self, Banner, Fit, TownStyle};
use crate::generator::land::Land;
use crate::generator::loading::{Loading, finish_loading};
use crate::generator::society::{AgentId, Society, TownId};
use crate::generator::sync::{Drawn, sync};
use crate::generator::{
    DetailSettings, GeneratorOptions, HouseMotion, Phase, Tally,
    testing,
};
use crate::meshes::Meshing;
use crate::sky::SkySettings;
use crate::wardrobe::{Emote, Lanterns, Skin, Target};
use crate::{Clock, Sky};

fn skin(json: &str) -> Skin {
    Skin::read(json.as_bytes(), Target::Hamlet).unwrap()
}

fn colours(mesh: &Mesh) -> Vec<[f32; 4]> {
    match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(c)) => c.clone(),
        _ => panic!("a mesh with vertex colours"),
    }
}

/// True for a colour of nothing but blue.
fn blue(c: &[f32; 4]) -> bool {
    c[0] == 0.0 && c[1] == 0.0 && c[2] > 0.0
}

/// True for a colour of nothing but red.
fn red(c: &[f32; 4]) -> bool {
    c[0] > 0.0 && c[1] == 0.0 && c[2] == 0.0
}

#[test]
fn a_skin_recolours_its_slots_of_a_house_near_and_far_and_no_other() {
    let land = testing::land(7);
    let worn = skinned(
        &land.pal,
        &skin(
            r##"{"format":1,"colours":{"livery":"#0000ff",
            "roof":"#ff0000","drift":"#ff0000"}}"##,
        ),
    );
    let agent = AgentId(2);
    let yard = house::yard_of(&land, agent, false, 0.0, 0);
    let near = |pal| {
        let style = TownStyle::within(pal, land.seed, 0);
        let built = house::dressed(
            &land,
            pal,
            agent,
            &style,
            false,
            Banner::None,
            0,
            &yard,
            &Fit::default(),
        );
        colours(&built.body.build())
    };
    let (plain, dyed) = (near(&land.pal), near(&worn));
    assert_eq!(plain.len(), dyed.len());
    // The doors and shutters wear the livery, the roof its own
    // colour, and the walls are as they were.
    assert!(dyed.iter().any(blue) && !plain.iter().any(blue));
    let kept = plain
        .iter()
        .zip(&dyed)
        .filter(|(was, now)| was == now)
        .count();
    assert!(kept > dyed.len() / 2);

    let far = |pal| {
        let (mut meshing, mut panes) =
            (Meshing::new(), Meshing::new());
        let style = TownStyle::within(pal, land.seed, 0);
        house::far(
            &mut meshing,
            &mut panes,
            Default::default(),
            &land,
            pal,
            agent,
            &style,
            false,
            None,
            None,
        );
        colours(&meshing.build())
    };
    let (plain, dyed) = (far(&land.pal), far(&worn));
    assert!(dyed.iter().any(red) && !plain.iter().any(red));
    for (was, now) in plain.iter().zip(&dyed) {
        assert!(was == now || red(now));
    }
}

/// The generator with nothing drawn and no ground: a town of four
/// houses, all there from the start.
fn town() -> (App, TownId) {
    let mut app = App::new();
    app.add_plugins((MinimalPlugins, StatesPlugin))
        .init_resource::<Assets<Mesh>>()
        .init_resource::<Assets<StandardMaterial>>()
        .add_message::<RequestRedraw>()
        .init_resource::<Clock>()
        .init_resource::<hamlet_vfx::NowOffset>()
        .init_resource::<Sky>()
        .init_resource::<Drawn>()
        .init_resource::<Loading>()
        .init_resource::<Tally>()
        .init_resource::<GeneratorOptions>()
        .init_resource::<SkySettings>()
        .init_resource::<DetailSettings>()
        .init_resource::<HouseMotion>()
        .init_state::<Phase>()
        .insert_resource(testing::land(7))
        .add_plugins(super::plugin)
        .add_systems(
            Update,
            (
                finish_loading,
                sync.run_if(
                    resource_changed::<Society>
                        .or_else(resource_changed::<Attires>),
                ),
            )
                .chain(),
        );
    testing::kit(app.world_mut());
    let mut land = app.world().resource::<Land>().clone();
    let mut society = Society::default();
    let town = society.found_town(&mut land);
    for _ in 0..3 {
        society.add_agent(&land, town).unwrap();
    }
    app.insert_resource(society);
    settle(&mut app);
    (app, town)
}

fn settle(app: &mut App) {
    let began = Instant::now();
    loop {
        app.update();
        if app.world().resource::<Loading>().builds.is_empty() {
            return;
        }
        assert!(began.elapsed() < Duration::from_secs(60));
        std::thread::sleep(Duration::from_millis(1));
    }
}

/// Each house drawn, by agent, and the colours of its body.
fn houses(app: &App) -> Vec<(AgentId, Entity, Vec<[f32; 4]>)> {
    let world = app.world();
    let mut all = world
        .resource::<Drawn>()
        .houses
        .iter()
        .map(|(agent, (entity, ..))| {
            let mesh = world.get::<Mesh3d>(*entity).unwrap();
            let mesh =
                world.resource::<Assets<Mesh>>().get(mesh).unwrap();
            (*agent, *entity, colours(mesh))
        })
        .collect::<Vec<_>>();
    all.sort_by_key(|(agent, ..)| agent.0);
    all
}

/// The lanterns hung from `house`.
fn lanterns(app: &App, house: Entity) -> usize {
    let world = app.world();
    world
        .get::<Children>(house)
        .into_iter()
        .flatten()
        .filter(|child| world.get::<Swing>(**child).is_some())
        .count()
}

#[test]
fn a_town_is_built_anew_in_what_its_hamlet_wears_and_again_without() {
    let (mut app, town) = town();
    let before = houses(&app);
    assert_eq!(before.len(), 4);
    let attire = Attire {
        skin: Some(skin(
            r##"{"format":1,"colours":{"livery":"#0000ff"}}"##,
        )),
        mesh: None,
        emote: Some(Emote::Lanterns(Lanterns {
            paper: "#ffffff".into(),
            light: "#ffaa00".into(),
            count: 3,
            sway: 10.0,
        })),
    };
    app.world_mut()
        .resource_mut::<Attires>()
        .wear(town, attire.clone());
    settle(&mut app);
    let worn = houses(&app);
    for ((_, was, _), (_, now, colours)) in before.iter().zip(&worn) {
        assert_ne!(was, now);
        assert!(colours.iter().any(blue));
        assert_eq!(lanterns(&app, *now), 3);
    }
    // A house raised on its own wears it the same.
    let raised =
        super::raise(app.world_mut(), &attire, false, default());
    assert_eq!(lanterns(&app, raised), 3);
    app.world_mut().entity_mut(raised).despawn();

    app.world_mut()
        .resource_mut::<Attires>()
        .wear(town, Attire::default());
    settle(&mut app);
    let after = houses(&app);
    for ((_, _, was), (_, now, colours)) in before.iter().zip(&after)
    {
        assert_eq!(was, colours);
        assert_eq!(lanterns(&app, *now), 0);
    }
    let world = app.world_mut();
    assert_eq!(world.query::<&Swing>().iter(world).count(), 0);
}
