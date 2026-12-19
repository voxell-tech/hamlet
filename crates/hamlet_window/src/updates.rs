//! Updates looked for while the window is open: shortly after it
//! opens, every hour, when the chief asks from the Hamlet menu and
//! when the chief picks another channel, downloaded, and offered in a
//! toast that stays until the chief restarts or closes it, and in the
//! menu (docs/releases.md#updates).

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::{Context, Result};
use bevy::app::{App, PreUpdate, Startup};
use bevy::ecs::resource::Resource;
use bevy::ecs::schedule::IntoScheduleConfigs;
use bevy::ecs::schedule::common_conditions::resource_changed;
use bevy::ecs::system::{Commands, Res, ResMut};
use bevy::ecs::world::World;
use hamlet_core::client::Tokio;
use hamlet_core::panels::PanelSystems;
use hamlet_core::remember::RememberAppExt;
use hamlet_core::toasts::{self, Take, Toast, Withdraw};
use hamlet_core::ui::theme::StatusKind;
use hamlet_core::ui::widgets::icons::Glyph;
use hamlet_update::{Channel, Feed, Install, Version};
use tokio::sync::mpsc::{
    UnboundedReceiver, UnboundedSender, unbounded_channel,
};
use tokio::sync::watch;

/// The key of the toast that offers an update.
const OFFER: &str = "update";

/// The wait after the window opens before the first look, which
/// leaves the start to itself.
const FIRST: Duration = Duration::from_secs(15);

/// The wait between looks.
const EVERY: Duration = Duration::from_secs(60 * 60);

pub fn plugin(app: &mut App) {
    app.init_resource::<Updates>()
        .remember_as::<UpdateChannel, _>(
            "update_channel",
            |channel| channel.0,
            |channel, kept| channel.0 = kept,
        )
        .add_systems(Startup, begin)
        .add_systems(
            PreUpdate,
            (follow.run_if(resource_changed::<UpdateChannel>), hear)
                .chain()
                .in_set(PanelSystems::Bind),
        );
}

/// The channel the chief picked in the settings; none until a pick,
/// while this copy follows the one it was built for.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct UpdateChannel(pub Option<Channel>);

impl UpdateChannel {
    /// The channel followed.
    pub(crate) fn followed(self) -> Channel {
        self.0.unwrap_or_else(Channel::built)
    }
}

/// A newer Hamlet.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Offer {
    pub version: Version,
    pub ready: Ready,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Ready {
    /// Downloaded and checked, at this path.
    File(PathBuf),
    /// The release's page: this copy cannot update itself.
    Page(String),
}

/// What the looks found, for the toasts and the Hamlet menu. It is
/// there only while this copy looks for updates.
#[derive(Resource, Default)]
pub(crate) struct Updates {
    /// Whether this copy looks for updates at all.
    pub looking: bool,
    /// The newest release found, kept after its toast is closed.
    pub offer: Option<Offer>,
    /// The version whose offer the chief closed, not toasted again
    /// while the window is open unless the chief asks.
    pub declined: Option<Version>,
    /// Whether a look the chief asked for is on its way.
    pub checking: bool,
    /// Whether any look is on its way, asked for or not.
    pub busy: bool,
    /// The release being downloaded, and the whole percent of it
    /// fetched.
    pub fetching: Option<(Version, u8)>,
}

/// What a look is doing, for the menu.
enum Step {
    /// A look began.
    Began,
    /// A look ended.
    Ended,
    /// The release `version` of `channel` is a whole `percent`
    /// fetched.
    Fetching {
        channel: Channel,
        version: Version,
        percent: u8,
    },
}

/// The way to the looks: what they found, a look asked for now, and
/// the channel they look in.
#[derive(Resource)]
struct Looks {
    rx: UnboundedReceiver<Look>,
    steps: UnboundedReceiver<Step>,
    asks: UnboundedSender<()>,
    channel: watch::Sender<Channel>,
}

/// What a look found, the channel it looked in, and whether the
/// chief asked for it.
struct Look {
    found: Result<Option<Offer>, String>,
    channel: Channel,
    asked: bool,
}

/// Says when the last update did not take, and starts looking.
fn begin(
    mut commands: Commands,
    mut updates: ResMut<Updates>,
    channel: Res<UpdateChannel>,
    tokio: Option<Res<Tokio>>,
) {
    if !hamlet_update::is_enabled() {
        return;
    }
    if let Some(version) = hamlet_update::missed() {
        commands.trigger(Toast {
            kind: StatusKind::Danger,
            head: "Hamlet did not update".into(),
            line: match hamlet_update::setup_log()
                .filter(|log| log.is_file())
            {
                Some(log) => format!(
                    "The update to {version} did not install. \
                     Hamlet offers it again. The installer wrote \
                     what happened in {}.",
                    log.display()
                ),
                None => format!(
                    "The update to {version} did not install. \
                     Hamlet offers it again."
                ),
            },
        });
    }
    let Some(tokio) = tokio else {
        return;
    };
    let (tx, rx) = unbounded_channel();
    let (steps_tx, steps) = unbounded_channel();
    let (asks, asked) = unbounded_channel();
    let (picked, followed) = watch::channel(channel.followed());
    tokio.0.spawn(keep_looking(
        Install::here(),
        tx,
        steps_tx,
        asked,
        followed,
    ));
    commands.insert_resource(Looks {
        rx,
        steps,
        asks,
        channel: picked,
    });
    updates.looking = true;
}

/// Looks for an update after [`FIRST`], then every [`EVERY`], and at
/// once when asked or when the channel changes, and sends what each
/// look found.
async fn keep_looking(
    install: Install,
    tx: UnboundedSender<Look>,
    steps: UnboundedSender<Step>,
    mut asks: UnboundedReceiver<()>,
    mut channel: watch::Receiver<Channel>,
) {
    let mut wait = FIRST;
    loop {
        let mut asked = tokio::select! {
            () = tokio::time::sleep(wait) => false,
            ask = asks.recv() => match ask {
                Some(()) => true,
                None => return,
            },
            changed = channel.changed() => match changed {
                Ok(()) => false,
                Err(_) => return,
            },
        };
        let looked_in = *channel.borrow_and_update();
        let _ = steps.send(Step::Began);
        let found = look(looked_in, &install, &steps).await.map_err(
            |error| {
                bevy::log::warn!(
                    "Cannot look for updates: {error:#}"
                );
                format!("{error:#}")
            },
        );
        let _ = steps.send(Step::Ended);
        // What was asked during this look is answered by it.
        while asks.try_recv().is_ok() {
            asked = true;
        }
        let look = Look {
            found,
            channel: looked_in,
            asked,
        };
        if tx.send(look).is_err() {
            return;
        }
        wait = EVERY;
    }
}

/// A newer release in `channel`, downloaded when this copy can put it
/// in place.
async fn look(
    channel: Channel,
    install: &Install,
    steps: &UnboundedSender<Step>,
) -> Result<Option<Offer>> {
    let feed =
        Feed::of(channel).context("This copy does not update")?;
    let client = hamlet_update::client()?;
    let client = &client;
    let Some(found) = feed
        .check(client, install, &hamlet_update::current())
        .await?
    else {
        return Ok(None);
    };
    let ready = match (found.asset, hamlet_update::folder()) {
        (Some(asset), Some(folder)) => {
            let version = found.version.clone();
            let mut last = None;
            let _ = steps.send(Step::Fetching {
                channel,
                version: version.clone(),
                percent: 0,
            });
            Ready::File(
                hamlet_update::download_with(
                    client,
                    &asset,
                    &folder,
                    |done, whole| {
                        let percent = (done * 100)
                            .checked_div(whole)
                            .unwrap_or(0)
                            .min(100)
                            as u8;
                        if last != Some(percent) {
                            last = Some(percent);
                            let _ = steps.send(Step::Fetching {
                                channel,
                                version: version.clone(),
                                percent,
                            });
                        }
                    },
                )
                .await?,
            )
        }
        _ => Ready::Page(found.page),
    };
    Ok(Some(Offer {
        version: found.version,
        ready,
    }))
}

/// Stores and toasts what the looks found: an offer unless it was
/// declined, and for a look the chief asked for, also that Hamlet is
/// up to date or why it could not look.
fn hear(
    mut commands: Commands,
    looks: Option<ResMut<Looks>>,
    channel: Res<UpdateChannel>,
    mut updates: ResMut<Updates>,
) {
    let Some(mut looks) = looks else {
        return;
    };
    while let Ok(step) = looks.steps.try_recv() {
        match step {
            Step::Began => updates.busy = true,
            Step::Ended => {
                updates.busy = false;
                updates.fetching = None;
            }
            Step::Fetching {
                channel: fetched,
                version,
                percent,
            } if fetched == channel.followed() => {
                updates.fetching = Some((version, percent));
            }
            Step::Fetching { .. } => {}
        }
    }
    while let Ok(Look {
        found,
        channel: looked_in,
        asked,
    }) = looks.rx.try_recv()
    {
        // A look in the channel left behind. What was asked of it is
        // asked again of the channel followed.
        if looked_in != channel.followed() {
            if asked {
                let _ = looks.asks.send(());
            }
            continue;
        }
        if asked {
            updates.checking = false;
        }
        match found {
            Ok(Some(offer)) => {
                if asked {
                    updates.declined = None;
                }
                if updates.declined.as_ref() != Some(&offer.version) {
                    commands.trigger(offer.toast());
                }
                updates.offer = Some(offer);
            }
            Ok(None) if asked => commands.trigger(Toast {
                kind: StatusKind::Success,
                head: "Hamlet is up to date".into(),
                line: format!(
                    "{} is the newest Hamlet.",
                    hamlet_update::current()
                ),
            }),
            Err(error) if asked => commands.trigger(Toast {
                kind: StatusKind::Danger,
                head: "Hamlet could not look for updates".into(),
                line: error,
            }),
            Ok(None) | Err(_) => {}
        }
    }
}

impl Offer {
    /// The toast that offers it, until it is taken or closed.
    fn toast(&self) -> toasts::Offer {
        let (line, glyph, word) = match &self.ready {
            Ready::File(_) => (
                "Restart to update. Agents pause while Hamlet \
                 restarts, and carry on after.",
                Glyph::Restore,
                "Restart",
            ),
            Ready::Page(_) => (
                "This copy cannot update itself. Download the new \
                 one from its page.",
                Glyph::Globe,
                "Download",
            ),
        };
        toasts::Offer {
            key: OFFER,
            glyph: Glyph::Hamlet,
            head: format!("Hamlet {} is out", self.version),
            line: line.into(),
            take: Take {
                glyph,
                word,
                run: update,
            },
            closed: decline_offered,
        }
    }
}

/// Looks in the channel the chief picked, dropping what was found in
/// the one before, its toasts too. A copy newer than the new
/// channel's newest release waits for one newer still.
fn follow(
    mut commands: Commands,
    channel: Res<UpdateChannel>,
    looks: Option<Res<Looks>>,
    mut updates: ResMut<Updates>,
) {
    let Some(looks) = looks else {
        return;
    };
    let followed = channel.followed();
    let moved = looks.channel.send_if_modified(|looked_in| {
        let moved = *looked_in != followed;
        *looked_in = followed;
        moved
    });
    if moved {
        updates.fetching = None;
        updates.offer = None;
        updates.declined = None;
        commands.trigger(Withdraw(OFFER));
    }
}

/// Looks for an update now, for the Hamlet menu.
pub(crate) fn check(world: &mut World) {
    let Some(looks) = world.get_resource::<Looks>() else {
        return;
    };
    if looks.asks.send(()).is_ok()
        && let Some(mut updates) = world.get_resource_mut::<Updates>()
    {
        updates.checking = true;
    }
}

/// Takes `offer`: restarts into its file, or opens its page.
fn take(world: &mut World, offer: &Offer) {
    match &offer.ready {
        Ready::File(file) => {
            restart(world, offer.version.clone(), file.clone());
        }
        Ready::Page(page) => {
            if hamlet_core::desktop::open::browse(page)
                == hamlet_core::desktop::open::Launch::Failed
            {
                toasts::unopened(world, page);
            }
        }
    }
}

/// Takes the newest release found, for its toast and the Hamlet
/// menu.
pub(crate) fn update(world: &mut World) {
    let offer = world
        .get_resource::<Updates>()
        .and_then(|updates| updates.offer.clone());
    if let Some(offer) = offer {
        take(world, &offer);
    }
}

/// Closes the offer of `version` for as long as the window is open.
fn decline(world: &mut World, version: Version) {
    if let Some(mut updates) = world.get_resource_mut::<Updates>() {
        updates.declined = Some(version);
    }
}

/// Closes the offer of the newest release found, as its toast is
/// closed.
fn decline_offered(world: &mut World) {
    let offered = world
        .get_resource::<Updates>()
        .and_then(|updates| updates.offer.as_ref())
        .map(|offer| offer.version.clone());
    if let Some(version) = offered {
        decline(world, version);
    }
}

/// The update the window passes on as it closes.
#[derive(Resource)]
struct Restarting {
    version: Version,
    file: PathBuf,
}

/// Closes the window and, once its editor saves are confirmed or the
/// chief closes with copies, passes the update in `file` to the
/// launcher beside it, which stops the server, puts it in place and
/// opens Hamlet again.
pub(crate) fn restart(
    world: &mut World,
    version: Version,
    file: PathBuf,
) {
    world.insert_resource(Restarting { version, file });
    crate::saving::close_then(world, Some(hand));
}

/// Passes the update on, or keeps the window open with the reason
/// it could not.
fn hand(world: &mut World) -> bool {
    let Some(Restarting { version, file }) =
        world.remove_resource::<Restarting>()
    else {
        return true;
    };
    let Err(error) = hand_over(version, &file) else {
        return true;
    };
    world.trigger(Toast {
        kind: StatusKind::Danger,
        head: "Hamlet could not restart".into(),
        line: format!("{error:#}"),
    });
    false
}

/// `hamlet_launch --update file`, after this window on Windows. The
/// window is open on the server it was given in `HAMLET_SERVER` and
/// `HAMLET_TOKEN`, which the update is about to stop, so the launcher
/// is not given them: it opens Hamlet again on the realm's server,
/// started anew.
fn launcher_command(launcher: &Path, file: &Path) -> Command {
    let mut command = Command::new(launcher);
    command
        .arg("--update")
        .arg(file)
        .env_remove("HAMLET_SERVER")
        .env_remove("HAMLET_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    // Windows replaces no program that runs, so the launcher waits
    // for this window to end first.
    #[cfg(windows)]
    command.arg("--after").arg(std::process::id().to_string());
    // Its own group, so it outlives a terminal the window was opened
    // from.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(
        &mut command,
        0,
    );
    command
}

/// Notes the attempt and starts `hamlet_launch --update file`.
fn hand_over(version: Version, file: &Path) -> Result<()> {
    let launcher = std::env::current_exe()?.with_file_name(format!(
        "hamlet_launch{}",
        std::env::consts::EXE_SUFFIX
    ));
    hamlet_update::attempting(&version)?;
    launcher_command(&launcher, file).spawn().with_context(|| {
        format!("Cannot run {}", launcher.display())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::ffi::OsStr;

    use bevy::ecs::observer::On;

    use super::*;

    #[test]
    fn the_launcher_is_not_given_the_server_the_window_is_open_on() {
        let command = launcher_command(
            Path::new("hamlet_launch"),
            Path::new("update.zip"),
        );
        let removed = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        assert!(removed.contains(&OsStr::new("HAMLET_SERVER")));
        assert!(removed.contains(&OsStr::new("HAMLET_TOKEN")));
        let args = command.get_args().collect::<Vec<_>>();
        assert_eq!(args[..2], ["--update", "update.zip"]);
        #[cfg(windows)]
        assert_eq!(
            args[2..],
            [
                OsStr::new("--after"),
                OsStr::new(&std::process::id().to_string())
            ]
        );
        #[cfg(not(windows))]
        assert_eq!(args.len(), 2);
    }

    #[derive(Resource)]
    struct StepSender(UnboundedSender<Step>);

    /// The heads of the toasts raised and the offers on show.
    #[derive(Resource, Default)]
    struct Heard {
        toasts: Vec<String>,
        offers: BTreeMap<&'static str, String>,
    }

    impl Heard {
        fn has(&self, head: &str) -> bool {
            self.toasts
                .iter()
                .chain(self.offers.values())
                .any(|said| said == head)
        }
    }

    fn heard(app: &App, head: &str) -> bool {
        app.world().resource::<Heard>().has(head)
    }

    /// The window and a way to the looks, the end of it the looks
    /// would send on, and the end the asks arrive at.
    fn looking() -> (App, UnboundedSender<Look>, UnboundedReceiver<()>)
    {
        let mut app = App::new();
        app.add_plugins((bevy::time::TimePlugin, plugin))
            .init_resource::<Heard>()
            .add_observer(
                |toast: On<Toast>, mut heard: ResMut<Heard>| {
                    heard.toasts.push(toast.head.clone());
                },
            )
            .add_observer(
                |offer: On<toasts::Offer>,
                 mut heard: ResMut<Heard>| {
                    heard
                        .offers
                        .insert(offer.key, offer.head.clone());
                },
            )
            .add_observer(
                |withdraw: On<Withdraw>, mut heard: ResMut<Heard>| {
                    heard.offers.remove(withdraw.0);
                },
            );
        let (tx, rx) = unbounded_channel();
        let (asks, asked) = unbounded_channel();
        let (channel, _) = watch::channel(Channel::built());
        let (steps_tx, steps) = unbounded_channel();
        app.insert_resource(Looks {
            rx,
            steps,
            asks,
            channel,
        });
        app.insert_resource(StepSender(steps_tx));
        app.world_mut().resource_mut::<Updates>().looking = true;
        app.update();
        (app, tx, asked)
    }

    fn offer() -> Offer {
        Offer {
            version: Version::new(0, 2, 0),
            ready: Ready::Page("https://example.com".into()),
        }
    }

    /// A look in the channel this copy was built for.
    fn look(
        found: Result<Option<Offer>, String>,
        asked: bool,
    ) -> Look {
        Look {
            found,
            channel: Channel::built(),
            asked,
        }
    }

    #[test]
    fn a_look_and_its_download_show_while_they_run() {
        let (mut app, _tx, _asked) = looking();
        let steps = app.world().resource::<StepSender>().0.clone();
        steps.send(Step::Began).unwrap();
        app.update();
        assert!(app.world().resource::<Updates>().busy);
        steps
            .send(Step::Fetching {
                channel: Channel::built(),
                version: Version::new(0, 2, 0),
                percent: 42,
            })
            .unwrap();
        app.update();
        assert_eq!(
            app.world().resource::<Updates>().fetching,
            Some((Version::new(0, 2, 0), 42))
        );
        steps.send(Step::Ended).unwrap();
        app.update();
        let updates = app.world().resource::<Updates>();
        assert!(!updates.busy && updates.fetching.is_none());
    }

    #[test]
    fn a_look_the_chief_asked_for_always_answers() {
        let (mut app, tx, _asked) = looking();
        app.world_mut().resource_mut::<Updates>().checking = true;
        let send = |found, asked| {
            tx.send(look(found, asked)).unwrap();
        };
        // The hourly looks say nothing unless they find something.
        send(Ok(None), false);
        send(Err("offline".into()), false);
        app.update();
        assert!(app.world().resource::<Heard>().toasts.is_empty());
        assert!(app.world().resource::<Updates>().checking);
        send(Ok(None), true);
        app.update();
        assert!(heard(&app, "Hamlet is up to date"));
        assert!(!app.world().resource::<Updates>().checking);
        send(Err("offline".into()), true);
        app.update();
        assert!(heard(&app, "Hamlet could not look for updates"));
    }

    #[test]
    fn asking_again_offers_an_update_whose_toast_was_closed() {
        let (mut app, tx, _asked) = looking();
        decline(app.world_mut(), offer().version);
        tx.send(look(Ok(Some(offer())), false)).unwrap();
        app.update();
        // Kept for the menu, but not toasted again.
        assert_eq!(
            app.world().resource::<Updates>().offer,
            Some(offer())
        );
        assert!(!heard(&app, "Hamlet 0.2.0 is out"));
        tx.send(look(Ok(Some(offer())), true)).unwrap();
        app.update();
        assert!(heard(&app, "Hamlet 0.2.0 is out"));
    }

    #[test]
    fn another_channel_drops_what_the_last_one_found() {
        let (mut app, tx, mut asked) = looking();
        tx.send(look(Ok(Some(offer())), false)).unwrap();
        app.update();
        assert!(heard(&app, "Hamlet 0.2.0 is out"));
        let other = Channel::ALL
            .into_iter()
            .find(|channel| *channel != Channel::built())
            .unwrap();
        app.world_mut().resource_mut::<UpdateChannel>().0 =
            Some(other);
        app.world_mut().resource_mut::<Updates>().checking = true;
        // A look still on its way from the channel left behind, which
        // the chief's check does not take as its answer, and asks
        // again of the channel followed.
        tx.send(look(Ok(Some(offer())), true)).unwrap();
        app.update();
        app.update();
        let updates = app.world().resource::<Updates>();
        assert_eq!(updates.offer, None);
        assert!(updates.checking);
        assert!(!heard(&app, "Hamlet 0.2.0 is out"));
        assert!(asked.try_recv().is_ok());
        assert!(asked.try_recv().is_err());
    }
}
