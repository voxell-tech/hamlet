//! The world's visual effects: what each one is and how it plays.
//! When and where one is set off is the world's business.

pub mod bloom;
pub mod boats;
pub mod flag;
pub mod grass;
pub mod ground;
pub mod inlay;
pub mod leaves;
pub mod magic;
pub mod mark;
pub mod pads;
pub mod patch;
pub mod snow;
pub mod sparks;
pub mod water;
pub mod wind;

use bevy::prelude::*;
use bevy::shader::load_shader_library;
use hamlet_assets::{File, Tuning, TuningPlugin, designed, follow};

use self::flag::FlagSettings;
use self::grass::GrassSettings;
use self::ground::GroundSettings;
use self::inlay::InlayPlugin;
use self::leaves::LeafSettings;
use self::magic::MagicSettings;
use self::pads::PadSettings;
use self::sparks::SparkSettings;
use self::water::WaterSettings;
use self::wind::{WindChoice, WindSettings};

/// Every effect. Insert [`Tints`] before adding it.
pub struct VfxPlugin;

impl Plugin for VfxPlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<InlayPlugin>() {
            app.add_plugins(InlayPlugin);
        }
        app.add_plugins((
            TuningPlugin::<VfxTuning>::default(),
            sparks::plugin,
            snow::plugin,
            magic::plugin,
            mark::plugin,
            wind::plugin,
            flag::plugin,
            ground::plugin,
            water::plugin,
            leaves::plugin,
            grass::plugin,
            pads::plugin,
            boats::plugin,
            bloom::plugin,
        ))
        .init_resource::<Now>()
        .init_resource::<NowOffset>();
        load_shader_library!(app, "clock.wesl");
    }
}

/// The effects' systems. An effect set off before these plays in
/// the same frame.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct VfxSystems;

/// The time the effects play against, in seconds. Whoever keeps the
/// scene's clock sets it.
#[derive(Resource, Default, Clone, Copy)]
pub struct Now(pub f32);

/// How far [`Now`] is ahead of the view's time in the shaders, which
/// `scene_time` in `clock.wesl` adds it to. Whoever sets [`Now`] sets
/// it, through [`NowOffset::follow`], so that it moves only when the
/// two clocks part: a material holding it need not change each frame.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub struct NowOffset(pub f32);

impl NowOffset {
    /// The least the two clocks part by, in seconds, before it moves.
    const SLACK: f32 = 1e-3;

    /// Follows [`Now`] being `now` while the shaders' time is
    /// `shaders`.
    pub fn follow(&mut self, now: f32, shaders: f32) {
        let next = now - shaders;
        if (next - self.0).abs() > Self::SLACK {
            self.0 = next;
        }
    }
}

/// The share of the particles asked for that are made. At 0 there
/// are none.
#[derive(Resource, Clone, Copy, PartialEq)]
pub struct Density(pub f32);

impl Default for Density {
    fn default() -> Self {
        Self(1.0)
    }
}

/// The colours the effects glow in, in linear RGB.
#[derive(Resource, Clone, Copy, PartialEq)]
pub struct Tints {
    pub ember: Vec3,
    pub firefly: Vec3,
    pub rune: Vec3,
    pub wind: Vec3,
}

/// The effects' tuning, as `assets/vfx.toml` has it.
#[derive(Asset, TypePath, Clone, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct VfxTuning {
    pub sparks: SparkSettings,
    pub magic: MagicSettings,
    pub wind: WindSettings,
    pub wind_choice: WindChoice,
    pub flag: FlagSettings,
    pub ground: GroundSettings,
    pub water: WaterSettings,
    pub leaves: LeafSettings,
    pub grass: GrassSettings,
    pub pads: PadSettings,
}

impl Tuning for VfxTuning {
    const FILE: File = hamlet_assets::VFX;

    fn apply(&self, was: &Self, world: &mut World) {
        follow(world, &was.sparks, &self.sparks);
        follow(world, &was.magic, &self.magic);
        follow(world, &was.wind, &self.wind);
        follow(world, &was.wind_choice, &self.wind_choice);
        follow(world, &was.flag, &self.flag);
        follow(world, &was.ground, &self.ground);
        follow(world, &was.water, &self.water);
        follow(world, &was.leaves, &self.leaves);
        follow(world, &was.grass, &self.grass);
        follow(world, &was.pads, &self.pads);
    }
}

designed!(VfxTuning {
    SparkSettings => sparks,
    MagicSettings => magic,
    WindSettings => wind,
    WindChoice => wind_choice,
    FlagSettings => flag,
    GroundSettings => ground,
    WaterSettings => water,
    LeafSettings => leaves,
    GrassSettings => grass,
    PadSettings => pads,
});
