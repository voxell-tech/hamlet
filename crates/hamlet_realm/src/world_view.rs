//! The 3D world drawn into a dock panel, and the sky's hour.

use bevy::app::{App, PostUpdate, PreUpdate, Startup, Update};
use bevy::asset::{Assets, RenderAssetUsages};
use bevy::camera::{
    Camera, ImageRenderTarget, NormalizedRenderTarget, RenderTarget,
};
use bevy::ecs::component::Component;
use bevy::ecs::entity::Entity;
use bevy::ecs::hierarchy::ChildOf;
use bevy::ecs::message::{MessageReader, MessageWriter};
use bevy::ecs::query::{Or, With, Without};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_exists;
use bevy::ecs::system::{
    Commands, Local, Query, Res, ResMut, Single,
};
use bevy::ecs::world::World;
use bevy::image::{Image, ToExtents};
use bevy::math::UVec2;
use bevy::picking::pointer::PointerLocation;
use bevy::render::render_resource::{
    TextureDimension, TextureFormat, TextureUsages,
};
use bevy::state::app::AppExtStates;
use bevy::state::state::{NextState, OnEnter, State, States};
use bevy::time::Time;
use bevy::ui::widget::ViewportNode;
use bevy::ui::{Display, Node, Overflow, UiSystems, px};
use bevy::window::{
    PrimaryWindow, RequestRedraw, Window, WindowOccluded,
};
use hamlet_core::display::WorldPace;
use hamlet_core::fynix::ViewExt;
use hamlet_core::fynix::dock::{DockTree, DockWindowKind};
use hamlet_core::fynix::views::{
    BehaviorExt, FrameProps, column, frame,
};
use hamlet_core::panels::{PanelAppExt, Start, is_in_front};
use hamlet_core::remember::RememberAppExt;
use hamlet_core::ui::styles::{Fills, ICON};
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_core::ui::{View, built};

use crate::beacon::{Badge, Beacon};
use crate::bubble::Bubble;
use crate::hand::Readout;
use crate::needs::NeedTag;
use crate::pick::{NameTag, Sign, Stance, WorldSurface};
use crate::sky::{self, CameraSettings, SkySettings};
use crate::{Hour, North, RealmSystems, Sky, Stage, WorldCamera};

type WorldCameras<'w, 's> = Query<
    'w,
    's,
    &'static mut Camera,
    (With<WorldCamera>, Without<Window>),
>;

pub(crate) fn plugin(app: &mut App) {
    app.add_panel(
        "world",
        DockWindowKind::new("Realm", || {
            column((view(),))
                .fills_width()
                .min_height(px(0.0))
                .gap(0.0)
                .boxed()
        })
        .icon(Glyph::Globe.image(ICON)),
    )
    .start_panel("world", Start::Centre)
    .init_state::<WorldShown>()
    .remember::<TimeOfDay>("sky")
    .remember_as::<NorthTarget, _>(
        "north",
        |north| north.0,
        |north, kept: f32| north.0 = kept.rem_euclid(360.0),
    )
    .add_systems(
        Startup,
        // With no panel yet, it would draw over the whole window.
        (start_north, rest.after(sky::spawn)),
    )
    .insert_resource(crate::pick::NoNameTag)
    .add_systems(
        Update,
        (
            (glide_sky, drive).chain().in_set(RealmSystems::Steer),
            choose_pace.after(RealmSystems::Bridge),
            adopt_tags,
            follow_scale,
            watch_panel.run_if(resource_exists::<DockTree>),
        ),
    )
    .add_systems(
        PreUpdate,
        match_pointer_target
            .after(bevy::picking::pointer::PointerInput::receive)
            .before(bevy::picking::backend::ray::RayMap::repopulate),
    )
    .add_systems(PostUpdate, cap_picture.after(UiSystems::PostLayout))
    .add_systems(OnEnter(WorldShown::Shown), draw)
    .add_systems(OnEnter(WorldShown::Hidden), rest);
}

/// A view farther than this many starting camera distances stays at
/// the autonomous cadence while it is moved by hand.
const FAR_VIEW: f32 = 4.0;

/// Whether the realm panel is in front in a window that can be seen,
/// so that the window draws the world.
#[derive(States, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) enum WorldShown {
    #[default]
    Shown,
    Hidden,
}

/// Shows the world while the realm panel's tab is in front and the
/// window can be seen, and rests it when the panel is closed, on
/// another desk or behind a tab, or the window is minimized or
/// covered.
fn watch_panel(
    tree: Res<DockTree>,
    window: Single<(Entity, &Window), With<PrimaryWindow>>,
    mut occlusions: MessageReader<WindowOccluded>,
    mut occluded: Local<bool>,
    shown: Res<State<WorldShown>>,
    mut next: ResMut<NextState<WorldShown>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let (entity, window) = *window;
    for occlusion in occlusions.read() {
        if occlusion.window == entity {
            *occluded = occlusion.occluded;
        }
    }
    // Windows reports no occlusion, but a window minimized there has
    // no size.
    let seen = !*occluded
        && window.physical_width() > 0
        && window.physical_height() > 0;
    let want = if seen && is_in_front(&tree, "world") {
        WorldShown::Shown
    } else {
        WorldShown::Hidden
    };
    if *shown.get() != want {
        next.set(want);
        redraw.write(RequestRedraw);
    }
}

/// The camera that draws the world into the panel.
#[derive(Resource)]
pub(crate) struct WorldCam(Entity);

/// Marks the panel node the world is drawn in.
#[derive(Component)]
pub(crate) struct WorldPanel;

/// The sky following the clock, or held at an hour.
#[derive(
    Resource,
    Clone,
    Copy,
    PartialEq,
    Default,
    Debug,
    serde::Serialize,
    serde::Deserialize,
)]
#[serde(rename_all = "lowercase")]
pub(crate) enum TimeOfDay {
    #[default]
    Clock,
    Day,
    Night,
    /// An hour of the day, 0 to 24.
    At(f32),
}

impl TimeOfDay {
    /// The hour it holds the sky at; none while it follows the clock.
    pub(crate) fn held(self, set: &SkySettings) -> Option<f32> {
        match self {
            Self::Clock => None,
            Self::Day => Some(set.held(false)),
            Self::Night => Some(set.held(true)),
            Self::At(hour) => Some(hour.rem_euclid(24.0)),
        }
    }

    /// The hour the sky goes to: the one held, or the clock's.
    pub(crate) fn target(self, set: &SkySettings) -> f32 {
        self.held(set).unwrap_or_else(wall_hour)
    }
}

fn wall_hour() -> f32 {
    let now = jiff::Zoned::now();
    f32::from(now.hour()) + f32::from(now.minute()) / 60.0
}

/// Degrees north is to be at; [`North`] glides to it.
#[derive(Resource, Default, Clone, Copy, PartialEq, Debug)]
pub(crate) struct NorthTarget(pub(crate) f32);

/// Starts north where it was left, without a glide.
fn start_north(target: Res<NorthTarget>, mut north: ResMut<North>) {
    north.0 = target.0;
}

/// The share of what is left that the sky closes each second.
const GLIDE: f32 = 4.0;

/// The short way from `from` to `to` round a circle of `whole`.
fn way(from: f32, to: f32, whole: f32) -> f32 {
    (to - from + whole / 2.0).rem_euclid(whole) - whole / 2.0
}

/// Moves the sky's hour and north toward the ones chosen.
pub(crate) fn glide_sky(
    time: Res<Time>,
    (chosen, set, sky): (Res<TimeOfDay>, Res<SkySettings>, Res<Sky>),
    target: Res<NorthTarget>,
    mut north: ResMut<North>,
    mut hour: ResMut<Hour>,
    mut began: Local<bool>,
) {
    let k = if *began {
        1.0 - (-GLIDE * time.delta_secs()).exp()
    } else {
        1.0
    };
    *began = true;
    let to = chosen.target(&set);
    let from = hour.0.unwrap_or(sky.hour);
    let left = way(from, to, 24.0);
    let turning = left.abs() > 1e-3;
    let at = if turning {
        (from + left * k).rem_euclid(24.0)
    } else {
        to
    };
    // Once it has caught the clock up, the sky follows it itself.
    let held = (turning || *chosen != TimeOfDay::Clock).then_some(at);
    if hour.0 != held {
        hour.0 = held;
    }
    let left = way(north.0, target.0, 360.0);
    let swinging = left.abs() > 1e-2;
    let at = if swinging {
        (north.0 + left * k).rem_euclid(360.0)
    } else {
        target.0
    };
    if north.0 != at {
        north.0 = at;
    }
}

/// Points the world's camera at a texture a panel can show.
pub(crate) fn attach(world: &mut World) {
    let Some(camera) = world
        .query_filtered::<Entity, With<WorldCamera>>()
        .iter(world)
        .next()
    else {
        return;
    };
    // A UI pixel is `scale` texture pixels, so labels line up.
    let scale = world
        .query_filtered::<&Window, With<PrimaryWindow>>()
        .iter(world)
        .next()
        .map_or(1.0, Window::scale_factor);
    let mut image = Image::new_uninit(
        Default::default(),
        TextureDimension::D2,
        TextureFormat::Bgra8UnormSrgb,
        RenderAssetUsages::all(),
    );
    image.texture_descriptor.usage = TextureUsages::TEXTURE_BINDING
        | TextureUsages::COPY_DST
        | TextureUsages::RENDER_ATTACHMENT;
    let handle = world.resource_mut::<Assets<Image>>().add(image);
    let shown = *world.resource::<State<WorldShown>>().get()
        == WorldShown::Shown;
    let mut entity = world.entity_mut(camera);
    entity.insert(RenderTarget::Image(ImageRenderTarget {
        handle,
        scale_factor: scale,
    }));
    if let Some(mut cam) = entity.get_mut::<Camera>() {
        // Before the window's own camera, which draws the panels.
        cam.order = -1;
        cam.is_active = shown;
    }
    world.insert_resource(WorldCam(camera));
}

/// Keeps the world's picture at the window's pixel scale.
pub(crate) fn follow_scale(
    window: Single<&Window, With<PrimaryWindow>>,
    mut target: Single<&mut RenderTarget, With<WorldCamera>>,
) {
    let scale = window.scale_factor();
    if let RenderTarget::Image(image) = &**target
        && image.scale_factor != scale
    {
        let handle = image.handle.clone();
        **target = RenderTarget::Image(ImageRenderTarget {
            handle,
            scale_factor: scale,
        });
    }
}

/// Keeps the world's picture no larger than the window, which a
/// minimized window on Windows lays out past the GPU's limits.
pub(crate) fn cap_picture(
    window: Single<&Window, With<PrimaryWindow>>,
    target: Single<&RenderTarget, With<WorldCamera>>,
    mut images: ResMut<Assets<Image>>,
) {
    let Some(handle) = target.as_image() else {
        return;
    };
    let Some(image) = images.get(handle) else {
        return;
    };
    let most =
        UVec2::new(window.physical_width(), window.physical_height())
            .max(UVec2::ONE);
    if image.size().cmpgt(most).any() {
        let size = image.size().min(most);
        if let Some(mut image) = images.get_mut(handle) {
            image.resize(size.to_extents());
        }
    }
}

/// Sets the pointer forwarded into the world to the camera's own
/// target, which Bevy names as if the picture's scale were one.
pub(crate) fn match_pointer_target(
    window: Query<Entity, With<PrimaryWindow>>,
    cameras: Query<&RenderTarget, With<WorldCamera>>,
    mut pointers: Query<&mut PointerLocation, With<ViewportNode>>,
) {
    let Some(ours) = cameras
        .iter()
        .next()
        .and_then(|target| target.normalize(window.single().ok()))
    else {
        return;
    };
    let NormalizedRenderTarget::Image(picture) = &ours else {
        return;
    };
    for mut pointer in &mut pointers {
        let stale = pointer.location.as_ref().is_some_and(|at| {
            matches!(
                &at.target,
                NormalizedRenderTarget::Image(theirs)
                    if theirs.handle == picture.handle && theirs != picture
            )
        });
        if stale && let Some(at) = &mut pointer.location {
            at.target = ours.clone();
        }
    }
}

/// The panel showing the world camera's picture.
pub fn view() -> impl View {
    built(|cx| {
        let camera = cx.world.get_resource::<WorldCam>().map(|c| c.0);
        // Labels hang off this node, so one past the panel is cut.
        let panel = frame()
            .fills_width()
            .min_height(px(0.0))
            .overflow(Overflow::clip())
            .tagged(WorldPanel)
            .tagged(WorldSurface);
        match camera {
            Some(camera) => cx
                .build(panel.spawned_with(ViewportNode::new(camera))),
            None => cx.build(panel),
        }
    })
}

/// Hangs every label in the camera's viewport off the world panel.
pub(crate) fn adopt_tags(
    mut commands: Commands,
    panel: Query<Entity, With<WorldPanel>>,
    tags: Query<
        (Entity, Option<&ChildOf>),
        Or<(
            With<NameTag>,
            With<Sign>,
            With<NeedTag>,
            With<Bubble>,
            With<Readout>,
            With<Beacon>,
            With<Badge>,
        )>,
    >,
    mut away: Local<Option<Entity>>,
) {
    // With no panel, they are put where nothing is drawn.
    let panel = panel.iter().next().unwrap_or_else(|| {
        *away.get_or_insert_with(|| {
            commands
                .spawn(Node {
                    display: Display::None,
                    ..Node::default()
                })
                .id()
        })
    });
    for (tag, parent) in &tags {
        if parent.map(ChildOf::parent) != Some(panel) {
            commands.entity(tag).try_insert(ChildOf(panel));
        }
    }
}

/// The sky's night state at the hour the sky is at.
pub(crate) fn drive(
    hour: Res<Hour>,
    sky_set: Res<SkySettings>,
    mut stage: ResMut<Stage>,
) {
    let night = sky_set.is_night(hour.0.unwrap_or_else(wall_hour));
    if stage.night != night {
        stage.night = night;
    }
}

fn choose_pace(
    shown: Res<State<WorldShown>>,
    pace: Res<State<WorldPace>>,
    stance: Res<Stance>,
    camera: Res<CameraSettings>,
    mut next: ResMut<NextState<WorldPace>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let want = match shown.get() {
        WorldShown::Hidden => WorldPace::Hidden,
        WorldShown::Shown => {
            if stance.0.is_some_and(|(distance, _)| {
                distance >= camera.distance * FAR_VIEW
            }) {
                WorldPace::Far
            } else {
                WorldPace::Near
            }
        }
    };
    if pace.get() != &want {
        next.set(want);
        redraw.write(RequestRedraw);
    }
}

/// Draws the world while it is in sight.
pub fn draw(mut cameras: WorldCameras) {
    for mut camera in &mut cameras {
        camera.is_active = true;
    }
}

/// Draws nothing while the world is out of sight.
pub fn rest(mut cameras: WorldCameras) {
    for mut camera in &mut cameras {
        camera.is_active = false;
    }
}
