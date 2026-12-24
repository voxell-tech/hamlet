//! Falling snow about whatever entity wears [`Snow`], which its owner
//! keeps over the view and scales to the zoom. A world whose
//! [`Density`] is 0 has none.
//!
//! The flakes belong to the world: a view that pans or zooms moves
//! among them. They fall in two layers, each an effect on the GPU
//! that fills a box about the entity. A layer's flakes keep one size
//! while it is seen, a power of two, and as the view zooms from one
//! power to the next one layer fades into the other. A flake the box
//! leaves behind comes back in at its other side.

use std::borrow::Cow;

use bevy::prelude::*;
use bevy::render::RenderPlugin;
use bevy_hanabi::prelude::*;
use bevy_hanabi::{
    BoxedModifier, Gradient, Modifier, ModifierContext,
    RenderContext, ShaderWriter,
};

use crate::{Density, VfxSystems};

/// The flakes born each second in a layer at full density.
const RATE: f32 = 1350.0;
/// The seconds a flake falls for.
const LIFE: f32 = 8.0;
/// The metres about the entity the flakes fall in, and the metres a
/// second they fall, all at a scale of 1.
const REACH: f32 = 64.0;
const FALL: f32 = 3.2;
/// The box's lowest corner and its sides.
const FOOT: Vec3 = Vec3::new(-REACH, -2.0, -REACH);
const SIDES: Vec3 = Vec3::new(2.0 * REACH, 26.0, 2.0 * REACH);
/// The side of a flake, in metres.
const SIZE: f32 = 0.18;
/// The share of the box over which flakes fade at its edges, where
/// they leave it and come back in.
const EDGE: f32 = 0.15;
/// The effect's property that holds [`Drift::by`].
const DRIFT: &str = "drift";
/// The effect's property that holds how much of its layer shows.
const SHOWN: &str = "shown";

/// Flakes are clearest up to the first of these and gone by the
/// second, as shares of the camera's distance to where the snow
/// falls, so the fade looks alike at every zoom.
const CLEAR: f32 = 0.7;
const GONE: f32 = 1.35;
/// Flakes this near the camera are gone, and clear by the second, as
/// shares of the same distance.
const TOUCH: f32 = 0.08;
const NEAR: f32 = 0.25;

/// Moves each flake back by as much as the entity moved, and wraps it
/// into the box. A flake keeps the drift it last saw, so a frame that
/// is not simulated loses nothing. It keeps how much of its layer
/// shows too, for drawing, which cannot read a property.
#[derive(Debug, Clone, Copy, Reflect)]
struct StayPut {
    drift: ExprHandle,
    shown: ExprHandle,
}

impl Modifier for StayPut {
    fn context(&self) -> ModifierContext {
        ModifierContext::Update
    }

    fn attributes(&self) -> Cow<'_, [Attribute]> {
        Cow::Borrowed(&[
            Attribute::POSITION,
            Attribute::F32X3_0,
            Attribute::F32_0,
        ])
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(*self)
    }

    fn apply(
        &self,
        module: &mut Module,
        writer: &mut ShaderWriter,
    ) -> Result<(), ExprError> {
        let drift = writer.eval(module, self.drift)?;
        let shown = writer.eval(module, self.shown)?;
        let seen = Attribute::F32X3_0.name();
        let kept = Attribute::F32_0.name();
        let foot = FOOT.to_wgsl_string();
        let sides = SIDES.to_wgsl_string();
        writer.main_code += &format!(
            "let moved = particle.position - ({drift} - \
             particle.{seen});
            particle.position = {foot}
                + fract((moved - {foot}) / {sides}) * {sides};
            particle.{seen} = {drift};
            particle.{kept} = {shown};
"
        );
        Ok(())
    }
}

/// Fades each flake by how far it is from the camera, at the edges of
/// the box and with its layer.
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
        Cow::Borrowed(&[Attribute::POSITION, Attribute::F32_0])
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
        let (foot, height) = (FOOT.y, SIDES.y);
        let kept = Attribute::F32_0.name();
        context.vertex_code += &format!(
            "let eye = view.world_from_view[3].xyz;
            let flake = transform_position_simulation_to_world(
                particle.position).xyz;
            let middle = transform_position_simulation_to_world(
                vec3<f32>(0.0)).xyz;
            let far = distance(eye, flake) / distance(eye, middle);
            color.a *= 1.0 - smoothstep({CLEAR:?}, {GONE:?}, far);
            color.a *= smoothstep({TOUCH:?}, {NEAR:?}, far);
            color.a *= particle.{kept};
            let aside = length(particle.position.xz) / {REACH:?};
            let up = (particle.position.y - {foot:?}) / {height:?};
            let edge = min(1.0 - aside, min(up, 1.0 - up));
            color.a *= smoothstep(0.0, {EDGE:?}, edge);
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

/// Where snow falls. Its [`Transform`] is the world's: it has no
/// parent.
#[derive(Component, Default)]
#[require(Transform, Visibility)]
pub struct Snow;

/// One of the two layers of a [`Snow`], its child: the one whose
/// scales are the even powers of two, or the odd.
#[derive(Component, Clone, Copy)]
#[require(Transform, Visibility, Drift, EffectProperties)]
enum Layer {
    Even,
    Odd,
}

impl Layer {
    /// The scale of its flakes where the snow's scale is `snow`, and
    /// how much of it shows. It shows nothing where its scale
    /// changes, and the two layers always show one whole between
    /// them.
    fn at(self, snow: f32) -> (f32, f32) {
        let odd = match self {
            Self::Even => 0.0,
            Self::Odd => 1.0,
        };
        let zoom = snow.log2();
        let power = ((zoom - odd) / 2.0).round() * 2.0 + odd;
        (power.exp2(), 1.0 - (zoom - power).abs())
    }
}

/// How far a layer has moved with its snow.
#[derive(Component, Default)]
struct Drift {
    /// Where it last was.
    was: Option<Vec3>,
    /// The way it came, in its flakes' own metres. Whole boxes are
    /// left out, as they change nothing.
    by: Vec3,
}

impl Drift {
    fn follow(&mut self, to: Vec3, scale: f32) {
        let step = to - self.was.replace(to).unwrap_or(to);
        self.by = (self.by + step / scale).rem_euclid(SIDES);
    }
}

pub(crate) fn plugin(app: &mut App) {
    if !app.is_plugin_added::<RenderPlugin>() {
        return;
    }
    app.add_systems(Update, fall.in_set(VfxSystems))
        // Once the entity is where this frame draws it.
        .add_systems(
            PostUpdate,
            drift.before(TransformSystems::Propagate),
        );
}

fn flakes(rate: f32) -> EffectAsset {
    let w = ExprWriter::new();
    let drift = w.add_property(DRIFT, Vec3::ZERO.into());
    let drift = w.prop(drift).expr();
    let shown = w.add_property(SHOWN, 0.0.into());
    let shown = w.prop(shown).expr();
    let seen = SetAttributeModifier::new(Attribute::F32X3_0, drift);
    let place = SetAttributeModifier::new(
        Attribute::POSITION,
        (w.lit(FOOT) + w.rand(VectorType::VEC3F) * w.lit(SIDES))
            .expr(),
    );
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
    .with_simulation_space(SimulationSpace::Local)
    .init(place)
    .init(seen)
    .init(speed)
    .init(age)
    .init(life)
    .update(StayPut { drift, shown })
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
    snows: Query<Entity, Added<Snow>>,
    layers: Query<(Entity, Ref<Layer>)>,
    mut effects: ResMut<Assets<EffectAsset>>,
) {
    for snow in &snows {
        commands
            .entity(snow)
            .with_child(Layer::Even)
            .with_child(Layer::Odd);
    }
    for (entity, layer) in &layers {
        if !(layer.is_added() || density.is_changed()) {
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

/// Sizes each layer to the zoom, and tells its flakes how far the
/// snow has moved and how much of them shows.
fn drift(
    snows: Query<&Transform, (With<Snow>, Without<Layer>)>,
    mut layers: Query<(
        &Layer,
        &ChildOf,
        &mut Transform,
        &mut Drift,
        &mut EffectProperties,
    )>,
) {
    for (layer, of, mut at, mut drift, mut properties) in &mut layers
    {
        let Ok(snow) = snows.get(of.parent()) else {
            continue;
        };
        let (scale, shown) = layer.at(snow.scale.x);
        // The snow's own scale is taken back out.
        at.set_if_neq(Transform::from_scale(Vec3::splat(
            scale / snow.scale.x,
        )));
        if drift.was != Some(snow.translation) {
            drift.follow(snow.translation, scale);
        }
        // Told every frame: Hanabi uploads only what is set anew, and
        // drops what is set before the effect is ready.
        properties.set(DRIFT, drift.by.into());
        properties.set(SHOWN, shown.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drift_counts_moves_in_the_flakes_metres() {
        let mut drift = Drift::default();
        drift.follow(Vec3::new(500.0, 3.0, 0.0), 1.0);
        assert_eq!(drift.by, Vec3::ZERO);
        drift.follow(Vec3::new(510.0, 3.0, 0.0), 2.0);
        assert_eq!(drift.by, Vec3::new(5.0, 0.0, 0.0));
        drift.follow(Vec3::new(510.0, 3.0, -1.0), 1.0);
        assert_eq!(drift.by, Vec3::new(5.0, 0.0, SIDES.z - 1.0));
    }

    #[test]
    fn layers_change_scale_only_unseen() {
        for layer in [Layer::Even, Layer::Odd] {
            let mut last = layer.at(0.25);
            for step in 1..=600 {
                let snow = (step as f32 / 100.0 - 2.0).exp2();
                let now = layer.at(snow);
                if now.0 != last.0 {
                    assert!(now.1.max(last.1) < 0.02);
                }
                last = now;
            }
        }
        for snow in [0.35, 1.0, 1.4, 9.0] {
            let (even, odd) =
                (Layer::Even.at(snow), Layer::Odd.at(snow));
            assert!((even.1 + odd.1 - 1.0).abs() < 1e-5);
        }
    }
}
