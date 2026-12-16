//! Boats riding the water: a boat is lifted and leaned as one by the
//! water's waves under it, as a lily pad is, its bow and stern and
//! its two sides each riding the surface where they lie.

use bevy::asset::embedded_asset;
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::shader::ShaderRef;

use crate::ground::{PagesUniform, blank_pages};
use crate::water::{WaterExt, WaterUniform};

pub type BoatMaterial = ExtendedMaterial<StandardMaterial, BoatExt>;

pub(crate) fn plugin(app: &mut App) {
    embedded_asset!(app, "boats.wesl");
    app.add_plugins(MaterialPlugin::<BoatMaterial>::default());
}

/// The water's waves, as [`WaterExt`] has them, and the boat's size,
/// over which it feels them.
#[derive(Asset, AsBindGroup, Reflect, Debug, Clone)]
pub struct BoatExt {
    #[uniform(100)]
    pub water: WaterUniform,
    #[texture(101)]
    #[sampler(102)]
    pub noise: Handle<Image>,
    #[texture(115, dimension = "2d_array", sample_type = "u_int")]
    pub pages: Handle<Image>,
    #[uniform(116)]
    pub pages_at: PagesUniform,
    /// Half the boat's length and half its beam, at the waterline,
    /// and the most it leans each way, as a slope.
    #[uniform(120)]
    pub hull: Vec4,
}

impl BoatExt {
    /// Takes the water's waves from `water`, telling whether they
    /// had changed.
    pub fn follow(&mut self, water: &WaterExt) -> bool {
        let changed = self.water != water.water
            || self.noise != water.noise
            || self.pages != water.pages
            || self.pages_at != water.pages_at;
        if changed {
            self.water = water.water.clone();
            self.noise = water.noise.clone();
            self.pages = water.pages.clone();
            self.pages_at = water.pages_at.clone();
        }
        changed
    }
}

impl MaterialExtension for BoatExt {
    fn vertex_shader() -> ShaderRef {
        "embedded://hamlet_vfx/boats.wesl".into()
    }

    // The water reads the depth the prepass leaves to tell how deep
    // it is, and the prepass would have the boat at rest.
    fn enable_prepass() -> bool {
        false
    }
}

/// A boat's material, its colours in its vertices, half `length`
/// long and half `beam` wide at the waterline, leaning at most
/// `lean`, on still water until the world supplies it with the
/// water's waves.
pub fn material(
    images: &mut Assets<Image>,
    base: StandardMaterial,
    (length, beam, lean): (f32, f32, f32),
) -> BoatMaterial {
    ExtendedMaterial {
        base,
        extension: BoatExt {
            water: WaterUniform::default(),
            noise: Handle::default(),
            pages: images.add(blank_pages()),
            pages_at: PagesUniform::default(),
            hull: Vec4::new(length, beam, lean, 0.0),
        },
    }
}
