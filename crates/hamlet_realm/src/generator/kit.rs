//! The meshes and materials everything of a kind shares.

use bevy::light::NotShadowCaster;
use bevy::pbr::ExtendedMaterial;
use bevy::prelude::*;
use bevy::render::renderer::RenderDevice;
use bevy::render::settings::WgpuFeatures;
use hamlet_vfx::boats::BoatMaterial;
use hamlet_vfx::grass::GrassSettings;
use hamlet_vfx::ground::{self, GroundMaterial, GroundSettings};
use hamlet_vfx::inlay::{InlayExt, InlayMaterial, InlayUniform};
use hamlet_vfx::leaves::{LeafMaterial, LeafView, Leaves};
use hamlet_vfx::pads::{self, PadMaterial, PadSettings};
use hamlet_vfx::patch;
use hamlet_vfx::water::{
    self, WaterMaterial, WaterSettings, WaterUniform,
};

use super::flora::plants::{PAD_KINDS, pad_mesh};
use super::land::Land;
use super::loading::Bed;
use super::{Tally, traffic, yard};
use crate::harbor::BoatPaint;
use crate::keeper::KeeperState;
use crate::lantern::lantern_glass;
use crate::palette::Palette;
use crate::sky::{Quality, SkySettings};
use crate::{Sky, Stock};

/// Handles shared by everything of a kind, so the renderer can batch
/// them.
#[derive(Resource)]
pub(super) struct Kit {
    pub(super) matte: Handle<StandardMaterial>,
    /// The ground's patches: matte, with bumps in its light, raised
    /// to the land by its shader.
    pub(super) ground: Handle<GroundMaterial>,
    pub(super) windows: Handle<StandardMaterial>,
    /// One lantern material per state, in the order of
    /// [`KeeperState::ALL`].
    pub(super) lamps: [Handle<StandardMaterial>; 5],
    pub(super) lamp_glass: Handle<Mesh>,
    /// The wheel of a yard's engine and a ring of its steam.
    pub(super) wheel: Handle<Mesh>,
    pub(super) ring: Handle<Mesh>,
    /// A yard's desk with its rack and stool, and its engine.
    pub(super) desk: Handle<Mesh>,
    pub(super) engine: Handle<Mesh>,
    /// The cart of the roads between towns.
    pub(super) cart: Handle<Mesh>,
    /// The water: the sea, the rivers and every pool.
    pub(super) water: Handle<WaterMaterial>,
    /// The grid each patch of the ground and of the sea is drawn in.
    pub(super) patch: Handle<Mesh>,
    /// One quad, for each patch of the sea far enough off to lie
    /// flat.
    pub(super) flat_patch: Handle<Mesh>,
    pub(super) trees: Vec<Handle<Mesh>>,
    /// The leaves of a tree drawn alone, and of many in one mesh.
    pub(super) leaves: Handle<LeafMaterial>,
    pub(super) still_leaves: Handle<LeafMaterial>,
    /// The lily pads, riding the water's waves, and a mesh for each
    /// of [`PAD_KINDS`].
    pub(super) pad: Handle<PadMaterial>,
    pub(super) pads: Vec<Handle<Mesh>>,
    pub(super) groove: Handle<InlayMaterial>,
}

pub(super) fn state_index(state: KeeperState) -> usize {
    KeeperState::ALL
        .iter()
        .position(|&s| s == state)
        .unwrap_or(0)
}

pub(super) fn setup(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut inlays: ResMut<Assets<InlayMaterial>>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
    mut images: ResMut<Assets<Image>>,
    land: Res<Land>,
    pal: Res<Palette>,
    stock: Res<Stock>,
    bumps: Res<GroundSettings>,
    flow: Res<WaterSettings>,
    leaves: Res<Leaves>,
    mut pad_materials: ResMut<Assets<PadMaterial>>,
    device: Option<Res<RenderDevice>>,
) {
    let ground = grounds.add(ground::material(
        &mut images,
        &bumps,
        land.soil(),
        materials.get(&stock.matte).cloned().unwrap_or_default(),
    ));
    let lamps = KeeperState::ALL.map(|_| {
        materials.add(StandardMaterial {
            base_color: pal.glass_lit,
            perceptual_roughness: 0.4,
            ..default()
        })
    });
    let groove = inlays.add(ExtendedMaterial {
        base: StandardMaterial {
            perceptual_roughness: 0.85,
            ..default()
        },
        extension: InlayExt::new(
            InlayUniform::default(),
            pal.bed,
            pal.pewter,
        ),
    });

    // One surface of water about the camera, for the sea, the rivers
    // and every pool: wherever the ground dips under it, it shows. It
    // is drawn in patches, which the loading lays. Its reflection is
    // walked by squares of pixels together where the GPU can share
    // values between them.
    let quads = device.is_some_and(|d| {
        d.features().contains(WgpuFeatures::SUBGROUP)
    });
    let water =
        waters.add(water::material(&mut images, &flow, quads));
    let plane = meshes.add(Plane3d::new(Vec3::Y, Vec2::ONE).mesh());
    let patch = meshes.add(patch::grid(patch::QUADS));
    let flat_patch = meshes.add(patch::grid(1));
    // The deep sea's floor under it, where the ground has yet to
    // come and all about the islands.
    commands.spawn((
        Bed,
        Mesh3d(plane),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::LinearRgba(LinearRgba::from_vec3(
                pal.water_shade * 0.5,
            )),
            perceptual_roughness: 0.92,
            reflectance: 0.18,
            ..default()
        })),
        Transform::from_xyz(0.0, land.set.land.water_y, 0.0),
        NotShadowCaster,
    ));

    commands.init_resource::<Tally>();

    commands.insert_resource(Kit {
        matte: stock.matte.clone(),
        ground,
        windows: stock.windows.clone(),
        lamps,
        lamp_glass: meshes.add(lantern_glass(0.075, 0.17)),
        wheel: meshes.add(yard::wheel(&land.pal).build()),
        ring: meshes.add(yard::ring().build()),
        desk: meshes
            .add(yard::desk(&land.pal, &land.set.yard).build()),
        engine: meshes
            .add(yard::engine(&land.pal, &land.set.yard).build()),
        cart: meshes.add(traffic::cart(&land.pal).build()),
        water,
        patch,
        flat_patch,
        trees: stock.trees.clone(),
        leaves: leaves.sway.clone(),
        still_leaves: leaves.still.clone(),
        pad: pad_materials
            .add(pads::material(&mut images, leaves.strokes.clone())),
        pads: (0..PAD_KINDS)
            .map(|kind| meshes.add(pad_mesh(&pal, kind)))
            .collect(),
        groove,
    });
}

/// Gives the lily pads and the boats the water's waves, so they ride
/// them, and tells the pads how far into the night it is, so they
/// glow.
pub(super) fn float_pads(
    kit: Res<Kit>,
    waters: Res<Assets<WaterMaterial>>,
    set: Res<PadSettings>,
    grass: Res<GrassSettings>,
    view: Res<LeafView>,
    boat: Option<Res<BoatPaint>>,
    boats: Option<ResMut<Assets<BoatMaterial>>>,
    mut pads: ResMut<Assets<PadMaterial>>,
) {
    let Some(water) = waters.get(&kit.water) else {
        return;
    };
    if let (Some(boat), Some(mut boats)) = (boat, boats)
        && let Some(paint) = boats.get(&boat.0)
    {
        let mut next = paint.extension.clone();
        if next.follow(&water.extension)
            && let Some(mut paint) = boats.get_mut(&boat.0)
        {
            paint.extension = next;
        }
    }
    let Some(pad) = pads.get(&kit.pad) else {
        return;
    };
    let mut next = pad.extension.clone();
    let rode = next.follow(&water.extension);
    let glow = set.glow(&grass, view.night);
    if (rode || next.glow != glow)
        && let Some(mut pad) = pads.get_mut(&kit.pad)
    {
        next.glow = glow;
        pad.extension = next;
    }
}

/// Paints the ground as the land has it, and the water as its
/// settings, the sky and the quality have it, keeping the wind and
/// the time.
pub(super) fn repaint(
    land: Res<Land>,
    flow: Res<WaterSettings>,
    sky: Res<Sky>,
    quality: Res<Quality>,
    kit: Res<Kit>,
    mut grounds: ResMut<Assets<GroundMaterial>>,
    mut waters: ResMut<Assets<WaterMaterial>>,
) {
    // `get_mut` alone marks a material changed, so only one that
    // differs is taken.
    let soil = land.soil();
    if grounds
        .get(&kit.ground)
        .is_some_and(|ground| ground.extension.soil != soil)
        && let Some(mut ground) = grounds.get_mut(&kit.ground)
    {
        ground.extension.soil = soil;
    }
    let Some(now) =
        waters.get(&kit.water).map(|w| w.extension.water.clone())
    else {
        return;
    };
    let fresh = WaterUniform::new(&flow);
    let uniform = WaterUniform {
        time: now.time,
        wind: now.wind,
        sky: LinearRgba::from(sky.look.haze)
            .to_vec3()
            .extend(flow.mirror),
        foam: fresh.foam.with_z(quality.mirror()),
        ..fresh
    };
    if now != uniform
        && let Some(mut water) = waters.get_mut(&kit.water)
    {
        water.extension.water = uniform;
    }
}

/// Tells the leaves how far into the night it is.
pub(super) fn tell_leaves(
    sky: Res<Sky>,
    set: Res<SkySettings>,
    mut leaves: ResMut<LeafView>,
) {
    leaves.set_if_neq(LeafView {
        night: 1.0 - set.daylight(sky.hour),
    });
}
