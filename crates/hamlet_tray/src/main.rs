//! `hamlet_tray`: Hamlet's icon in the tray, or the menu bar on a
//! Mac, for as long as the realm's server serves. Its menu opens a
//! window on the server and stops it. `hamlet`, `hamlet_launch` and
//! `hamlet dev` start it beside the server, and it leaves once the
//! server is gone. One tray shows a realm: each holds `tray.lock` in
//! the realm's folder. Given `--close-windows`, as `hamlet dev` gives
//! it, the windows it opened close when the server is gone.

#![windows_subsystem = "windows"]

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::{Child, ExitCode};
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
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

/// How often the tray looks for the server.
const LOOK: Duration = Duration::from_millis(500);

const OPEN: &str = "open";
const STOP: &str = "stop";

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
    if !process::is_serving(&home) {
        return Ok(());
    }
    platform::run(home, windows)
}

/// What becomes of the windows the tray opened once the server is
/// gone.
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
}

impl Action {
    /// Does the action, and gives what the loop is told of it.
    async fn run(self, home: &Path) -> Result<Option<Event>> {
        Ok(match self {
            Self::Open => {
                Some(Event::Opened(process::open_window(home).await?))
            }
            Self::Stop => {
                process::stop_server(home).await?;
                None
            }
        })
    }

    fn failure(self) -> &'static str {
        match self {
            Self::Open => "Hamlet could not open a window",
            Self::Stop => "Hamlet could not stop",
        }
    }
}

/// What the tray's loop is woken with.
enum Event {
    Asked(Action),
    /// A window the tray opened, which it reaps once it closes.
    Opened(Child),
    /// A look for the server: the tray leaves once it no longer runs.
    Looked {
        serving: bool,
    },
    Failed(Action, anyhow::Error),
}

/// What hands the tray's loop an [`Event`] from another thread.
trait Wake: Clone + Send + Sync + 'static {
    fn wake(&self, event: Event);
}

/// The icon and its menu, on the loop's thread.
struct Tray<W> {
    home: PathBuf,
    wake: W,
    windows: Windows,
    opened: Vec<Child>,
    /// Windows asked for and not yet opened, which the tray waits
    /// for before it leaves.
    opening: usize,
    /// Whether the server is gone, and the tray leaves once nothing
    /// is opening.
    is_gone: bool,
    open: MenuItem,
    stop: MenuItem,
    _icon: TrayIcon,
}

impl<W: Wake> Tray<W> {
    fn new(home: PathBuf, wake: W, windows: Windows) -> Result<Self> {
        let open = MenuItem::with_id(OPEN, "Open Window", true, None);
        let stop = MenuItem::with_id(STOP, "Stop Hamlet", true, None);
        let menu = Menu::with_items(&[
            &MenuItem::new("Hamlet is running", false, None),
            &PredefinedMenuItem::separator(),
            &open,
            &stop,
        ])?;
        let chosen = wake.clone();
        // muda keeps its one handler as an Arc.
        MenuEvent::set_event_handler(Some(Arc::new(
            move |event: MenuEvent| {
                if event.id == OPEN {
                    chosen.wake(Event::Asked(Action::Open));
                } else if event.id == STOP {
                    chosen.wake(Event::Asked(Action::Stop));
                }
            },
        )));
        let clicked = wake.clone();
        TrayIconEvent::set_event_handler(Some(
            move |event: TrayIconEvent| {
                // A StatusNotifierItem's host keeps the menu for the
                // other button, and gives a left click to the app.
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
            .with_tooltip(format!(
                "Hamlet is running in {}",
                home.display()
            ))
            .with_menu(Box::new(menu));
        // A StatusNotifierItem is named by its title; a Mac would
        // write it beside the icon.
        #[cfg(not(any(target_os = "macos", windows)))]
        let builder = builder.with_title("Hamlet");
        let icon = builder.build()?;
        watch(home.clone(), wake.clone());
        Ok(Self {
            home,
            wake,
            windows,
            opened: Vec::new(),
            opening: 0,
            is_gone: false,
            open,
            stop,
            _icon: icon,
        })
    }

    fn handle(&mut self, event: Event) -> ControlFlow<()> {
        match event {
            // Nothing more is asked of a tray that is leaving.
            Event::Asked(_) if self.is_gone => {}
            Event::Asked(action) => {
                match action {
                    Action::Open => self.opening += 1,
                    Action::Stop => {
                        self.open.set_enabled(false);
                        self.stop.set_enabled(false);
                    }
                }
                self.act(action);
            }
            Event::Opened(window) => {
                self.opening -= 1;
                self.opened.push(window);
            }
            Event::Looked { serving } => {
                self.opened.retain_mut(|window| {
                    matches!(window.try_wait(), Ok(None))
                });
                self.is_gone = !serving;
            }
            Event::Failed(action, error) => {
                if let Action::Open = action {
                    self.opening -= 1;
                }
                self.open.set_enabled(true);
                self.stop.set_enabled(true);
                // On a thread of its own, so the tray still leaves
                // when the server goes while the dialog is open. A
                // window the server's going kept from opening is no
                // news.
                if !self.is_gone {
                    std::thread::spawn(move || {
                        launch::show(action.failure(), &error);
                    });
                }
            }
        }
        if !self.is_gone || self.opening > 0 {
            return ControlFlow::Continue(());
        }
        if let Windows::Closed = self.windows {
            for window in &mut self.opened {
                // A window that will not close is left.
                let _ = process::end_window(window);
            }
        }
        ControlFlow::Break(())
    }

    /// Runs `action` on a thread of its own: stopping waits for the
    /// server to close in order.
    fn act(&self, action: Action) {
        let (home, wake) = (self.home.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let done = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(anyhow::Error::from)
                .and_then(|runtime| {
                    runtime.block_on(action.run(&home))
                });
            match done {
                Ok(Some(event)) => wake.wake(event),
                Ok(None) => {}
                Err(error) => wake.wake(Event::Failed(action, error)),
            }
        });
    }
}

/// Wakes the loop with [`Event::Looked`] after each look for the
/// server of `home`, until it no longer runs.
fn watch(home: PathBuf, wake: impl Wake) {
    std::thread::spawn(move || {
        loop {
            let serving = process::is_serving(&home);
            wake.wake(Event::Looked { serving });
            if !serving {
                return;
            }
            std::thread::sleep(LOOK);
        }
    });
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
    use std::path::PathBuf;
    use std::sync::mpsc::{Sender, channel};

    use anyhow::Result;

    use super::{Event, Tray, Wake, Windows};

    impl Wake for Sender<Event> {
        fn wake(&self, event: Event) {
            // A loop that has ended has no one to tell.
            let _ = self.send(event);
        }
    }

    pub(super) fn run(home: PathBuf, windows: Windows) -> Result<()> {
        let (wake, events) = channel();
        let mut tray = Tray::new(home, wake, windows)?;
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
    use std::path::PathBuf;

    use anyhow::Result;
    use winit::application::ApplicationHandler;
    use winit::event::{StartCause, WindowEvent};
    use winit::event_loop::{
        ActiveEventLoop, EventLoop, EventLoopProxy,
    };
    use winit::window::WindowId;

    use super::{Event, Tray, Wake, Windows};

    impl Wake for EventLoopProxy<Event> {
        fn wake(&self, event: Event) {
            // A loop that has ended has no one to tell.
            let _ = self.send_event(event);
        }
    }

    pub(super) fn run(home: PathBuf, windows: Windows) -> Result<()> {
        let event_loop = event_loop()?;
        let mut shown = Shown {
            home,
            windows,
            wake: event_loop.create_proxy(),
            tray: None,
            failed: None,
        };
        event_loop.run_app(&mut shown)?;
        shown.failed.map_or(Ok(()), Err)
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

    /// The loop's state: the tray, once the loop runs.
    struct Shown {
        home: PathBuf,
        windows: Windows,
        wake: EventLoopProxy<Event>,
        tray: Option<Tray<EventLoopProxy<Event>>>,
        failed: Option<anyhow::Error>,
    }

    impl ApplicationHandler<Event> for Shown {
        fn new_events(
            &mut self,
            event_loop: &ActiveEventLoop,
            cause: StartCause,
        ) {
            // A Mac takes the icon only once its loop runs.
            if cause != StartCause::Init {
                return;
            }
            match Tray::new(
                self.home.clone(),
                self.wake.clone(),
                self.windows,
            ) {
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
