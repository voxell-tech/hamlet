//! The harbor: a pier on the coast below the Lighthouse, a stair up
//! from it to the Lighthouse, and a boat moored at it. Newcomers wait
//! on the pier.

mod shapes;

use bevy::prelude::*;

use crate::generator::Robot;
use crate::generator::land::Land;
use crate::palette::Palette;
use crate::{RealmSystems, Stock, terrace};

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(
        Update,
        (
            raise.in_set(RealmSystems::Act),
            bob.after(RealmSystems::Act),
        ),
    );
}

/// How a moored boat rides the swell: its rest over the still water,
/// as the swell near a shore is low, and for each of its swells the
/// height in metres and the pace in radians a second.
const BOAT_REST: f32 = 0.12;
const SWELLS: [(f32, f32); 3] =
    [(0.22, 1.03), (0.09, 1.71), (0.04, 2.6)];

/// How far a boat rolls and pitches with the swell, in radians.
const ROLL: f32 = 0.05;
const PITCH: f32 = 0.025;

/// How far out along the pier the stair comes down to its deck.
const LANDING: f32 = 3.0;

/// Where the swell holds the boat at time `t`: its height over the
/// still water and its roll and pitch.
fn rock(t: f32) -> (f32, Quat) {
    let swell = |offset: f32| -> f32 {
        SWELLS
            .iter()
            .enumerate()
            .map(|(k, (height, pace))| {
                height * (pace * t + offset * k as f32).sin()
            })
            .sum()
    };
    // The swell at its tallest, against which it leans its most.
    let most: f32 = SWELLS.iter().map(|(height, _)| height).sum();
    (
        BOAT_REST + swell(0.0),
        Quat::from_euler(
            EulerRot::YXZ,
            0.0,
            PITCH * swell(1.1) / most,
            ROLL * swell(2.2) / most,
        ),
    )
}

/// Rocks the moored boat on its swell, worked out here and not on
/// the graphics card, so that its picking keeps to where it is
/// drawn.
fn bob(
    time: Res<Time>,
    mut boats: Query<&mut Transform, With<Boat>>,
) {
    let t = time.elapsed_secs();
    for mut at in &mut boats {
        (at.translation.y, at.rotation) = rock(t);
    }
}

/// The pier. Its +Z points out to sea, and it stands at the water's
/// edge.
#[derive(Component, Clone, Copy, Debug)]
pub struct Pier;

/// The boat moored at the pier.
#[derive(Component, Clone, Copy, Debug)]
pub struct Boat;

/// Where the pier stands: its landfall on the coast and the way out
/// to sea.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Harbor {
    coast: Vec2,
    out: Vec2,
}

impl Harbor {
    /// The place on the pier that lies `along` metres to sea of its
    /// coast and `across` to the right of its middle, looking out to
    /// sea.
    pub fn spot(&self, along: f32, across: f32) -> Vec2 {
        self.coast
            + self.out * along
            + Vec2::new(self.out.y, -self.out.x) * across
    }

    /// The turn about the vertical of something on the pier that
    /// faces out to sea.
    pub(crate) fn seaward(&self) -> f32 {
        self.out.x.atan2(self.out.y)
    }

    /// The height of the deck of the pier over the water.
    pub(crate) const DECK: f32 = shapes::DECK + 0.06;

    /// The ends of the stair up from the pier: its top on the
    /// Lighthouse's footing, and the place on the pier it comes down
    /// toward.
    fn stair_ends(&self, land: &Land) -> (Vec2, Vec2) {
        (terrace::stair_top(land), self.spot(LANDING, 0.0))
    }

    /// The way up the stair from the pier's deck to its top, a point
    /// in the middle of each tread from the lowest.
    pub(crate) fn stair_way(&self, land: &Land) -> Vec<Vec3> {
        let (top, foot) = self.stair_ends(land);
        let along = (foot - top).normalize_or_zero();
        let deck = land.set.land.water_y + Self::DECK;
        shapes::treads(land, (top, foot), deck)
            .into_iter()
            .rev()
            .map(|(from, to, level)| {
                let p = top + along * (from + to) * 0.5;
                Vec3::new(p.x, level, p.y)
            })
            .collect()
    }

    /// The ground the stair covers: a line from its top to its foot,
    /// and how far it reaches to each side.
    pub(crate) fn stair_ground(
        &self,
        land: &Land,
    ) -> (Vec2, Vec2, f32) {
        let (top, foot) = self.stair_ends(land);
        (top, foot, shapes::STAIR_HALF + 0.3)
    }

    /// The place on the pier where the stair comes down to it.
    pub(crate) fn landing(&self) -> Vec2 {
        self.spot(LANDING, 0.0)
    }

    /// Where the `slot`th of those who wait on the pier stands on
    /// it, in a file from near its head back toward land.
    pub(crate) fn queue(&self, slot: usize) -> Vec2 {
        let along = (shapes::SEAWARD - 4.0 - slot as f32 * 1.3)
            .max(LANDING + 1.2);
        self.spot(along, -0.4)
    }

    /// The pier as the land puts it: on the coast straight out from
    /// the Lighthouse, away from the terrace's middle.
    pub fn of(land: &Land) -> Self {
        let terrace = land.terrace();
        let foot = terrace::lighthouse_at(land);
        let out = (foot - terrace.at).normalize_or(terrace.seaward);
        Self {
            coast: land.coast_from(foot, out),
            out,
        }
    }
}

/// Points a few metres apart on the straight line over the ground
/// from `from` to `to`, at the height a robot stands.
pub(crate) fn overland(
    land: &Land,
    from: Vec2,
    to: Vec2,
) -> Vec<Vec3> {
    let count = (from.distance(to) / 3.0).ceil().max(1.0) as usize;
    (0..=count)
        .map(|k| {
            let p = from.lerp(to, k as f32 / count as f32);
            Vec3::new(p.x, Robot::ground(land, p), p.y)
        })
        .collect()
}

/// Builds the pier, its stair and its boat again whenever the land
/// puts the coast somewhere else.
fn raise(
    mut commands: Commands,
    land: Res<Land>,
    pal: Res<Palette>,
    stock: Res<Stock>,
    mut meshes: ResMut<Assets<Mesh>>,
    standing: Query<Entity, With<Pier>>,
    was: Option<Res<Harbor>>,
) {
    if was.is_some() && !land.is_changed() {
        return;
    }
    let harbor = Harbor::of(&land);
    if was.is_some_and(|was| *was == harbor) {
        return;
    }
    for entity in &standing {
        commands.entity(entity).despawn();
    }
    let water = land.set.land.water_y;
    let coast = harbor.spot(0.0, 0.0);
    let stair = shapes::stair(
        &land,
        &pal,
        harbor.stair_ends(&land),
        water + Harbor::DECK,
    );
    commands.spawn((
        Pier,
        Mesh3d(meshes.add(stair.build())),
        MeshMaterial3d(stock.matte.clone()),
    ));
    commands.spawn((
        Pier,
        Mesh3d(meshes.add(shapes::pier(&pal).build())),
        MeshMaterial3d(stock.matte.clone()),
        Transform::from_xyz(coast.x, water, coast.y)
            .with_rotation(Quat::from_rotation_y(harbor.seaward())),
        Visibility::Inherited,
        children![(
            Boat,
            Mesh3d(
                meshes.add(shapes::boat(&pal, pal.paints[2]).build())
            ),
            MeshMaterial3d(stock.matte.clone()),
            Transform::from_xyz(
                shapes::ALONGSIDE,
                BOAT_REST,
                shapes::MOORED
            ),
        )],
    ));
    commands.insert_resource(harbor);
}
