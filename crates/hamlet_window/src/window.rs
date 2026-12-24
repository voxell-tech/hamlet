//! The window's size and closing, independent of the server.

use std::num::NonZero;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use bevy::app::{App, Last, Startup, Update};
use bevy::ecs::message::{MessageReader, MessageWriter};
use bevy::ecs::query::With;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::{
    resource_changed, resource_exists,
};
use bevy::ecs::system::{Commands, Local, Query, Res, ResMut};
use bevy::ecs::world::World;
use bevy::input::keyboard::KeyboardInput;
use bevy::input::mouse::{MouseButtonInput, MouseWheel};
use bevy::state::state::{NextState, OnEnter, State};
use bevy::time::Time;
use bevy::window::{
    CursorMoved, ExitCondition, Ime, PresentMode, PrimaryWindow,
    RequestRedraw, Window, WindowCloseRequested, WindowOccluded,
    WindowPlugin, WindowResizeConstraints, WindowResized,
    WindowResolution,
};
use bevy::winit::{
    EventLoopProxyWrapper, UpdateMode, WinitSettings, WinitUserEvent,
};
use hamlet_core::client::ViewFolder;
use hamlet_core::client::connection::Wake;
use hamlet_core::display::{
    FrameCap, Interaction, Pacing, PacingEval, UiPace, Vsync,
    WindowFocus,
};
use hamlet_core::remember::{RememberAppExt, replace, unparsed};
use hamlet_core::ui::frames::FrameNeed;

use crate::chrome;

/// The size the window opens at until the chief has resized it once.
const DEFAULT_SIZE: (u32, u32) = (1920, 1080);

/// The least size of the window.
const LEAST_SIZE: (u32, u32) = (1180, 680);

pub fn plugin(app: &mut App) {
    app.init_resource::<FrameNeed>()
        .remember_as::<Vsync, _>(
            "vsync",
            |vsync| vsync.0,
            |vsync, kept| vsync.0 = kept,
        )
        .remember::<FrameCap>("frame_cap")
        .insert_resource(sleeping_settings())
        // Here too for an app without the input and window plugins.
        .add_message::<KeyboardInput>()
        .add_message::<Ime>()
        .add_message::<MouseButtonInput>()
        .add_message::<MouseWheel>()
        .add_message::<CursorMoved>()
        .add_message::<WindowResized>()
        .add_message::<WindowOccluded>()
        .add_message::<RequestRedraw>()
        .add_systems(
            Startup,
            wake_on_frames
                .run_if(resource_exists::<EventLoopProxyWrapper>),
        )
        .add_systems(
            Update,
            (
                intercept_close,
                remember_size,
                choose_interaction,
                choose_focus,
                sync.run_if(resource_changed::<Vsync>),
            ),
        )
        .add_systems(OnEnter(Pacing::Sleeping), sleep)
        .add_systems(OnEnter(Pacing::Waiting), wait)
        .add_systems(OnEnter(Pacing::Behind), behind)
        .add_systems(OnEnter(Pacing::Sixty), animate)
        .add_systems(OnEnter(Pacing::Interactive), interact)
        .add_systems(
            Last,
            (evaluate_ui_pace.in_set(PacingEval), limit_frames),
        );
}

fn size_file(view: &Path) -> PathBuf {
    view.join("window")
}

fn present_mode(vsync: bool) -> PresentMode {
    if vsync {
        PresentMode::AutoVsync
    } else {
        PresentMode::AutoNoVsync
    }
}

/// Has the window wait for the display, or not, as [`Vsync`] says.
fn sync(
    vsync: Res<Vsync>,
    mut windows: Query<&mut Window, With<PrimaryWindow>>,
) {
    for mut window in &mut windows {
        window.present_mode = present_mode(vsync.0);
    }
}

/// When a frame starts, given the last frame's start and the current
/// interval, so a pace change uses the new interval at once.
fn frame_start(
    last: Option<Instant>,
    now: Instant,
    interval: Duration,
) -> Instant {
    last.map_or(now, |last| (last + interval).max(now))
}

/// The interval between frames for the cap and pace in force, never
/// shorter than the sixty frames a second ceiling.
fn frame_interval(cap: FrameCap, pacing: Pacing) -> Duration {
    let sixty = Duration::from_secs_f64(1.0 / 60.0);
    let pace = match pacing {
        Pacing::Sixty => sixty,
        Pacing::Sleeping
        | Pacing::Waiting
        | Pacing::Behind
        | Pacing::Interactive => Duration::ZERO,
    };
    cap.interval().max(pace).max(sixty)
}

/// How far past its time a thread's sleep has lately woken: by
/// milliseconds on some systems, by microseconds on others.
struct Overslept(Duration);

impl Overslept {
    /// The most of a wait that is spun through rather than slept.
    const MOST: Duration = Duration::from_millis(2);

    /// Counts a sleep that woke `late`: a later one at once, an
    /// earlier one little by little.
    fn count(&mut self, late: Duration) {
        const EASE: Duration = Duration::from_micros(20);
        self.0 =
            late.max(self.0.saturating_sub(EASE)).min(Self::MOST);
    }
}

impl Default for Overslept {
    fn default() -> Self {
        Self(Self::MOST)
    }
}

/// Delays the end of a frame until the active cap's interval has
/// passed since the last one.
fn limit_frames(
    cap: Res<FrameCap>,
    pacing: Res<State<Pacing>>,
    mut last: Local<Option<Instant>>,
    mut overslept: Local<Overslept>,
) {
    let interval = frame_interval(*cap, *pacing.get());
    let now = Instant::now();
    // Behind, as after an idle wait, there are no frames to catch up.
    let start = frame_start(*last, now, interval);
    if start > now {
        // The last of the wait, as much as a sleep may overshoot, is
        // a spin-wait.
        if let Some(rest) = (start - now).checked_sub(overslept.0) {
            std::thread::sleep(rest);
            overslept.count(now.elapsed().saturating_sub(rest));
        }
        while Instant::now() < start {
            std::hint::spin_loop();
        }
    }
    *last = Some(start);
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
            present_mode: present_mode(Vsync::default().0),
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
        unparsed(&file, "it does not hold a size such as 1920x1080")
    })
}

/// Saves the size once resizing has stopped.
pub(crate) fn remember_size(
    time: Res<Time>,
    view: Res<ViewFolder>,
    mut resizes: MessageReader<WindowResized>,
    mut pending: Local<Option<(f32, (u32, u32))>>,
    frames: Res<FrameNeed>,
) {
    // A minimized window on Windows says it is 0x0, which is not a
    // size to open at.
    if let Some(r) = resizes
        .read()
        .filter(|r| r.width > 0.0 && r.height > 0.0)
        .last()
    {
        *pending = Some((
            time.elapsed_secs(),
            (r.width as u32, r.height as u32),
        ));
    }
    if let Some((at, (w, h))) = *pending
        && time.elapsed_secs() - at > 0.8
    {
        if std::fs::create_dir_all(&view.0).is_ok() {
            // A size cut short would keep the window from opening.
            let size = format!("{w}x{h}");
            let _ = replace(&size_file(&view.0), &size);
        }
        *pending = None;
    }
    if pending.is_some() {
        frames.need();
    }
}

/// The frames kept interactive after an input, its own frame
/// included. One more redraw then settles the return to idle.
const SETTLE_FRAMES: u8 = 4;

/// The seconds after an input during which UI timers, tooltips and
/// scroll bars may still need frames.
const UI_GRACE: f32 = 1.5;

fn choose_interaction(
    interaction: Res<State<Interaction>>,
    mut keys: MessageReader<KeyboardInput>,
    mut ime: MessageReader<Ime>,
    mut buttons: MessageReader<MouseButtonInput>,
    mut wheel: MessageReader<MouseWheel>,
    mut cursors: MessageReader<CursorMoved>,
    mut resizes: MessageReader<WindowResized>,
    mut left: Local<u8>,
    mut grace: Local<f32>,
    mut next: ResMut<NextState<Interaction>>,
    frames: Res<FrameNeed>,
    mut redraw: MessageWriter<RequestRedraw>,
    time: Res<Time>,
) {
    let inputs = keys.read().count()
        + ime.read().count()
        + buttons.read().count()
        + wheel.read().count()
        + cursors.read().count();
    let resized = resizes.read().count() > 0;
    if inputs > 0 {
        *left = SETTLE_FRAMES;
    }
    if inputs > 0 || resized {
        *grace = UI_GRACE;
    }
    *grace = (*grace - time.delta_secs()).max(0.0);
    if *grace > 0.0 {
        frames.need();
    }
    let active = *left > 0;
    let want = if active {
        *left -= 1;
        Interaction::Active
    } else {
        Interaction::Idle
    };
    let changed = interaction.get() != &want;
    if changed {
        next.set(want);
    }
    // Let the frames that show a field growing after an input draw
    // even while the window is otherwise sleeping.
    if changed || active {
        redraw.write(RequestRedraw);
    }
}

fn choose_focus(
    windows: Query<&Window, With<PrimaryWindow>>,
    focus: Res<State<WindowFocus>>,
    mut next: ResMut<NextState<WindowFocus>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    let want = if windows.iter().next().is_some_and(|w| !w.focused) {
        WindowFocus::Unfocused
    } else {
        WindowFocus::Focused
    };
    if focus.get() != &want {
        next.set(want);
        redraw.write(RequestRedraw);
    }
}

/// Runs in Last, after the Update systems that write Interaction and
/// WindowFocus, so every source state settles together at the next
/// StateTransition; their RequestRedraw wakes a sleeping window for
/// that frame.
fn evaluate_ui_pace(
    frames: Res<FrameNeed>,
    pace: Res<State<UiPace>>,
    windows: Query<(), With<PrimaryWindow>>,
    mut occlusions: MessageReader<WindowOccluded>,
    mut covered: Local<bool>,
    mut next: ResMut<NextState<UiPace>>,
    mut redraw: MessageWriter<RequestRedraw>,
) {
    for occlusion in occlusions.read() {
        if windows.contains(occlusion.window) {
            *covered = occlusion.occluded;
        }
    }
    let busy = frames.take();
    let glows = frames.take_later_if_seen();
    let waiting = frames.take_later() || glows && !*covered;
    let want = if busy {
        UiPace::Busy
    } else if waiting {
        UiPace::Waiting
    } else {
        UiPace::Idle
    };
    if pace.get() != &want {
        next.set(want);
        redraw.write(RequestRedraw);
    }
}

/// How long the window waits between frames while unfocused and only
/// visible world or UI motion is shown.
const BEHIND_WAIT: Duration = Duration::from_millis(250);

/// How long the window waits between ticks while a delayed task such
/// as a settings write or a page going to sleep is pending.
const WAITING_WAIT: Duration = Duration::from_millis(250);

fn sleeping_settings() -> WinitSettings {
    let mode = UpdateMode::reactive_low_power(Duration::MAX);
    WinitSettings {
        focused_mode: mode,
        unfocused_mode: mode,
    }
}

fn behind_settings() -> WinitSettings {
    WinitSettings {
        focused_mode: UpdateMode::Continuous,
        unfocused_mode: UpdateMode::reactive_low_power(BEHIND_WAIT),
    }
}

fn waiting_settings() -> WinitSettings {
    let mode = UpdateMode::reactive_low_power(WAITING_WAIT);
    WinitSettings {
        focused_mode: mode,
        unfocused_mode: mode,
    }
}

fn sleep(mut winit: ResMut<WinitSettings>) {
    *winit = sleeping_settings();
}

fn wait(mut winit: ResMut<WinitSettings>) {
    *winit = waiting_settings();
}

fn behind(mut winit: ResMut<WinitSettings>) {
    *winit = behind_settings();
}

fn animate(mut winit: ResMut<WinitSettings>) {
    *winit = WinitSettings::continuous();
}

fn interact(mut winit: ResMut<WinitSettings>) {
    *winit = WinitSettings::continuous();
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
    use bevy::ecs::message::Messages;
    use bevy::ecs::query::With;
    use bevy::state::app::StatesPlugin;
    use bevy::window::PrimaryWindow;
    use hamlet_core::testing::Scratch;

    use super::*;

    fn app(tag: &str) -> (App, Scratch) {
        let dir = Scratch::new(tag);
        let mut app = App::new();
        app.add_plugins(StatesPlugin)
            .add_plugins(hamlet_core::display::plugin)
            .add_message::<WindowCloseRequested>()
            .add_message::<WindowResized>()
            .init_resource::<Time>()
            .insert_resource(ViewFolder(dir.join("view")));
        app.world_mut().spawn((Window::default(), PrimaryWindow));
        app.add_plugins(plugin);
        app.update();
        // Let the remembered defaults settle so their pending write
        // does not keep the window waiting in later assertions.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(Duration::from_secs(1));
        app.update();
        app.update();
        app.world_mut()
            .resource_mut::<Messages<RequestRedraw>>()
            .clear();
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

    fn modes(app: &App) -> (UpdateMode, UpdateMode) {
        let settings = app.world().resource::<WinitSettings>();
        (settings.focused_mode, settings.unfocused_mode)
    }

    fn asked_redraw(app: &mut App) -> bool {
        let mut messages =
            app.world_mut().resource_mut::<Messages<RequestRedraw>>();
        let asked = !messages.is_empty();
        messages.clear();
        asked
    }

    #[test]
    fn sleeping_waits_only_for_events() {
        let (app, _dir) = app("window-sleeping");
        let asleep = UpdateMode::reactive_low_power(Duration::MAX);
        assert_eq!(modes(&app), (asleep, asleep));
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Sleeping
        );
    }

    #[test]
    fn visible_and_interactive_paces_run_continuously() {
        let (mut app, _dir) = app("window-active-paces");
        app.world_mut()
            .resource_mut::<NextState<hamlet_core::display::WorldPace>>()
            .set(hamlet_core::display::WorldPace::Near);
        app.update();
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Sixty
        );
        assert_eq!(
            modes(&app),
            (UpdateMode::Continuous, UpdateMode::Continuous)
        );

        app.world_mut()
            .resource_mut::<NextState<Interaction>>()
            .set(Interaction::Active);
        app.update();
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Interactive
        );
        assert_eq!(
            modes(&app),
            (UpdateMode::Continuous, UpdateMode::Continuous)
        );
    }

    #[test]
    fn unfocused_world_uses_the_low_power_tick() {
        let (mut app, _dir) = app("window-unfocused");
        app.world_mut()
            .resource_mut::<NextState<hamlet_core::display::WorldPace>>()
            .set(hamlet_core::display::WorldPace::Near);
        app.update();
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Sixty
        );
        let world = app.world_mut();
        world
            .query_filtered::<&mut Window, With<PrimaryWindow>>()
            .single_mut(world)
            .unwrap()
            .focused = false;
        app.update();
        app.update();
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Behind
        );
        assert_eq!(
            modes(&app),
            (
                UpdateMode::Continuous,
                UpdateMode::reactive_low_power(BEHIND_WAIT),
            )
        );
    }

    #[test]
    fn ui_frame_requests_run_until_quiet() {
        let (mut app, _dir) = app("window-ui-frames");
        app.world_mut().resource_mut::<FrameNeed>().need();
        app.update();
        assert!(asked_redraw(&mut app));
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Sleeping
        );
        app.update();
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Sixty
        );
        assert_eq!(
            modes(&app),
            (UpdateMode::Continuous, UpdateMode::Continuous)
        );
        app.update();
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Sleeping
        );
        assert_eq!(
            modes(&app),
            (
                UpdateMode::reactive_low_power(Duration::MAX),
                UpdateMode::reactive_low_power(Duration::MAX),
            )
        );
    }

    #[test]
    fn frame_interval_caps_interactive_at_sixty() {
        let sixty = Duration::from_secs_f64(1.0 / 60.0);
        let thirty = Duration::from_secs_f64(1.0 / 30.0);
        assert_eq!(
            frame_interval(FrameCap::Sixty, Pacing::Interactive),
            sixty
        );
        assert_eq!(
            frame_interval(FrameCap::Sixty, Pacing::Sixty),
            sixty
        );
        assert_eq!(
            frame_interval(FrameCap::Thirty, Pacing::Interactive),
            thirty
        );
        assert_eq!(
            frame_interval(FrameCap::Thirty, Pacing::Sixty),
            thirty
        );
    }

    #[test]
    fn sixty_cap_does_not_carry_thirty_interval_into_interactive() {
        let base = Instant::now();
        let thirty = Duration::from_secs_f64(1.0 / 30.0);
        let sixty = Duration::from_secs_f64(1.0 / 60.0);
        let last = frame_start(None, base, thirty);
        let now = base + Duration::from_millis(18);
        assert_eq!(frame_start(Some(last), now, sixty), now);
        let early = base + Duration::from_millis(10);
        assert_eq!(
            frame_start(Some(last), early, sixty),
            last + sixty
        );
    }

    #[test]
    fn pending_timers_tick_at_low_power_then_sleep() {
        let (mut app, _dir) = app("window-waiting");
        app.world().resource::<FrameNeed>().later();
        app.update();
        assert!(asked_redraw(&mut app));
        app.update();
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Waiting
        );
        let tick = UpdateMode::reactive_low_power(WAITING_WAIT);
        assert_eq!(modes(&app), (tick, tick));
        app.update();
        assert_eq!(
            app.world().resource::<State<Pacing>>().get(),
            &Pacing::Sleeping
        );
        let asleep = UpdateMode::reactive_low_power(Duration::MAX);
        assert_eq!(modes(&app), (asleep, asleep));
    }

    #[test]
    fn a_glow_wakes_only_a_window_that_is_seen() {
        let (mut app, _dir) = app("window-glow");
        let window = app
            .world_mut()
            .query_filtered::<bevy::ecs::entity::Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        for (occluded, want) in
            [(true, Pacing::Sleeping), (false, Pacing::Waiting)]
        {
            app.world_mut()
                .write_message(WindowOccluded { window, occluded });
            for _ in 0..3 {
                app.world().resource::<FrameNeed>().later_if_seen();
                app.update();
            }
            let pacing = app.world().resource::<State<Pacing>>();
            assert_eq!(pacing.get(), &want);
        }
    }

    #[test]
    fn input_keeps_four_frames_interactive_then_settles() {
        let (mut app, _dir) = app("window-input-settles");
        let primary = app
            .world_mut()
            .query_filtered::<bevy::ecs::entity::Entity, With<PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        app.world_mut().write_message(CursorMoved {
            window: primary,
            position: bevy::math::Vec2::ZERO,
            delta: None,
        });
        for _ in 0..SETTLE_FRAMES {
            app.update();
            assert!(asked_redraw(&mut app));
        }
        assert_eq!(
            app.world().resource::<State<Interaction>>().get(),
            &Interaction::Active
        );
        app.update();
        assert!(asked_redraw(&mut app));
        assert_eq!(
            app.world().resource::<State<Interaction>>().get(),
            &Interaction::Active
        );
        app.update();
        assert!(!asked_redraw(&mut app));
        assert_eq!(
            app.world().resource::<State<Interaction>>().get(),
            &Interaction::Idle
        );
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
