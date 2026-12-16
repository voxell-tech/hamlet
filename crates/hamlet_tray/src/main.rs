//! `hamlet_tray`: Hamlet's icon in the tray, or the menu bar on a
//! Mac, for as long as the realm's server runs. It holds the server's
//! process, so it leaves the moment that process ends and never
//! before, however long the server hangs; its menu says whether the
//! server answers. The menu opens a window on the server, stops it,
//! and ends at once one that is stopping or silent. `hamlet`,
//! `hamlet_launch` and `hamlet dev` start it beside the server. One
//! tray shows a realm: each holds `tray.lock` in the realm's folder.
//! Given `--close-windows`, as `hamlet dev` passes it, the windows it
//! opened close when the server ends.

#![windows_subsystem = "windows"]

use std::ops::ControlFlow;
use std::path::PathBuf;
use std::process::{Child, ExitCode};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use hamlet_cli::process::server::{Condition, Held};
use hamlet_cli::{launch, process, tray};
use image::ImageFormat;
use image::imageops::FilterType;
use tray_icon::menu::{
    Menu, MenuEvent, MenuItem, PredefinedMenuItem,
};
use tray_icon::{
    Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent,
};

/// The logo on its rounded tile, as the window shows it.
const LOGO: &[u8] =
    include_bytes!("../../hamlet_desktop/src/icon.png");

/// The icon's side in pixels, sharp on a Mac's Retina menu bar.
const SIDE: u32 = 64;

/// The longest one wait for the server's end lasts, after which the
/// tray reaps the windows that closed.
const LOOK: Duration = Duration::from_millis(500);

/// How often the tray asks the server to answer.
const PROBE: Duration = Duration::from_secs(5);

/// The unanswered asks in a row that make a server silent: one can
/// be a busy moment.
const MISSES: u32 = 2;

const RUNNING: &str = "Hamlet is running";
const SILENT: &str = "Hamlet is not responding";
const STOPPING: &str = "Hamlet is stopping";

const OPEN: &str = "open";
const STOP: &str = "stop";
const FORCE: &str = "force";

#[expect(
    clippy::print_stderr,
    reason = "run from a terminal, it says why it failed"
)]
fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Error: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<()> {
    let mut args = std::env::args().skip(1);
    let windows = match (args.next().as_deref(), args.next()) {
        (None, _) => Windows::Left,
        (Some("--close-windows"), None) => Windows::Closed,
        _ => anyhow::bail!("usage: hamlet_tray [--close-windows]"),
    };
    let home = process::home()?;
    // Another tray shows this realm.
    let Some(_lock) = tray::hold(&home)? else {
        return Ok(());
    };
    let found = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(Held::find(&home))?;
    let Some(server) = found else {
        return Ok(());
    };
    platform::run(Shown {
        home,
        // Shared with the thread that waits for its end, which blocks
        // there while the menu stops it.
        server: Arc::new(server),
        windows,
    })
}

/// What the tray shows and keeps.
struct Shown {
    home: PathBuf,
    server: Arc<Held>,
    windows: Windows,
}

/// What becomes of the windows the tray opened once the server ends.
#[derive(Clone, Copy)]
enum Windows {
    /// Left open in their own sessions, as `hamlet` leaves its own.
    Left,
    Closed,
}

/// What the chief asks of the tray.
#[derive(Clone, Copy)]
enum Action {
    Open,
    Stop,
    ForceStop,
}

impl Action {
    fn failure(self) -> &'static str {
        match self {
            Self::Open => "Hamlet could not open a window",
            Self::Stop => "Hamlet could not stop",
            Self::ForceStop => "Hamlet could not force a stop",
        }
    }
}

/// What the tray's loop is woken with.
enum Event {
    Asked(Action),
    /// A wait for the server's end that timed out.
    Looked,
    /// The server's process ended, which alone ends the tray.
    Ended,
    Probed(Condition),
}

/// What sends the tray's loop an [`Event`] from another thread.
trait Wake: Clone + Send + Sync + 'static {
    fn wake(&self, event: Event);
}

/// The icon and its menu, on the loop's thread.
struct Tray {
    shown: Shown,
    opened: Vec<Child>,
    condition: Condition,
    /// Whether the chief asked the server to stop.
    has_asked_stop: bool,
    /// What the menu shows: each change to an item redraws a
    /// StatusNotifierItem's menu, so only a change is made.
    offer: Offer,
    menu: Menu,
    status: MenuItem,
    open: MenuItem,
    stop: MenuItem,
    /// In the menu only while the server is stopping or silent.
    force: MenuItem,
    icon: TrayIcon,
}

/// What the menu offers of a server.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Offer {
    status: &'static str,
    can_open: bool,
    can_stop: bool,
}

impl Offer {
    fn of(condition: Condition, has_asked_stop: bool) -> Self {
        let status = match condition {
            Condition::Stopping => STOPPING,
            _ if has_asked_stop => STOPPING,
            Condition::Silent => SILENT,
            Condition::Answering => RUNNING,
        };
        Self {
            status,
            can_open: status == RUNNING,
            can_stop: condition != Condition::Stopping
                && !has_asked_stop,
        }
    }

    fn has_force(self) -> bool {
        self.status != RUNNING
    }
}

impl Tray {
    fn new(shown: Shown, wake: impl Wake) -> Result<Self> {
        let status = MenuItem::new(RUNNING, false, None);
        let open = MenuItem::with_id(OPEN, "Open Window", true, None);
        let stop = MenuItem::with_id(STOP, "Stop Hamlet", true, None);
        let force =
            MenuItem::with_id(FORCE, "Force Stop", true, None);
        let menu = Menu::with_items(&[
            &status,
            &PredefinedMenuItem::separator(),
            &open,
            &stop,
        ])?;
        let chosen = wake.clone();
        // muda keeps its one handler as an Arc.
        MenuEvent::set_event_handler(Some(Arc::new(
            move |event: MenuEvent| {
                let action = match event.id.as_ref() {
                    OPEN => Action::Open,
                    STOP => Action::Stop,
                    FORCE => Action::ForceStop,
                    _ => return,
                };
                chosen.wake(Event::Asked(action));
            },
        )));
        let clicked = wake.clone();
        TrayIconEvent::set_event_handler(Some(
            move |event: TrayIconEvent| {
                // A StatusNotifierItem's host keeps the menu for the
                // other button, and passes a left click to the app.
                // Elsewhere a click opens the menu.
                if cfg!(not(any(target_os = "macos", windows)))
                    && matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            ..
                        }
                    )
                {
                    clicked.wake(Event::Asked(Action::Open));
                }
            },
        ));
        let builder = TrayIconBuilder::new()
            .with_id("hamlet")
            .with_icon(icon()?)
            .with_tooltip(tooltip(RUNNING, &shown))
            .with_menu(Box::new(menu.clone()));
        // A StatusNotifierItem is named by its title; a Mac would
        // write it beside the icon.
        #[cfg(not(any(target_os = "macos", windows)))]
        let builder = builder.with_title("Hamlet");
        let icon = builder.build()?;
        watch(shown.server.clone(), wake.clone());
        probe(&shown, wake)?;
        Ok(Self {
            shown,
            opened: Vec::new(),
            condition: Condition::Answering,
            has_asked_stop: false,
            offer: Offer::of(Condition::Answering, false),
            menu,
            status,
            open,
            stop,
            force,
            icon,
        })
    }

    fn handle(&mut self, event: Event) -> ControlFlow<()> {
        match event {
            Event::Asked(action) => self.act(action),
            Event::Probed(condition) => self.condition = condition,
            Event::Looked => {
                self.opened.retain_mut(|window| {
                    matches!(window.try_wait(), Ok(None))
                });
            }
            Event::Ended => return self.leave(),
        }
        self.show();
        ControlFlow::Continue(())
    }

    fn act(&mut self, action: Action) {
        let server = &self.shown.server;
        let done = match action {
            // A click on Linux asks whatever the menu offers.
            Action::Open if !self.offer.can_open => return,
            Action::Open => process::open_window(server.address())
                .map(|window| self.opened.push(window)),
            Action::Stop => server
                .ask_to_stop()
                .map(|()| self.has_asked_stop = true),
            Action::ForceStop => server.force_stop(),
        };
        if let Err(error) = done {
            // On a thread of its own, so the tray still leaves when
            // the server ends while the dialog is open.
            std::thread::spawn(move || {
                launch::show(action.failure(), &error);
            });
        }
    }

    /// The menu and tooltip, as the server now fares.
    fn show(&mut self) {
        let (was, now) = (
            self.offer,
            Offer::of(self.condition, self.has_asked_stop),
        );
        if now.status != was.status {
            self.status.set_text(now.status);
            let _ = self
                .icon
                .set_tooltip(Some(tooltip(now.status, &self.shown)));
        }
        if now.can_open != was.can_open {
            self.open.set_enabled(now.can_open);
        }
        if now.can_stop != was.can_stop {
            self.stop.set_enabled(now.can_stop);
        }
        if now.has_force() != was.has_force() {
            // The menu holds the item, so neither fails.
            let _ = if now.has_force() {
                self.menu.append(&self.force)
            } else {
                self.menu.remove(&self.force)
            };
        }
        self.offer = now;
    }

    /// Clears what the ended server left, and closes the tray's
    /// windows if it was told to.
    fn leave(&mut self) -> ControlFlow<()> {
        // A server ended at once leaves its record.
        let _ = self.shown.server.forget();
        if let Windows::Closed = self.shown.windows {
            for window in &mut self.opened {
                // A window that will not close is left.
                let _ = process::end_window(window);
            }
        }
        ControlFlow::Break(())
    }
}

fn tooltip(status: &str, shown: &Shown) -> String {
    format!("{status} in {}", shown.home.display())
}

/// Wakes the loop with [`Event::Looked`] after each wait for the
/// server's end, and with [`Event::Ended`] once it has ended.
fn watch(server: Arc<Held>, wake: impl Wake) {
    std::thread::spawn(move || {
        loop {
            // A wait that fails says nothing of the server: only its
            // end ends the tray.
            let has_ended =
                server.has_ended(LOOK).unwrap_or_else(|_| {
                    std::thread::sleep(LOOK);
                    false
                });
            if has_ended {
                wake.wake(Event::Ended);
                return;
            }
            wake.wake(Event::Looked);
        }
    });
}

/// Wakes the loop with [`Event::Probed`] as the server's condition
/// is found, every [`PROBE`], for as long as the tray runs.
fn probe(shown: &Shown, wake: impl Wake) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let server = shown.server.clone();
    std::thread::spawn(move || {
        let mut misses = 0;
        let mut next = Instant::now() + PROBE;
        loop {
            // A silent server's ask takes time of its own, so the
            // asks start PROBE apart rather than PROBE after the
            // last.
            std::thread::sleep(
                next.saturating_duration_since(Instant::now()),
            );
            next += PROBE;
            let condition = runtime.block_on(server.condition());
            misses = match condition {
                Condition::Silent => misses + 1,
                _ => 0,
            };
            if condition != Condition::Silent || misses >= MISSES {
                wake.wake(Event::Probed(condition));
            }
        }
    });
    Ok(())
}

fn icon() -> Result<Icon> {
    let logo =
        image::load_from_memory_with_format(LOGO, ImageFormat::Png)?
            .resize_exact(SIDE, SIDE, FilterType::Lanczos3)
            .into_rgba8();
    Ok(Icon::from_rgba(logo.into_raw(), SIDE, SIDE)?)
}

/// The tray on Linux and the BSDs, whose StatusNotifierItem answers
/// D-Bus on a thread of its own: this one only waits for events.
#[cfg(not(any(target_os = "macos", windows)))]
mod platform {
    use std::sync::mpsc::{Sender, channel};

    use anyhow::Result;

    use super::{Event, Shown, Tray, Wake};

    impl Wake for Sender<Event> {
        fn wake(&self, event: Event) {
            // A loop that has ended has no one to tell.
            let _ = self.send(event);
        }
    }

    pub(super) fn run(shown: Shown) -> Result<()> {
        let (wake, events) = channel();
        let mut tray = Tray::new(shown, wake)?;
        for event in events {
            if tray.handle(event).is_break() {
                break;
            }
        }
        Ok(())
    }
}

/// The tray on Windows and macOS, whose icon takes its events in a
/// loop on its thread: the main thread on a Mac.
#[cfg(any(target_os = "macos", windows))]
mod platform {
    use anyhow::Result;
    use winit::application::ApplicationHandler;
    use winit::event::{StartCause, WindowEvent};
    use winit::event_loop::{
        ActiveEventLoop, EventLoop, EventLoopProxy,
    };
    use winit::window::WindowId;

    use super::{Event, Shown, Tray, Wake};

    impl Wake for EventLoopProxy<Event> {
        fn wake(&self, event: Event) {
            // A loop that has ended has no one to tell.
            let _ = self.send_event(event);
        }
    }

    pub(super) fn run(shown: Shown) -> Result<()> {
        let event_loop = event_loop()?;
        let mut looping = Looping {
            shown: Some(shown),
            wake: event_loop.create_proxy(),
            tray: None,
            failed: None,
        };
        event_loop.run_app(&mut looping)?;
        looping.failed.map_or(Ok(()), Err)
    }

    /// A menu bar item alone: no Dock icon and no menu of its own.
    #[cfg(target_os = "macos")]
    fn event_loop() -> Result<EventLoop<Event>> {
        use winit::platform::macos::{
            ActivationPolicy, EventLoopBuilderExtMacOS,
        };

        let mut builder = EventLoop::with_user_event();
        builder
            .with_activation_policy(ActivationPolicy::Accessory)
            .with_default_menu(false);
        Ok(builder.build()?)
    }

    #[cfg(windows)]
    fn event_loop() -> Result<EventLoop<Event>> {
        Ok(EventLoop::with_user_event().build()?)
    }

    /// The loop's state: what the tray will show, then the tray once
    /// the loop runs.
    struct Looping {
        shown: Option<Shown>,
        wake: EventLoopProxy<Event>,
        tray: Option<Tray>,
        failed: Option<anyhow::Error>,
    }

    impl ApplicationHandler<Event> for Looping {
        fn new_events(
            &mut self,
            event_loop: &ActiveEventLoop,
            cause: StartCause,
        ) {
            // A Mac takes the icon only once its loop runs.
            if cause != StartCause::Init {
                return;
            }
            let Some(shown) = self.shown.take() else {
                return;
            };
            match Tray::new(shown, self.wake.clone()) {
                Ok(tray) => self.tray = Some(tray),
                Err(error) => {
                    self.failed = Some(error);
                    event_loop.exit();
                }
            }
        }

        fn resumed(&mut self, _: &ActiveEventLoop) {}

        fn window_event(
            &mut self,
            _: &ActiveEventLoop,
            _: WindowId,
            _: WindowEvent,
        ) {
        }

        fn user_event(
            &mut self,
            event_loop: &ActiveEventLoop,
            event: Event,
        ) {
            if let Some(tray) = &mut self.tray
                && tray.handle(event).is_break()
            {
                // The icon leaves the tray before the loop ends.
                self.tray = None;
                event_loop.exit();
            }
        }
    }
}
