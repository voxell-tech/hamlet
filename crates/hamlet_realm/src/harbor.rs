//! The harbor: the Lighthouse on its plinth at the head of the cove
//! cut into the cliff, and the pier out along the cove to sea from
//! its plinth with a boat moored at it. Newcomers wait on the pier,
//! and one let in walks up the ramp about the Lighthouse and off its
//! landing onto the terrace.

mod shapes;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use hamlet_vfx::NowOffset;
use hamlet_vfx::boats::{self, BoatMaterial};
use hamlet_vfx::flag::{
    FlagMaterial, FlagSettings, Waving, cloth, flag,
};

use crate::generator::Robot;
use crate::generator::land::Land;
use crate::palette::Palette;
use crate::terrace::{Glass, LANDING, Lighthouse, PLINTH, Spiral};
use crate::{RealmSystems, Stock};

/// How far the Lighthouse's platform stands over the terrace.
const PLATFORM_LIFT: f32 = 0.3;

/// The banners over the pier: how long and tall each is, and its
/// colours in turn, from the livery.
const BANNER: Vec2 = Vec2::new(1.5, 0.75);
const BANNER_COLOURS: [[usize; 2]; 2] = [[2, 6], [4, 6]];

pub(crate) fn plugin(app: &mut App) {
    app.add_systems(Startup, paint)
        .add_systems(Update, raise.in_set(RealmSystems::Act));
}

/// The most a boat leans with the waves under it, as a slope.
const BOAT_LEAN: f32 = 0.12;

/// The boats' material, which rides them on the water's waves as the
/// lily pads ride, its colours in the boats' vertices.
#[derive(Resource, Clone)]
pub(crate) struct BoatPaint(pub(crate) Handle<BoatMaterial>);

/// Makes the boats' material, where the world draws boats riding the
/// waves; without it a boat lies still in the plain matte.
fn paint(
    mut commands: Commands,
    images: Option<ResMut<Assets<Image>>>,
    materials: Option<ResMut<Assets<BoatMaterial>>>,
) {
    let (Some(mut images), Some(mut materials)) = (images, materials)
    else {
        return;
    };
    let (length, beam) = shapes::HULL;
    commands.insert_resource(BoatPaint(materials.add(
        boats::material(
            &mut images,
            StandardMaterial {
                perceptual_roughness: 0.92,
                reflectance: 0.18,
                ..default()
            },
            (length, beam, BOAT_LEAN),
        ),
    )));
}

/// The pier. Its +Z points out to sea from the Lighthouse's middle.
#[derive(Component, Clone, Copy, Debug)]
pub struct Pier;

/// The boat moored at the pier.
#[derive(Component, Clone, Copy, Debug)]
pub struct Boat;

/// Where the harbor lies: the Lighthouse's middle, at the head of the
/// cove, and the way out along the cove to sea.
#[derive(Resource, Clone, Copy, PartialEq, Debug)]
pub struct Harbor {
    tower: Vec2,
    out: Vec2,
}

impl Harbor {
    /// The place on the pier that lies `along` metres to sea of the
    /// Lighthouse's middle and `across` to the right of the pier's
    /// middle, looking out to sea.
    pub fn spot(&self, along: f32, across: f32) -> Vec2 {
        self.tower
            + self.out * along
            + Vec2::new(self.out.y, -self.out.x) * across
    }

    /// The middle of the Lighthouse.
    pub fn tower(&self) -> Vec2 {
        self.tower
    }

    /// The turn about the vertical of something on the pier that
    /// faces out to sea.
    pub(crate) fn seaward(&self) -> f32 {
        self.out.x.atan2(self.out.y)
    }

    /// The height of the deck of the pier over the water, which the
    /// Lighthouse's plinth is level with.
    pub(crate) const DECK: f32 = shapes::DECK + 0.06;

    /// The height of the pier's deck and the plinth's top.
    pub(crate) fn deck(land: &Land) -> f32 {
        land.set.land.water_y + Self::DECK
    }

    /// The walkway about the Lighthouse, from its plinth up to the
    /// platform, which stands a step over the terrace.
    pub(crate) fn spiral(land: &Land) -> Spiral {
        Spiral::new(
            land.terrace().y + PLATFORM_LIFT - Self::deck(land),
        )
    }

    /// The ground the Lighthouse's platform covers, kept clear of
    /// grass: a line from its inner edge back to its outer one, and
    /// how far it reaches to each side.
    pub(crate) fn platform_ground(&self) -> (Vec2, Vec2, f32) {
        (
            self.tower - self.out * 3.0,
            self.tower - self.out * (LANDING - 1.5),
            5.0,
        )
    }

    /// The Lighthouse's place: its middle at the top of its plinth,
    /// turned to face out to sea.
    pub(crate) fn lighthouse(&self, land: &Land) -> Transform {
        Transform::from_xyz(
            self.tower.x,
            Self::deck(land),
            self.tower.y,
        )
        .with_rotation(Quat::from_rotation_y(self.seaward()))
    }

    /// The way on foot up from the pier: onto the plinth, up the ramp
    /// about the Lighthouse, and off its landing onto the terrace.
    pub(crate) fn way_up(&self, land: &Land) -> Vec<Vec3> {
        let spiral = Self::spiral(land);
        let place = self.lighthouse(land);
        let mut way = vec![
            place.transform_point(Vec3::Z * (PLINTH + 0.8)),
            place.transform_point(spiral.foot()),
        ];
        way.extend(
            spiral
                .way()
                .into_iter()
                .map(|p| place.transform_point(p)),
        );
        let top = spiral.off();
        way.extend([
            place.transform_point(top),
            place.transform_point(Vec3::new(
                0.0,
                top.y,
                0.9 - LANDING,
            )),
        ]);
        way
    }

    /// Where the Lighthouse's landing meets the terrace.
    pub(crate) fn landing(&self) -> Vec2 {
        self.tower - self.out * LANDING
    }

    /// Where the `slot`th of those who wait on the pier stands on
    /// it, in a file from near its head back toward land.
    pub(crate) fn queue(&self, slot: usize) -> Vec2 {
        let along = (shapes::SEAWARD - 4.0 - slot as f32 * 1.3)
            .max(shapes::START + 2.0);
        self.spot(along, -0.4)
    }

    /// The harbor as the land puts it, in its cove.
    pub fn of(land: &Land) -> Self {
        let cove = land.cove();
        Self {
            tower: cove.at,
            out: cove.out,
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

/// Builds the pier and the boat again, and moves the Lighthouse,
/// whenever the land puts the cove somewhere else.
#[expect(
    clippy::too_many_arguments,
    reason = "a system takes what it reads and writes"
)]
fn raise(
    mut commands: Commands,
    land: Res<Land>,
    pal: Res<Palette>,
    stock: Res<Stock>,
    paint: Option<Res<BoatPaint>>,
    glass: Option<Res<Glass>>,
    (waving, flags, flag_set, offset): (
        Option<ResMut<Waving>>,
        Option<ResMut<Assets<FlagMaterial>>>,
        Option<Res<FlagSettings>>,
        Option<Res<NowOffset>>,
    ),
    mut meshes: ResMut<Assets<Mesh>>,
    mut lighthouses: Query<&mut Transform, With<Lighthouse>>,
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
    let place = harbor.lighthouse(&land);
    for mut at in &mut lighthouses {
        at.set_if_neq(place);
    }
    let pier = commands
        .spawn((
            Pier,
            Mesh3d(meshes.add(shapes::pier(&pal).build())),
            MeshMaterial3d(stock.matte.clone()),
            Transform::from_xyz(
                harbor.tower.x,
                land.set.land.water_y,
                harbor.tower.y,
            )
            .with_rotation(Quat::from_rotation_y(harbor.seaward())),
            Visibility::Inherited,
        ))
        .id();
    // The arch, the lamp posts and the rest that welcome a newcomer,
    // their lanterns glowing after dark.
    let (welcome, lamps) = shapes::welcome(&pal);
    commands.spawn((
        Mesh3d(meshes.add(welcome.build())),
        MeshMaterial3d(stock.matte.clone()),
        ChildOf(pier),
    ));
    if let Some(glass) = &glass {
        commands.spawn((
            Mesh3d(meshes.add(lamps.build())),
            MeshMaterial3d(glass.windows.clone()),
            NotShadowCaster,
            ChildOf(pier),
        ));
    }
    // The banners, flying from their poles.
    if let (
        Some(mut waving),
        Some(mut flags),
        Some(set),
        Some(offset),
    ) = (waving, flags, flag_set, offset)
    {
        for ((along, across), colours) in
            shapes::BANNERS.into_iter().zip(BANNER_COLOURS)
        {
            let colours = colours.map(|k| pal.livery[k]);
            let mesh =
                meshes.add(cloth(&set, BANNER.x, BANNER.y, &colours));
            commands.spawn((
                flag(
                    &mut waving,
                    &mut flags,
                    &set,
                    *offset,
                    mesh,
                    BANNER.x,
                ),
                Transform::from_xyz(
                    across,
                    shapes::BANNER_HIGH,
                    along,
                ),
                ChildOf(pier),
            ));
        }
    }
    let boat = commands
        .spawn((
            Boat,
            Mesh3d(
                meshes.add(shapes::boat(&pal, pal.paints[2]).build()),
            ),
            Transform::from_xyz(
                shapes::ALONGSIDE,
                0.0,
                shapes::MOORED,
            ),
            ChildOf(pier),
        ))
        .id();
    if let Some(paint) = paint {
        commands
            .entity(boat)
            .insert(MeshMaterial3d(paint.0.clone()));
    } else {
        commands
            .entity(boat)
            .insert(MeshMaterial3d(stock.matte.clone()));
    }
    commands.insert_resource(harbor);
}
