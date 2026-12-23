//! The camera, the two lights and the look of the hour: the same in
//! every world.

pub mod page;

use std::f32::consts::PI;

use bevy::anti_alias::smaa::Smaa;
use bevy::asset::RenderAssetUsages;
use bevy::core_pipeline::core_3d::CORE_3D_DEPTH_FORMAT;
use bevy::core_pipeline::prepass::DepthPrepass;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{
    ImageAddressMode, ImageSampler, ImageSamplerDescriptor,
};
use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::cluster::GlobalClusterSettings;
use bevy::light::{
    Atmosphere, CascadeShadowConfig, DirectionalLightShadowMap,
    FogVolume, PointLightShadowMap, ShadowFilteringMethod,
    VolumetricFog, VolumetricLight,
};
use bevy::pbr::{
    AtmosphereSettings, ScreenSpaceAmbientOcclusion,
    ScreenSpaceTransmission,
};
use bevy::prelude::*;
use bevy::render::render_resource::{
    Extent3d, TextureDimension, TextureFormat,
};
use bevy::render::renderer::RenderAdapter;
use bevy::render::view::{
    ColorGrading, ColorGradingGlobal, NoIndirectDrawing,
};
use hamlet_core::assets::tint;
use hamlet_core::remember::RememberAppExt;
use hamlet_vfx::bloom::Bloom;
use hamlet_vfx::inlay::{self, EMBER, InlayPlugin};
use hamlet_vfx::wind::WindChoice;

use super::palette::Palette;
use super::{Clock, Stage, Step, Stock};

/// The camera, its lights and the look of the hour. Add it after
/// `settings::plugin` and `palette::plugin`.
pub fn plugin(app: &mut App) {
    app.add_plugins(InlayPlugin)
        .init_resource::<Looks>()
        .init_resource::<CameraSettings>()
        .init_resource::<SkySettings>()
        // As the Sight page leaves them.
        .remember::<Quality>("quality")
        .remember::<VolumetricFogSettings>("volumetric_fog")
        .remember::<DistanceFogSettings>("distance_fog")
        .remember::<WindChoice>("wind")
        .init_resource::<Hour>()
        .init_resource::<North>()
        .init_state::<DayPart>()
        .add_computed_state::<Dark>()
        .add_computed_state::<LowSun>()
        .add_systems(Startup, (spawn, cluster_lights))
        .add_systems(
            Update,
            (
                tell.in_set(Step::Clock),
                (
                    (light, light_windows)
                        .run_if(resource_changed::<Sky>),
                    dim_fill.after(light).run_if(
                        |sky: Res<Sky>,
                         fog: Res<VolumetricFogSettings>,
                         quality: Res<Quality>| {
                            sky.is_changed()
                                || fog.is_changed()
                                || quality.is_changed()
                        },
                    ),
                    (occlude, sky_dome)
                        .run_if(resource_changed::<SkySettings>),
                    spend.run_if(resource_changed::<Quality>),
                    fit_shadows,
                    fit_samples,
                    (raise_fog, fit_fog)
                        .chain()
                        .run_if(
                            |fog: Res<VolumetricFogSettings>,
                             quality: Res<Quality>,
                             sky: Res<Sky>| {
                                fog.is_changed()
                                    || quality.is_changed()
                                    || sky.is_changed()
                            },
                        ),
                    lay_fog,
                )
                    .in_set(Step::Scene),
            ),
        );
    let world = app.world_mut();
    let sky = Sky::at(
        world.resource::<Looks>(),
        world.resource::<SkySettings>(),
        world.resource::<SkySettings>().held(false),
        North(0.0),
    );
    world.insert_resource(sky);
    let size = world.resource::<CameraSettings>().shadow_map;
    world.insert_resource(DirectionalLightShadowMap { size });
    // The engine always keeps a cube of this size, and no lamp here
    // casts shadows.
    world.insert_resource(PointLightShadowMap { size: 1 });
}

/// One time of day: lights, sky and how strongly the fittings burn.
#[derive(Clone, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Look {
    #[serde(with = "tint")]
    pub sun: Color,
    pub sun_lux: f32,
    /// The direction the key light travels. A moving sun goes round
    /// through the day's, which is where it stands highest, and the
    /// moon goes opposite it.
    pub sun_dir: Vec3,
    #[serde(with = "tint")]
    pub fill: Color,
    pub fill_lux: f32,
    #[serde(with = "tint")]
    pub ambient: Color,
    pub ambient_nits: f32,
    #[serde(with = "tint")]
    pub haze: Color,
    pub saturation: f32,
    pub exposure: f32,
    /// Lumens of a lantern's spill at full strength.
    pub lantern_lumens: f32,
    /// Emissive strength of candle fittings: lamps at rest and the
    /// windows.
    pub candle: f32,
    /// Strength of the soft wash beside a lit groove.
    pub wash: f32,
    /// Multiplies the groove's light. Above 1 by day, where it
    /// competes with sunlit ground.
    pub inlay_gain: f32,
}

/// The look of day and of night.
#[derive(Resource, Clone, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Looks {
    pub day: Look,
    pub night: Look,
    /// The share of a groove's bed that is the light strip.
    pub strip_share: f32,
    /// Seconds for the trace behind a mote to fade to half.
    pub trace_half_life: f32,
}

fn mix(a: Color, b: Color, k: f32) -> Color {
    Color::from(Oklaba::from(a).mix(&Oklaba::from(b), k))
}

impl Look {
    /// This look, `k` of the way to `to`. The key light's direction
    /// stays its own.
    pub fn toward(&self, to: &Look, k: f32) -> Look {
        let f = |a: f32, b: f32| a + (b - a) * k;
        Look {
            sun: mix(self.sun, to.sun, k),
            sun_lux: f(self.sun_lux, to.sun_lux),
            sun_dir: self.sun_dir,
            fill: mix(self.fill, to.fill, k),
            fill_lux: f(self.fill_lux, to.fill_lux),
            ambient: mix(self.ambient, to.ambient, k),
            ambient_nits: f(self.ambient_nits, to.ambient_nits),
            haze: mix(self.haze, to.haze, k),
            saturation: f(self.saturation, to.saturation),
            exposure: f(self.exposure, to.exposure),
            lantern_lumens: f(self.lantern_lumens, to.lantern_lumens),
            candle: f(self.candle, to.candle),
            wash: f(self.wash, to.wash),
            inlay_gain: f(self.inlay_gain, to.inlay_gain),
        }
    }
}

/// The sky over a day: when the sun rises and sets, the look of dawn
/// and dusk, and which of the engine's lighting effects are on.
#[derive(Resource, Clone, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SkySettings {
    /// True when the sun moves with the hour. Without it there are
    /// only the two looks of [`Looks`].
    pub moving: bool,
    /// Hours of the day the sun rises and sets at.
    pub sunrise: f32,
    pub sunset: f32,
    /// Hours a dawn or a dusk lasts.
    pub twilight: f32,
    /// The look at the middle of a dawn or a dusk. Its sun is the
    /// low sun.
    pub glow: Look,
    /// Share of a dawn or a dusk that has the glow's look: below 1
    /// it spreads wider.
    pub glow_spread: f32,
    /// The key light is whole at this height and fades to nothing at
    /// the horizon, as the sine of its height.
    pub horizon: f32,
    /// The lowest the key light is drawn at, as the sine of its
    /// height, so that shadows have an end.
    pub lowest: f32,
    /// Lumens of the light a door lantern and a common's lantern
    /// throw after dark. Zero leaves them out.
    pub door_lumens: f32,
    /// Reach of a door lantern's light.
    pub door_reach: f32,
    /// Darkening where surfaces meet. It replaces MSAA,
    /// which the engine cannot combine with it.
    pub occlusion: bool,
    /// The engine's scattering sky in place of the plain haze.
    pub atmosphere: bool,
}

impl SkySettings {
    /// The hour shown while the time of day is held to day or to
    /// night: the middle of each.
    pub fn held(&self, night: bool) -> f32 {
        let noon = (self.sunrise + self.sunset) * 0.5;
        if night { (noon + 12.0) % 24.0 } else { noon }
    }

    pub fn is_night(&self, hour: f32) -> bool {
        !(self.sunrise..self.sunset).contains(&hour)
    }

    /// Share of the day's look an hour has, 0 to 1.
    pub fn daylight(&self, hour: f32) -> f32 {
        let half = self.twilight * 0.5;
        let step = |at: f32| {
            let k = ((hour - at + half) / self.twilight.max(1e-3))
                .clamp(0.0, 1.0);
            k * k * (3.0 - 2.0 * k)
        };
        step(self.sunrise) * (1.0 - step(self.sunset))
    }

    /// Place of the key light along its arc, 0 at its rising and 1 at
    /// its setting, and true when it is the sun.
    pub fn arc(&self, hour: f32) -> (f32, bool) {
        let day = self.sunset - self.sunrise;
        if self.is_night(hour) {
            let since = (hour - self.sunset).rem_euclid(24.0);
            (since / (24.0 - day).max(1e-3), false)
        } else {
            ((hour - self.sunrise) / day.max(1e-3), true)
        }
    }
}

/// The volumetric fog over the land, which the key light throws
/// shafts through. Not the distance fog that hides the edge of what
/// is drawn. The chief may change it, so it is kept apart from
/// [`SkySettings`], which the land is built from.
#[derive(
    Resource,
    Clone,
    PartialEq,
    Debug,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct VolumetricFogSettings {
    /// False draws none.
    pub on: bool,
    /// How far one sees through the fog at sea level: what lies this
    /// far away is nearly hidden.
    pub visibility: f32,
    /// The height over sea level in which the fog thins to about a
    /// third. It has no top: it thins away, so a camera high above
    /// looks down through little of it.
    pub height: f32,
    /// How brightly its shafts take the key light. It does not
    /// thicken the fog.
    pub strength: f32,
    /// How much of the light it throws on forward rather than every
    /// way, 0 to 1: the glow around the sun.
    pub glow: f32,
    /// How much light it scatters and how much it takes, 0 to 1.
    pub scattering: f32,
    pub absorption: f32,
    /// The steps taken through it at high quality.
    pub steps: u32,
}

impl VolumetricFogSettings {
    /// The engine's density for the visibility: light that far
    /// through it keeps a twentieth of itself.
    pub fn density(&self) -> f32 {
        let taken = (self.absorption + self.scattering).max(1e-3);
        20f32.ln() / (self.visibility.max(1.0) * taken)
    }

    /// Its thickness `y` over sea level, as a share of its thickness
    /// there.
    pub fn thickness(&self, y: f32) -> f32 {
        (-y.max(0.0) / self.height.max(0.1)).exp()
    }
}

/// The distance fog, which hides the edge of what is drawn: plain,
/// cheap and always on, unlike the volumetric fog.
#[derive(
    Resource,
    Clone,
    PartialEq,
    Debug,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(deny_unknown_fields)]
pub struct DistanceFogSettings {
    /// How far away it is whole, at the least: pulled back further,
    /// it is further. The ground is drawn as far, so further costs
    /// more.
    pub distance: f32,
}

/// The camera: its lens, where it starts and how far a hand may move
/// it.
#[derive(Resource, Clone, PartialEq, Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CameraSettings {
    /// Vertical field of view, in degrees.
    pub fov: f32,
    pub near: f32,
    pub far: f32,
    /// Side of the sun's shadow map, in texels.
    pub shadow_map: usize,
    /// Distance from the focus before anyone moves it.
    pub distance: f32,
    /// Distance added for each unit the terrace and the hamlets lie
    /// from their middle, so that all of them are in
    /// view.
    pub spread_distance: f32,
    /// Degrees below the horizon before anyone moves it.
    pub pitch: f32,
    /// Least and most degrees below the horizon.
    pub pitch_limits: (f32, f32),
    /// Least and most of the starting distance.
    pub zoom: (f32, f32),
    /// The furthest the camera stands from what it looks at, however
    /// far apart the places lie.
    pub reach: f32,
    /// The furthest the focus may slide from the nearest thing
    /// worth looking at.
    pub pan: f32,
    /// Radians turned per pixel dragged.
    pub turn_rate: f32,
    /// Radians tilted per pixel dragged.
    pub tilt_rate: f32,
    /// Least and most a hand may tilt it, in radians.
    pub tilt: (f32, f32),
    /// Factor by which the ground slides faster up the view than
    /// across it, to make up for the camera's tilt.
    pub slide_tilt: f32,
    /// Rate of the camera's glide to the place it was asked to be,
    /// per second, and the closeness F comes in to, as a share of
    /// the starting distance.
    pub glide: f32,
    pub focus_zoom: f32,
    /// Rate at which the camera's height follows the land it
    /// crosses, per second.
    pub level: f32,
    /// Rate at which it keeps up with a hand sliding the ground, per
    /// second.
    pub slide: f32,
    /// Share zoomed per scrolled line.
    pub scroll_rate: f32,
    /// Scrolled pixels that count as one line.
    pub scroll_line: f32,
    /// A press that moved further than this many pixels is a drag,
    /// not a click.
    pub click_slop: f32,
    /// Fog begins at the distance times this.
    pub fog_start: f32,
    /// Fog is whole at the distance times the first, plus the
    /// second.
    pub fog_end: (f32, f32),
    /// The sun's shadows split at and end at no nearer than the
    /// distance times these. They start at the camera.
    pub shadow_range: (f32, f32),
}

impl CameraSettings {
    /// World units across the view's height at the starting distance.
    pub fn span(&self) -> f32 {
        2.0 * self.distance * (self.fov.to_radians() * 0.5).tan()
    }
}

/// The world's spending on looking good.
#[derive(
    Resource,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Debug,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub enum Quality {
    /// No particles, no bloom, no shafts of light, plain edges, small
    /// shadows and none from the trees, the least grass, a coarser
    /// sea that mirrors only the sky.
    Low,
    /// Fewer particles, middling shadows, half the steps through the
    /// volumetric fog and the water's reflection, and less grass.
    Medium,
    #[default]
    High,
}

impl Quality {
    pub const ALL: [Self; 3] = [Self::Low, Self::Medium, Self::High];

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }

    /// The share of the full number of particles it draws.
    pub fn density(self) -> f32 {
        match self {
            Self::Low => 0.0,
            Self::Medium => 0.4,
            Self::High => 1.0,
        }
    }

    /// The share of the full shadow map's side it uses.
    pub fn shadows(self) -> f32 {
        match self {
            Self::Low => 0.25,
            Self::Medium => 0.5,
            Self::High => 1.0,
        }
    }

    /// The share of the full steps through the volumetric fog it
    /// takes. None
    /// draws no shafts of light.
    pub fn shafts(self) -> f32 {
        match self {
            Self::Low => 0.0,
            Self::Medium => 0.5,
            Self::High => 1.0,
        }
    }

    /// How much of the grass it draws.
    pub fn grass(self) -> GrassShare {
        match self {
            Self::Low => GrassShare {
                reach: 0.65,
                kept: 0.75,
                coarse: true,
            },
            Self::Medium => GrassShare {
                reach: 0.8,
                kept: 0.9,
                coarse: true,
            },
            Self::High => GrassShare {
                reach: 1.0,
                kept: 1.0,
                coarse: false,
            },
        }
    }

    /// The share of the full steps a reflection on the water is
    /// walked in. None mirrors only the sky.
    pub fn mirror(self) -> f32 {
        match self {
            Self::Low => 0.0,
            Self::Medium => 0.5,
            Self::High => 1.0,
        }
    }

    /// How many times as wide the sea's smallest patches are as at
    /// their finest.
    pub fn sea(self) -> f32 {
        match self {
            Self::Low => 2.0,
            Self::Medium | Self::High => 1.0,
        }
    }

    pub fn has_tree_shadows(self) -> bool {
        self != Self::Low
    }
}

/// How much of the grass a [`Quality`] draws, each against its
/// settings.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GrassShare {
    /// The share of how far it reaches.
    pub reach: f32,
    /// The share of the tufts kept past the nearest ring.
    pub kept: f32,
    /// Whether its tufts are laid the coarser spacing apart.
    pub coarse: bool,
}

/// The camera the world is seen through. The app points it at a
/// panel.
#[derive(Component)]
pub struct WorldCamera;

/// The key light: the sun by day, the moon by night.
#[derive(Component)]
pub struct Sun;

#[derive(Component)]
pub(crate) struct FillLight;

/// The volume of fog that shafts of light show in, how strongly it
/// takes the key light before its width is made up for, and the foot,
/// top and height its thinning was drawn for.
#[derive(Component, Default)]
pub(crate) struct WorldFog {
    light: f32,
    drawn: Option<(f32, f32, f32)>,
}

/// The part of the day.
#[derive(
    States, Clone, Copy, PartialEq, Eq, Hash, Debug, Default,
)]
pub enum DayPart {
    Dawn,
    #[default]
    Day,
    Dusk,
    Night,
}

/// The hours lanterns are lit: every part of the day but
/// [`DayPart::Day`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct Dark;

impl ComputedStates for Dark {
    type SourceStates = DayPart;

    fn compute(part: DayPart) -> Option<Self> {
        (part != DayPart::Day).then_some(Dark)
    }
}

/// The hours the sun is low: [`DayPart::Dawn`] and
/// [`DayPart::Dusk`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct LowSun;

impl ComputedStates for LowSun {
    type SourceStates = DayPart;

    fn compute(part: DayPart) -> Option<Self> {
        matches!(part, DayPart::Dawn | DayPart::Dusk)
            .then_some(LowSun)
    }
}

/// The hour to show, for whoever holds the clock. `None` follows the
/// wall clock.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub struct Hour(pub Option<f32>);

/// Degrees the sun's path is turned about the upright, clockwise seen
/// from above: where the sun rises and sets.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub struct North(pub f32);

/// The sky as it is now.
#[derive(Resource, Clone, PartialEq, Debug)]
pub struct Sky {
    /// Hour of the day, 0 to 24.
    pub hour: f32,
    pub look: Look,
    /// The direction the fill light travels. It follows the sun
    /// under the land too, so it never jumps.
    pub fill_dir: Vec3,
    /// The sine of the key light's height, before its direction is
    /// held at [`SkySettings::lowest`].
    pub key_height: f32,
}

impl Default for Sky {
    fn default() -> Self {
        let set = SkySettings::default();
        Self::at(&Looks::default(), &set, set.held(false), North(0.0))
    }
}

impl Sky {
    pub fn at(
        looks: &Looks,
        set: &SkySettings,
        hour: f32,
        north: North,
    ) -> Self {
        let day = set.daylight(hour);
        // Away from dawn and dusk the looks are shown as designed.
        let mut look = if day >= 1.0 {
            looks.day.clone()
        } else if day <= 0.0 {
            looks.night.clone()
        } else {
            let glow =
                (4.0 * day * (1.0 - day)).powf(set.glow_spread);
            looks
                .night
                .toward(&looks.day, day)
                .toward(&set.glow, glow)
        };
        let turn = Quat::from_rotation_y(-north.0.to_radians());
        let (dir, height) = key_light(looks, set, hour);
        look.sun_dir = turn * dir;
        let k = (height / set.horizon.max(1e-3)).clamp(0.0, 1.0);
        look.sun_lux *= k * k * (3.0 - 2.0 * k);
        let sun = -sun_at(looks, set, hour);
        let fill_dir =
            turn * Vec3::new(-sun.x, -0.5, -sun.z * 0.4 - 0.5);
        Self {
            hour,
            look,
            fill_dir,
            key_height: height,
        }
    }

    pub fn part(set: &SkySettings, hour: f32) -> DayPart {
        let half = set.twilight * 0.5;
        if !set.moving {
            if set.is_night(hour) {
                DayPart::Night
            } else {
                DayPart::Day
            }
        } else if (hour - set.sunrise).abs() < half {
            DayPart::Dawn
        } else if (hour - set.sunset).abs() < half {
            DayPart::Dusk
        } else if set.is_night(hour) {
            DayPart::Night
        } else {
            DayPart::Day
        }
    }
}

/// The place the sun stands at an hour, as a direction from the land.
/// It goes round one circle through the day's highest place: over
/// the land by day, under it by night, without a jump.
fn sun_at(looks: &Looks, set: &SkySettings, hour: f32) -> Vec3 {
    let (along, sun) = set.arc(hour);
    let top = -looks.day.sun_dir.normalize();
    let rising = Vec3::Y.cross(top).normalize_or(Vec3::X);
    // Half a turn over the day and half under the night.
    let turn = (along + if sun { 0.0 } else { 1.0 }) * PI;
    let (s, c) = turn.sin_cos();
    c * rising + s * top
}

/// The direction the key light travels at an hour, and the sine of
/// its height. It is the sun while the sun is up and the moon,
/// opposite it, while it is down. They change at the horizon, where
/// both give no light.
fn key_light(
    looks: &Looks,
    set: &SkySettings,
    hour: f32,
) -> (Vec3, f32) {
    let sun = sun_at(looks, set, hour);
    let mut to = if sun.y >= 0.0 { sun } else { -sun };
    let height = to.y;
    to.y = to.y.max(set.lowest);
    (-to.normalize(), height)
}

fn wall_hour() -> f32 {
    let now = jiff::Zoned::now();
    f32::from(now.hour()) + f32::from(now.minute()) / 60.0
}

/// Works out the hour and its look, and moves [`DayPart`] with it.
pub(crate) fn tell(
    clock: Res<Clock>,
    stage: Res<Stage>,
    looks: Res<Looks>,
    set: Res<SkySettings>,
    (held, north): (Res<Hour>, Res<North>),
    part: Res<State<DayPart>>,
    mut next: ResMut<NextState<DayPart>>,
    mut sky: ResMut<Sky>,
) {
    // A still never reads the wall clock.
    let hour = held
        .0
        .or_else(|| (!clock.frozen).then(wall_hour))
        // The stage has the last word on whether it is night.
        .filter(|&h| set.moving && set.is_night(h) == stage.night)
        .unwrap_or_else(|| set.held(stage.night));
    if sky.hour != hour
        || looks.is_changed()
        || set.is_changed()
        || north.is_changed()
    {
        let now = Sky::at(&looks, &set, hour, *north);
        if *sky != now {
            *sky = now;
        }
    }
    let want = Sky::part(&set, hour);
    if *part.get() != want {
        next.set(want);
    }
}

pub fn spawn(mut commands: Commands, settings: Res<CameraSettings>) {
    commands.spawn((
        WorldCamera,
        Camera3d::default(),
        // The marks of light on the ground are decals, which read
        // the depth of what they fall on, and the water reads the
        // depth of the ground under it.
        DepthPrepass,
        // The water is seen through, so what is drawn before it is
        // copied for it to look at.
        ScreenSpaceTransmission::default(),
        // Few enough meshes that finding those in view on the GPU
        // takes more passes than it spares draws.
        NoIndirectDrawing,
        Projection::Perspective(PerspectiveProjection {
            fov: settings.fov.to_radians(),
            near: settings.near,
            far: settings.far,
            ..default()
        }),
        Msaa::Sample4,
        Tonemapping::TonyMcMapface,
        Bloom,
        ShadowFilteringMethod::Gaussian,
        DistanceFog::default(),
        ColorGrading::default(),
        Transform::default(),
    ));
    commands.spawn((
        Sun,
        DirectionalLight {
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::default(),
    ));
    commands.spawn((
        FillLight,
        DirectionalLight {
            shadow_maps_enabled: false,
            ..default()
        },
        Transform::default(),
    ));
}

/// Has the engine sort the lamps in view on the CPU: there are few,
/// and on the GPU they take seven passes a frame.
fn cluster_lights(settings: Option<ResMut<GlobalClusterSettings>>) {
    if let Some(mut settings) = settings {
        settings.gpu_clustering = None;
    }
}

/// Sets the lights, the sky and the grading for the hour.
pub(crate) fn light(
    sky: Res<Sky>,
    mut ambient: ResMut<GlobalAmbientLight>,
    camera: Single<
        (&mut Camera, &mut DistanceFog, &mut ColorGrading),
        With<WorldCamera>,
    >,
    mut sun: Single<
        (&mut DirectionalLight, &mut Transform),
        (With<Sun>, Without<FillLight>),
    >,
    mut fill: Single<
        (&mut DirectionalLight, &mut Transform),
        (With<FillLight>, Without<Sun>),
    >,
) {
    let look = &sky.look;
    let (mut camera, mut fog, mut grading) = camera.into_inner();
    // Its own clear colour, so a window that also shows panels keeps
    // theirs.
    camera.clear_color = ClearColorConfig::Custom(look.haze);
    fog.color = look.haze;
    grading.global = ColorGradingGlobal {
        post_saturation: look.saturation,
        exposure: look.exposure,
        ..default()
    };
    ambient.color = look.ambient;
    ambient.brightness = look.ambient_nits;

    sun.0.color = look.sun;
    sun.0.illuminance = look.sun_lux;
    *sun.1 = Transform::default().looking_to(look.sun_dir, Vec3::Y);
    fill.0.color = look.fill;
    fill.0.illuminance = look.fill_lux;
    *fill.1 = Transform::default().looking_to(sky.fill_dir, Vec3::Y);
}

/// Lights every window pane after dark.
pub(crate) fn light_windows(
    sky: Res<Sky>,
    pal: Res<Palette>,
    stock: Res<Stock>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let candle = sky.look.candle;
    let glow = inlay::candle() * EMBER * candle;
    if let Some(mut pane) = materials.get_mut(&stock.windows) {
        pane.emissive = LinearRgba::rgb(glow.x, glow.y, glow.z);
        pane.base_color = if candle > 0.0 {
            pal.pane_lit
        } else {
            pal.pane_dark
        };
    }
}

/// Fits the size of the sun's shadows to the quality the world is set
/// to and to the picture they are seen in: none are kept while the
/// world is out of sight.
pub(crate) fn fit_shadows(
    quality: Res<Quality>,
    set: Res<CameraSettings>,
    camera: Single<&Camera, With<WorldCamera>>,
    mut shadows: ResMut<DirectionalLightShadowMap>,
) {
    let most = (set.shadow_map as f32 * quality.shadows()) as usize;
    let side = if camera.is_active {
        // With no size yet, as before the first layout, the most.
        camera.physical_target_size().map_or(most, |picture| {
            most.min(shadow_side(picture.max_element()))
        })
    } else {
        1
    };
    if shadows.size != side {
        shadows.size = side;
    }
}

/// The side of the shadow map for a picture `longest` pixels along
/// its longer side: at least a texel and a half to a pixel, past
/// which the shadows look no finer.
fn shadow_side(longest: u32) -> usize {
    (longest as usize * 3 / 2).next_power_of_two()
}

/// Fits the camera's bloom to the quality the world is set to.
pub(crate) fn spend(
    mut commands: Commands,
    quality: Res<Quality>,
    camera: Single<Entity, With<WorldCamera>>,
) {
    let mut camera = commands.entity(*camera);
    if *quality == Quality::Low {
        camera.remove::<Bloom>();
    } else {
        camera.insert(Bloom);
    }
}

/// Inserts the darkening where surfaces meet on the camera or
/// removes it.
pub(crate) fn occlude(
    mut commands: Commands,
    set: Res<SkySettings>,
    camera: Single<Entity, With<WorldCamera>>,
) {
    let mut camera = commands.entity(*camera);
    if set.occlusion {
        camera.insert((
            ScreenSpaceAmbientOcclusion::default(),
            Smaa::default(),
        ));
    } else {
        camera.remove::<(ScreenSpaceAmbientOcclusion, Smaa)>();
    }
}

/// Smooths the edges of the world with four samples to a pixel, or
/// two where the pixels are half as wide: still twice as many to the
/// same width, for half the memory. The darkening of [`occlude`]
/// takes no more than one.
fn fit_samples(
    set: Res<SkySettings>,
    adapter: Option<Res<RenderAdapter>>,
    camera: Single<(&Camera, &mut Msaa), With<WorldCamera>>,
) {
    let (camera, mut samples) = camera.into_inner();
    let is_dense = camera
        .target_scaling_factor()
        .is_some_and(|scale| scale >= 2.0);
    // Every GPU takes four, not every one two.
    let takes_two = || {
        adapter.is_some_and(|adapter| {
            [TextureFormat::Rgba16Float, CORE_3D_DEPTH_FORMAT]
                .into_iter()
                .all(|format| {
                    adapter
                        .get_texture_format_features(format)
                        .flags
                        .sample_count_supported(2)
                })
        })
    };
    samples.set_if_neq(if set.occlusion {
        Msaa::Off
    } else if is_dense && takes_two() {
        Msaa::Sample2
    } else {
        Msaa::Sample4
    });
}

/// Inserts the engine's sky behind the world or removes it.
pub(crate) fn sky_dome(
    mut commands: Commands,
    set: Res<SkySettings>,
    mut media: ResMut<Assets<ScatteringMedium>>,
    camera: Single<Entity, With<WorldCamera>>,
    domes: Query<(), With<Atmosphere>>,
) {
    if !set.atmosphere {
        // The sky itself stays: the renderer panics if its medium
        // goes while a frame still holds it.
        commands.entity(*camera).try_remove::<AtmosphereSettings>();
        return;
    }
    if domes.is_empty() {
        let medium = media.add(ScatteringMedium::earth(256, 256));
        commands.spawn(Atmosphere::earth(medium));
    }
    commands
        .entity(*camera)
        .try_insert(AtmosphereSettings::default());
}

/// The heights of the key light, as sines, between which the fill
/// light fades out as it sinks, and then between which the
/// volumetric fog fades in. The engine's fog takes no light while
/// any directional light without shadows is drawn: its lights are
/// sorted with those first, and it stops at the first that is not
/// volumetric. So the fill light is gone before the fog comes.
const FILL_FADES: (f32, f32) = (0.35, 0.25);
const FOG_RISES: (f32, f32) = (0.25, 0.12);

/// How far the key light at `height` has sunk through `fade`, 0
/// above it to 1 below it, eased at both ends.
fn sunk(height: f32, (from, to): (f32, f32)) -> f32 {
    let k = ((from - height) / (from - to)).clamp(0.0, 1.0);
    k * k * (3.0 - 2.0 * k)
}

/// The steps taken through the volumetric fog, none when it is not
/// drawn.
fn fog_steps(set: &VolumetricFogSettings, quality: Quality) -> u32 {
    if set.on {
        (set.steps as f32 * quality.shafts()).round() as u32
    } else {
        0
    }
}

/// Lets the key light throw shafts through the volumetric fog, as
/// many steps through it as the quality allows, or takes the fog
/// away.
///
/// The fog is drawn only while the key light is low enough to have
/// any density ([`FOG_RISES`]). The engine marches every step of a
/// volume whose density is nought all the same, over the whole view,
/// so the volume and the camera's [`VolumetricFog`] are taken away
/// while it is clear.
pub(crate) fn raise_fog(
    mut commands: Commands,
    sky: Res<Sky>,
    set: Res<VolumetricFogSettings>,
    quality: Res<Quality>,
    mut images: ResMut<Assets<Image>>,
    camera: Single<
        (Entity, Option<&VolumetricFog>),
        With<WorldCamera>,
    >,
    sun: Single<(Entity, Has<VolumetricLight>), With<Sun>>,
    fog: Query<Entity, With<WorldFog>>,
) {
    let (cam, lit) = (camera.0, camera.1.copied());
    let steps = fog_steps(&set, *quality);
    let risen = sunk(sky.key_height, FOG_RISES) > 0.0;
    if steps == 0 || !risen {
        for fog in &fog {
            commands.entity(fog).despawn();
        }
        if lit.is_some() {
            commands.entity(cam).try_remove::<VolumetricFog>();
        }
        if sun.1 {
            commands.entity(sun.0).try_remove::<VolumetricLight>();
        }
        return;
    }
    // No ambient light: the engine fades it by how far a ray goes,
    // not by the fog it crosses, so over the land it shows nowhere.
    if lit.map(|fog| fog.step_count) != Some(steps) {
        commands.entity(cam).try_insert(VolumetricFog {
            step_count: steps,
            ambient_intensity: 0.0,
            ..default()
        });
    }
    if !sun.1 {
        commands.entity(sun.0).try_insert(VolumetricLight);
    }
    if fog.is_empty() {
        commands.spawn((
            WorldFog::default(),
            FogVolume {
                density_texture: Some(images.add(thinning())),
                ..default()
            },
        ));
    }
}

/// How far the volumetric fog reaches below sea level and above the
/// camera.
const FOG_MARGIN: f32 = 50.0;

/// Fades the fill light out as the key light sinks through
/// [`FILL_FADES`] while the volumetric fog is drawn, and puts it out
/// once it emits no light, so that the fog can take the key light's.
pub(crate) fn dim_fill(
    sky: Res<Sky>,
    set: Res<VolumetricFogSettings>,
    quality: Res<Quality>,
    mut fill: Single<
        (&mut DirectionalLight, &mut Visibility),
        With<FillLight>,
    >,
) {
    let left = if fog_steps(&set, *quality) > 0 {
        1.0 - sunk(sky.key_height, FILL_FADES)
    } else {
        1.0
    };
    fill.0.illuminance = sky.look.fill_lux * left;
    let shown = if left > 0.0 {
        Visibility::Inherited
    } else {
        Visibility::Hidden
    };
    if *fill.1 != shown {
        *fill.1 = shown;
    }
}

/// Rows of the fog's thinning, from the foot of its volume to the
/// top. Enough that a low fog in a tall volume still thins smoothly.
const THINNING_ROWS: u32 = 256;

/// A texture one texel wide and deep for how thick the fog is up its
/// volume, to be filled by [`thin`].
fn thinning() -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: 1,
            height: THINNING_ROWS,
            depth_or_array_layers: 1,
        },
        TextureDimension::D3,
        &[255],
        TextureFormat::R8Unorm,
        RenderAssetUsages::RENDER_WORLD
            | RenderAssetUsages::MAIN_WORLD,
    );
    image.sampler =
        ImageSampler::Descriptor(ImageSamplerDescriptor {
            address_mode_u: ImageAddressMode::ClampToEdge,
            address_mode_v: ImageAddressMode::ClampToEdge,
            address_mode_w: ImageAddressMode::ClampToEdge,
            ..ImageSamplerDescriptor::linear()
        });
    image
}

/// Fills `image`, made by [`thinning`], with how thick the fog is up
/// a volume from `foot` to `top` over sea level.
fn thin(
    image: &mut Image,
    set: &VolumetricFogSettings,
    foot: f32,
    top: f32,
) {
    let Some(rows) = image.data.as_mut() else {
        return;
    };
    for (row, texel) in rows.iter_mut().enumerate() {
        let up = (row as f32 + 0.5) / THINNING_ROWS as f32;
        let y = foot + (top - foot) * up;
        *texel = (set.thickness(y) * 255.0).round() as u8;
    }
}

/// Fits the volumetric fog to its settings and to the hour: none
/// while the key light is high, coming in through [`FOG_RISES`] as it
/// sinks.
pub(crate) fn fit_fog(
    sky: Res<Sky>,
    set: Res<VolumetricFogSettings>,
    mut volumes: Query<(&mut WorldFog, &mut FogVolume)>,
) {
    // It comes in as the key light sinks, thickening and lighting
    // together, so it never appears at once.
    let risen = sunk(sky.key_height, FOG_RISES);
    for (mut fog, mut volume) in &mut volumes {
        fog.light = set.strength * risen;
        // `lay_fog` sets its light, once it knows how wide it is.
        *volume = FogVolume {
            density_factor: set.density() * risen,
            absorption: set.absorption,
            scattering: set.scattering,
            scattering_asymmetry: set.glow,
            light_intensity: volume.light_intensity,
            density_texture: volume.density_texture.clone(),
            ..default()
        };
    }
}

/// Centres the volumetric fog on the camera as far as the sun's
/// shadows reach, thinning up from sea level, and lit as strongly
/// however wide it is. Past the shadows the engine would light all of
/// it, a bright wall with a hard edge.
pub(crate) fn lay_fog(
    set: Res<VolumetricFogSettings>,
    mut images: ResMut<Assets<Image>>,
    camera: Single<
        &Transform,
        (With<WorldCamera>, Without<WorldFog>),
    >,
    shadows: Query<&CascadeShadowConfig, With<Sun>>,
    mut fog: Query<(&mut WorldFog, &mut Transform, &mut FogVolume)>,
) {
    // The shadows end this far from the camera; see
    // `generator::view`, which sets them to the ground in view.
    let Some(&reach) =
        shadows.iter().next().and_then(|c| c.bounds.last())
    else {
        return;
    };
    let across = reach * 2.0;
    // From under the lowest ground to over the camera, so the camera
    // is always inside and the fog shows no top and no sides.
    let (foot, top) =
        (-FOG_MARGIN, camera.translation.y + FOG_MARGIN);
    let size = Vec3::new(across, top - foot, across);
    for (mut fog, mut at, mut volume) in &mut fog {
        *at = Transform::from_xyz(
            camera.translation.x,
            (foot + top) * 0.5,
            camera.translation.z,
        )
        .with_scale(size);
        // The thinning is drawn again only when the volume's height
        // has moved by more than a row, or the fog's has changed.
        let row = (top - foot) / THINNING_ROWS as f32;
        let stale = fog.drawn.is_none_or(|(f, t, h)| {
            (t - top).abs() > row || f != foot || h != set.height
        });
        if stale
            && let Some(mut image) = volume
                .density_texture
                .as_ref()
                .and_then(|handle| images.get_mut(handle))
        {
            thin(&mut image, &set, foot, top);
            fog.drawn = Some((foot, top, set.height));
        }
        // The engine dims the light in a volume as if it crossed the
        // whole of it, the radius of a ball about it, and this one is
        // as wide as the view. Making up for that lights it as a thin
        // layer of fog is lit. It is made up for as thick as the fog
        // is about the camera: in it, as the whole of it; high over
        // it, hardly, or the thin air the camera looks down through,
        // which the engine dims little, would glow over everything.
        let crossed = volume.density_factor
            * set.thickness(camera.translation.y)
            * size.length()
            * 0.5
            * (volume.absorption + volume.scattering);
        let light = fog.light * crossed.min(80.0).exp();
        if volume.light_intensity != light {
            volume.light_intensity = light;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Minute by minute round the day, the key light, as its
    /// direction times its strength, and the fill's direction only
    /// ever move a little: the sun never jumps, nor does the moon
    /// that takes its place.
    #[test]
    fn the_light_goes_round_the_day_without_a_jump() {
        let (looks, set) = (Looks::default(), SkySettings::default());
        let north = North(30.0);
        let light = |sky: &Sky| sky.look.sun_dir * sky.look.sun_lux;
        let mut was = Sky::at(&looks, &set, 0.0, north);
        for minute in 1..=24 * 60 {
            let now =
                Sky::at(&looks, &set, minute as f32 / 60.0, north);
            let step = light(&now).distance(light(&was));
            // The day's light is thousands of lux: a jump in its
            // direction would move it by that much.
            assert!(step < 500.0, "light jumped {step} at {minute}");
            let turn = now.fill_dir.angle_between(was.fill_dir);
            assert!(turn < 0.05, "fill jumped {turn} at {minute}");
            was = now;
        }
    }

    fn app_at(hour: f32) -> App {
        let mut app = App::new();
        app.init_resource::<VolumetricFogSettings>()
            .init_resource::<Quality>()
            .init_resource::<Assets<Image>>()
            .add_systems(
                Update,
                (raise_fog, fit_fog).chain().run_if(
                    |fog: Res<VolumetricFogSettings>,
                     quality: Res<Quality>,
                     sky: Res<Sky>| {
                        fog.is_changed()
                            || quality.is_changed()
                            || sky.is_changed()
                    },
                ),
            );
        let set = SkySettings::default();
        let sky = Sky::at(&Looks::default(), &set, hour, North(0.0));
        app.insert_resource(sky);
        app.world_mut().spawn((WorldCamera, Camera3d::default()));
        app.world_mut().spawn((Sun, DirectionalLight::default()));
        app.update();
        app
    }

    fn drawn(app: &mut App) -> (bool, usize) {
        let world = app.world_mut();
        let camera = world
            .query_filtered::<Entity, With<WorldCamera>>()
            .single(world)
            .unwrap();
        let has = world.get::<VolumetricFog>(camera).is_some();
        let fog = world
            .query_filtered::<Entity, With<WorldFog>>()
            .iter(world)
            .count();
        (has, fog)
    }

    #[test]
    fn the_fog_is_not_drawn_while_the_key_light_is_high() {
        let mut noon = app_at(13.0);
        assert_eq!(
            drawn(&mut noon),
            (false, 0),
            "no fog pass at midday: its density is zero"
        );
        let mut night = app_at(23.0);
        assert_eq!(drawn(&mut night), (false, 0), "nor at midnight");
        let mut dusk = app_at(18.8);
        assert_eq!(
            drawn(&mut dusk),
            (true, 1),
            "drawn as the key light sinks"
        );
    }

    /// A change of quality changes how many steps the drawn fog
    /// takes, keeping the one volume it has.
    #[test]
    fn the_drawn_fog_takes_the_steps_of_its_quality() {
        let mut app = app_at(18.8);
        let steps = |app: &mut App| {
            let world = app.world_mut();
            let camera = world
                .query_filtered::<Entity, With<WorldCamera>>()
                .single(world)
                .unwrap();
            world
                .get::<VolumetricFog>(camera)
                .map(|fog| fog.step_count)
        };
        let high = steps(&mut app);
        assert_eq!(high, Some(64), "at high quality");
        app.insert_resource(Quality::Medium);
        app.update();
        assert_eq!(steps(&mut app), Some(32), "at medium quality");
        assert_eq!(drawn(&mut app).1, 1, "still one volume");
    }

    /// The hour runs on: the fog comes in and goes out with it, one
    /// of it at a time.
    #[test]
    fn the_fog_comes_and_goes_with_the_hour() {
        let mut app = app_at(13.0);
        assert_eq!(drawn(&mut app), (false, 0));
        let set = SkySettings::default();
        let looks = Looks::default();
        let mut seen = 0;
        for minute in 1..=(12 * 60) {
            let hour = 13.0 + minute as f32 / 60.0;
            let sky = Sky::at(
                &looks,
                &set,
                hour.rem_euclid(24.0),
                North(0.0),
            );
            if app.world().resource::<Sky>() != &sky {
                app.insert_resource(sky);
            }
            app.update();
            let (has, fog) = drawn(&mut app);
            assert!(fog <= 1, "{fog} fog volumes at {hour}");
            assert_eq!(has, fog == 1, "camera and volume disagree");
            if has {
                seen += 1;
            }
        }
        assert!(seen > 0, "the fog never came in about dusk");
        assert!(seen < 12 * 60, "the fog never went out again");
    }
}
