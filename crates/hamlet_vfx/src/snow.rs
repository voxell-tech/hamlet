//! Falling snow: one effect on the GPU about whatever entity wears
//! [`Snow`], which its owner keeps over the view. A world whose
//! [`Density`] is 0 has none.

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy_hanabi::Gradient;
use bevy_hanabi::prelude::*;

use crate::{Density, VfxSystems};

/// The flakes born each second at full density.
const RATE: f32 = 600.0;
/// The seconds a flake falls for.
const LIFE: f32 = 8.0;
/// The metres about the entity the flakes fall in, the height they
/// start at and the metres a second they fall, all at a scale of 1.
const REACH: f32 = 48.0;
const HEIGHT: f32 = 24.0;
const FALL: f32 = 3.2;
/// The side of a flake, in metres.
const SIZE: f32 = 0.18;

/// Where snow falls.
#[derive(Component, Default)]
#[require(Transform, Visibility)]
pub struct Snow;

pub(crate) fn plugin(app: &mut App) {
    if !app.is_plugin_added::<RenderPlugin>() {
        return;
    }
    app.add_systems(Update, fall.in_set(VfxSystems));
}

fn flakes(rate: f32) -> EffectAsset {
    let w = ExprWriter::new();
    let place = SetPositionCircleModifier {
        center: w.lit(Vec3::Y * HEIGHT).expr(),
        axis: w.lit(Vec3::Y).expr(),
        radius: w.lit(REACH).expr(),
        dimension: ShapeDimension::Volume,
    };
    let sway = (w.rand(VectorType::VEC3F) - w.lit(0.5))
        * w.lit(Vec3::new(1.4, 0.6, 1.4));
    let speed = SetAttributeModifier::new(
        Attribute::VELOCITY,
        (sway - w.lit(Vec3::Y * FALL)).expr(),
    );
    let age =
        SetAttributeModifier::new(Attribute::AGE, w.lit(0.0).expr());
    let life = SetAttributeModifier::new(
        Attribute::LIFETIME,
        w.lit(LIFE * 0.8).uniform(w.lit(LIFE)).expr(),
    );
    let mut colour = Gradient::<Vec4>::new();
    colour.add_key(0.0, Vec4::new(1.0, 1.0, 1.0, 0.0));
    colour.add_key(0.15, Vec4::new(1.0, 1.0, 1.0, 0.9));
    colour.add_key(0.85, Vec4::new(1.0, 1.0, 1.0, 0.9));
    colour.add_key(1.0, Vec4::new(1.0, 1.0, 1.0, 0.0));
    let mut module = w.finish();
    let round = RoundModifier::ellipse(&mut module);
    EffectAsset::new(
        (rate * LIFE).ceil() as u32 + 16,
        SpawnerSettings::rate(rate.into()),
        module,
    )
    .with_name("snow")
    .with_simulation_space(SimulationSpace::Local)
    .init(place)
    .init(speed)
    .init(age)
    .init(life)
    .render(ColorOverLifetimeModifier {
        gradient: colour,
        blend: ColorBlendMode::Overwrite,
        mask: ColorBlendMask::RGBA,
    })
    .render(SizeOverLifetimeModifier {
        gradient: Gradient::constant(Vec3::splat(SIZE)),
        screen_space_size: false,
    })
    .render(OrientModifier::new(OrientMode::FaceCameraPosition))
    .render(round)
}

fn fall(
    mut commands: Commands,
    density: Res<Density>,
    snows: Query<(Entity, Ref<Snow>)>,
    mut effects: ResMut<Assets<EffectAsset>>,
) {
    for (entity, snow) in &snows {
        if !(snow.is_added() || density.is_changed()) {
            continue;
        }
        let mut entity = commands.entity(entity);
        if density.0 > 0.0 {
            let effect = effects.add(flakes(RATE * density.0));
            entity.insert(ParticleEffect::new(effect));
        } else {
            entity.remove::<ParticleEffect>();
        }
    }
}
