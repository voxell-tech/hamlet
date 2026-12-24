//! Falling snow: one effect on the GPU about whatever entity wears
//! [`Snow`], which its owner keeps over the view. The flakes fall in
//! the world, so a view that moves passes among them. A world whose
//! [`Density`] is 0 has none.

use std::borrow::Cow;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy_hanabi::prelude::*;
use bevy_hanabi::{
    BoxedModifier, Gradient, Modifier, ModifierContext,
    RenderContext, ShaderWriter,
};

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
/// The camera's distance at which the entity's scale is 1, and the
/// least that scale is, as its owner sets it.
const VIEW: f32 = 80.0;
const LEAST: f32 = 0.35;

/// Flakes are clearest up to the first of these and gone by the
/// second, as shares of the camera's distance to where the snow
/// falls, so the fade looks alike at every zoom.
const CLEAR: f32 = 0.7;
const GONE: f32 = 1.35;

/// Brings a flake left behind by the entity back in at the other
/// side, so the snow covers wherever it goes while each flake stays
/// where it is in the world.
#[derive(Debug, Clone, Copy, Reflect)]
struct Wrap;

impl Modifier for Wrap {
    fn context(&self) -> ModifierContext {
        ModifierContext::Update
    }

    fn attributes(&self) -> Cow<'_, [Attribute]> {
        Cow::Borrowed(&[Attribute::POSITION])
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(*self)
    }

    fn apply(
        &self,
        _: &mut Module,
        writer: &mut ShaderWriter,
    ) -> Result<(), ExprError> {
        let side = 2.0 * REACH;
        // The emitter's transform is stored by rows, and is never
        // turned.
        writer.main_code += &format!(
            "let rows = spawners[spawner_index].transform;
            let centre = vec2<f32>(rows[0].w, rows[2].w);
            let side = {side:?} * length(rows[0].xyz);
            let off = (particle.position.xz - centre) / side + 0.5;
            let wrapped = centre + (fract(off) - 0.5) * side;
            particle.position.x = wrapped.x;
            particle.position.z = wrapped.y;
"
        );
        Ok(())
    }
}

/// Fades each flake by how far it is from the camera, and sizes it to
/// the zoom.
#[derive(Debug, Clone, Copy, Reflect)]
struct FadeAway;

impl Modifier for FadeAway {
    fn context(&self) -> ModifierContext {
        ModifierContext::Render
    }

    fn as_render(&self) -> Option<&dyn RenderModifier> {
        Some(self)
    }

    fn as_render_mut(&mut self) -> Option<&mut dyn RenderModifier> {
        Some(self)
    }

    fn into_boxed_render(
        self: Box<Self>,
    ) -> Option<Box<dyn RenderModifier>> {
        Some(self)
    }

    fn attributes(&self) -> Cow<'_, [Attribute]> {
        Cow::Borrowed(&[Attribute::POSITION])
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(*self)
    }

    fn apply(
        &self,
        _: &mut Module,
        writer: &mut ShaderWriter,
    ) -> Result<(), ExprError> {
        Err(ExprError::InvalidModifierContext(
            writer.modifier_context(),
            ModifierContext::Render,
            "",
        ))
    }
}

impl RenderModifier for FadeAway {
    fn apply_render(
        &self,
        _: &mut Module,
        context: &mut RenderContext,
    ) -> Result<(), ExprError> {
        // `reach` is how far along the camera's sight the ground is.
        context.vertex_code += &format!(
            "let eye = view.world_from_view[3].xyz;
            let flake = transform_position_simulation_to_world(
                particle.position).xyz;
            let reach = eye.y / max(view.world_from_view[2].y, 0.05);
            let far = distance(eye, flake) / reach;
            color.a *= 1.0 - smoothstep({CLEAR:?}, {GONE:?}, far);
            size *= max(reach / {VIEW:?}, {LEAST:?});
"
        );
        Ok(())
    }

    fn boxed_render_clone(&self) -> Box<dyn RenderModifier> {
        Box::new(*self)
    }

    fn as_modifier(&self) -> &dyn Modifier {
        self
    }
}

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
    colour.add_key(0.15, Vec4::new(1.0, 1.0, 1.0, 0.32));
    colour.add_key(0.85, Vec4::new(1.0, 1.0, 1.0, 0.32));
    colour.add_key(1.0, Vec4::new(1.0, 1.0, 1.0, 0.0));
    let mut module = w.finish();
    let round = RoundModifier::ellipse(&mut module);
    EffectAsset::new(
        (rate * LIFE).ceil() as u32 + 16,
        SpawnerSettings::rate(rate.into()),
        module,
    )
    .with_name("snow")
    .with_simulation_space(SimulationSpace::Global)
    .init(place)
    .init(speed)
    .init(age)
    .init(life)
    .update(Wrap)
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
    .render(FadeAway)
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
            // A spawner keeps the rate it started with.
            entity
                .remove::<EffectSpawner>()
                .insert(ParticleEffect::new(effect));
        } else {
            entity.remove::<ParticleEffect>();
        }
    }
}
