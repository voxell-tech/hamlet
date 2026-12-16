//! The window's size and closing, independent of the server.

use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bevy::app::{App, Last, Startup, Update};
use bevy::ecs::message::{MessageReader, MessageWriter};
use bevy::ecs::query::With;
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_exists;
use bevy::ecs::system::{Commands, Local, Res};
use bevy::ecs::world::World;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseButtonInput, MouseWheel};
use bevy::state::app::AppExtStates;
use bevy::state::state::States;
use bevy::time::Time;
use bevy::window::{
    ExitCondition, Ime, PresentMode, PrimaryWindow, RequestRedraw,
    Window, WindowCloseRequested, WindowPlugin,
    WindowResizeConstraints, WindowResized, WindowResolution,
};
use bevy::winit::{
    EventLoopProxyWrapper, UpdateMode, WinitSettings, WinitUserEvent,
};
use hamlet_client::ViewFolder;
use hamlet_client::connection::Wake;
use hamlet_realm::chief;

use crate::chrome;

/// The size the window opens at until the chief has resized it once.
const DEFAULT_SIZE: (u32, u32) = (1920, 1080);

/// The least size of the window.
const LEAST_SIZE: (u32, u32) = (1180, 680);

pub fn plugin(app: &mut App) {
    app.init_state::<WorldShown>()
        .init_resource::<FrameCap>()
        .insert_resource(winit_settings())
        // Here too for an app without the input and window plugins.
        .add_message::<KeyboardInput>()
        .add_message::<Ime>()
        .add_message::<MouseButtonInput>()
        .add_message::<MouseWheel>()
        .add_message::<RequestRedraw>()
        .add_systems(
            Startup,
            (
                wake_on_frames
                    .run_if(resource_exists::<EventLoopProxyWrapper>),
                read_vsync,
                read_frame_cap,
            ),
        )
        .add_systems(
            Update,
            (intercept_close, remember_size, settle_after_input),
        )
        .add_systems(Last, limit_frames);
}

/// Whether the realm panel is in front in a window that can be seen,
/// so that the window draws the world.
#[derive(States, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub(crate) enum WorldShown {
    #[default]
    Shown,
    Hidden,
}

/// Whether the window waits for the display before it shows each
/// frame, so that no frame shows torn. On unless the chief turned it
/// off, which the view folder keeps.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Vsync(pub(crate) bool);

fn size_file(view: &Path) -> PathBuf {
    view.join("window")
}

fn vsync_file(view: &Path) -> PathBuf {
    view.join("vsync")
}

/// Whether vsync is kept on in the view folder: on unless it says
/// off.
fn saved_vsync(view: &Path) -> bool {
    !std::fs::read_to_string(vsync_file(view))
        .is_ok_and(|text| text.trim() == "off")
}

fn present_mode(vsync: bool) -> PresentMode {
    if vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    }
}

fn read_vsync(mut commands: Commands, view: Res<ViewFolder>) {
    commands.insert_resource(Vsync(saved_vsync(&view.0)));
}

/// Turns vsync on or off, on the window and in the view folder.
pub(crate) fn set_vsync(world: &mut World, on: bool) {
    world.insert_resource(Vsync(on));
    let mut windows =
        world.query_filtered::<&mut Window, With<PrimaryWindow>>();
    for mut window in windows.iter_mut(world) {
        window.present_mode = present_mode(on);
    }
    if let Some(view) = world.get_resource::<ViewFolder>()
        && std::fs::create_dir_all(&view.0).is_ok()
    {
        let _ = std::fs::write(
            vsync_file(&view.0),
            if on { "on" } else { "off" },
        );
    }
}

/// The most frames a second the window draws, which the view folder
/// keeps.
#[derive(Resource, Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) enum FrameCap {
    /// As fast as the screen and the work allow.
    #[default]
    Display,
    Sixty,
    Thirty,
}

impl FrameCap {
    pub(crate) const ALL: [Self; 3] =
        [Self::Display, Self::Sixty, Self::Thirty];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Display => "Display",
            Self::Sixty => "60 fps",
            Self::Thirty => "30 fps",
        }
    }

    fn file_text(self) -> &'static str {
        match self {
            Self::Display => "display",
            Self::Sixty => "60",
            Self::Thirty => "30",
        }
    }

    /// The time one frame takes at the cap, if there is one.
    fn interval(self) -> Option<Duration> {
        match self {
            Self::Display => None,
            Self::Sixty => Some(Duration::from_secs_f64(1.0 / 60.0)),
            Self::Thirty => Some(Duration::from_secs_f64(1.0 / 30.0)),
        }
    }
}

fn frame_cap_file(view: &Path) -> PathBuf {
    view.join("framerate")
}

/// The cap kept in the view folder: none unless it names one.
fn saved_frame_cap(view: &Path) -> FrameCap {
    let text = std::fs::read_to_string(frame_cap_file(view));
    FrameCap::ALL
        .into_iter()
        .find(|cap| {
            text.as_ref()
                .is_ok_and(|text| text.trim() == cap.file_text())
        })
        .unwrap_or_default()
}

fn read_frame_cap(mut commands: Commands, view: Res<ViewFolder>) {
    commands.insert_resource(saved_frame_cap(&view.0));
}

/// Sets the cap, in the world and in the view folder.
pub(crate) fn set_frame_cap(world: &mut World, cap: FrameCap) {
    world.insert_resource(cap);
    if let Some(view) = world.get_resource::<ViewFolder>()
        && std::fs::create_dir_all(&view.0).is_ok()
    {
        let _ =
            std::fs::write(frame_cap_file(&view.0), cap.file_text());
    }
}

/// Delays the end of a frame until the cap's interval has passed
/// since the last one.
fn limit_frames(cap: Res<FrameCap>, mut due: Local<Option<Instant>>) {
    let Some(interval) = cap.interval() else {
        *due = None;
        return;
    };
    let now = Instant::now();
    // Behind, as after an idle wait, there are no frames to catch up.
    let start = due.map_or(now, |due| due.max(now));
    if start > now {
        // The thread's sleep can overshoot by milliseconds, notably
        // on Windows, so the last of the wait is a spin-wait.
        const SPIN: Duration = Duration::from_millis(2);
        if let Some(rest) = (start - now).checked_sub(SPIN) {
            std::thread::sleep(rest);
        }
        while Instant::now() < start {
            std::hint::spin_loop();
        }
    }
    *due = Some(start + interval);
}

/// The window plugin at the size last kept in the view folder, with
/// vsync as kept there.
pub fn window_plugin(view: &Path) -> Result<WindowPlugin> {
    let size = saved_size(view)?;
    Ok(WindowPlugin {
        primary_window: Some(Window {
            title: "Hamlet".into(),
            // The app id on Wayland and the class on X11: what ties
            // the window to the menu's hamlet.desktop and its icon.
            name: Some("hamlet".into()),
            resolution: WindowResolution::new(size.0, size.1),
            present_mode: present_mode(saved_vsync(view)),
            // One frame queued for the display, not two, so that what
            // is typed shows a frame sooner.
            desired_maximum_frame_latency: NonZero::new(1),
            resize_constraints: WindowResizeConstraints {
                min_width: LEAST_SIZE.0 as f32,
                min_height: LEAST_SIZE.1 as f32,
                ..WindowResizeConstraints::default()
            },
            ..chrome::bare()
        }),
        exit_condition: ExitCondition::DontExit,
        close_when_requested: false,
        ..WindowPlugin::default()
    })
}

/// The size kept in the view folder, else the first size.
fn saved_size(view: &Path) -> Result<(u32, u32)> {
    let file = size_file(view);
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Ok(DEFAULT_SIZE);
        }
        Err(e) => {
            return Err(e).with_context(|| {
                format!("reading {}", file.display())
            });
        }
    };
    let parse = |text: &str| {
        let (w, h) = text.trim().split_once('x')?;
        Some((
            w.parse::<u32>().ok()?.max(LEAST_SIZE.0),
            h.parse::<u32>().ok()?.max(LEAST_SIZE.1),
        ))
    };
    parse(&text).ok_or_else(|| {
        chief::unparsed(
            &file,
            "it does not hold a size such as 1920x1080",
        )
    })
}

/// Saves the size once resizing has stopped.
pub(crate) fn remember_size(
    time: Res<Time>,
    view: Res<ViewFolder>,
    mut resizes: MessageReader<WindowResized>,
    mut pending: Local<Option<(f32, (u32, u32))>>,
) {
    if let Some(r) = resizes.read().last() {
        *pending = Some((
            time.elapsed_secs(),
            (r.width as u32, r.height as u32),
        ));
    }
    if let Some((at, (w, h))) = *pending
        && time.elapsed_secs() - at > 0.8
    {
        if std::fs::create_dir_all(&view.0).is_ok() {
            let _ = std::fs::write(
                size_file(&view.0),
                format!("{w}x{h}"),
            );
        }
        *pending = None;
    }
}

/// The frames drawn after an input. The UI shows some of what an
/// input changes a frame or two later, as a field that grows by the
/// line just typed, and the reactive loop would draw that only at its
/// next tick.
const SETTLE_FRAMES: u8 = 4;

/// Draws the next frames at the display's rate after a key, a typed
/// text, a button or a scroll.
fn settle_after_input(
    mut keys: MessageReader<KeyboardInput>,
    mut ime: MessageReader<Ime>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut wheel: MessageReader<MouseWheel>,
    mut left: Local<u8>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let inputs = keys.read().count()
        + ime.read().count()
        + buttons.read().count()
        + wheel.read().count();
    if inputs > 0 {
        *left = SETTLE_FRAMES;
    }
    if *left > 0 {
        *left -= 1;
        redraw.write(RequestRedraw);
    }
}

pub(crate) fn winit_settings() -> WinitSettings {
    WinitSettings {
        focused_mode: UpdateMode::reactive(Duration::from_millis(50)),
        unfocused_mode: UpdateMode::reactive_low_power(
            Duration::from_millis(250),
        ),
    }
}

/// Wakes the reactive loop when the connection delivers a frame,
/// rather than at the loop's next timeout.
fn wake_on_frames(
    proxy: Res<EventLoopProxyWrapper>,
    mut commands: Commands,
) {
    let proxy = (**proxy).clone();
    commands.insert_resource(Wake::new(move || {
        // Fails only once the event loop has ended.
        let _ = proxy.send_event(WinitUserEvent::WakeUp);
    }));
}

fn intercept_close(
    mut closes: MessageReader<WindowCloseRequested>,
    mut commands: Commands,
) {
    if closes.read().count() > 0 {
        commands.queue(quit);
    }
}

pub(crate) fn quit(world: &mut World) {
    crate::saving::close(world);
}

#[cfg(test)]
mod tests {
    use bevy::app::AppExit;
    use bevy::ecs::query::With;
    use bevy::state::app::StatesPlugin;
    use bevy::window::PrimaryWindow;
    use hamlet_testing::Scratch;

    use super::*;

    fn app(tag: &str) -> (App, Scratch) {
        let dir = Scratch::new(tag);
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .add_message::<WindowCloseRequested>()
            .add_message::<WindowResized>()
            .init_resource::<Time>()
            .insert_resource(ViewFolder(dir.join("view")));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.add_plugins(plugin);
        app.update();
        (app, dir)
    }

    fn window(app: &mut App) -> Window {
        let world = app.world_mut();
        world
            .query_filtered::<&Window, With<PrimaryWindow>>()
            .single(world)
            .unwrap()
            .clone()
    }

    #[test]
    fn closing_ends_only_the_window() {
        let (mut app, _dir) = app("window-close");
        let primary = app.world_mut()
            .query_filtered::<bevy::ecs::entity::Entity, With<PrimaryWindow>>()
            .single(app.world()).unwrap();
        app.world_mut()
            .write_message(WindowCloseRequested { window: primary });
        app.update();
        assert_eq!(app.should_exit(), Some(AppExit::Success));
    }

    #[test]
    fn resizing_is_kept_in_the_view_folder_and_read_at_launch() {
        let (mut app, dir) = app("window-view-size");
        let primary = app.world_mut()
            .query_filtered::<bevy::ecs::entity::Entity, With<PrimaryWindow>>()
            .single(app.world()).unwrap();
        app.world_mut().write_message(WindowResized {
            window: primary,
            width: 1420.0,
            height: 810.0,
        });
        app.update();
        assert!(!dir.join("view/window").exists());
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(1));
        app.update();
        assert_eq!(
            std::fs::read_to_string(dir.join("view/window")).unwrap(),
            "1420x810"
        );
        assert!(!dir.join("window").exists());
        let mut relaunched = App::new();
        relaunched
            .add_plugins(window_plugin(&dir.join("view")).unwrap());
        let window = window(&mut relaunched);
        assert_eq!(window.resolution.width(), 1420.0);
        assert_eq!(window.resolution.height(), 810.0);
    }

    #[test]
    fn a_size_that_does_not_parse_is_refused_and_left() {
        let dir = Scratch::new("window-unparsed");
        assert_eq!(saved_size(&dir).unwrap(), DEFAULT_SIZE);
        std::fs::write(size_file(&dir), "wide").unwrap();
        let error = window_plugin(&dir).err().unwrap().to_string();
        assert!(
            error.starts_with(&format!(
                "{} does not parse",
                size_file(&dir).display()
            )),
            "{error}"
        );
        assert_eq!(
            std::fs::read_to_string(size_file(&dir)).unwrap(),
            "wide"
        );
    }
}
