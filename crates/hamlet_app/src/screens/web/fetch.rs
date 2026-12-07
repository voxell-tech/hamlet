//! Fetching the web engine, CEF, onto a machine that does not have
//! it, from CEF's own builds into the user's caches. The window
//! starts the engine only as it opens, and Bevy takes no plugin
//! after that, so a fetched engine is used by opening the window
//! again: it does that itself once the fetch ends.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use bevy::app::{App, Update};
use bevy::ecs::resource::Resource;
use bevy::ecs::system::{Commands, Local, Res, ResMut};
use bevy::ecs::world::World;
use bevy::time::{Real, Time};
use hamlet_client::Tokio;
use tokio::runtime::Handle;
use tokio::sync::oneshot;

use super::{engine, page};
use crate::relaunch;

/// How often the bytes fetched so far are read.
const COUNT_EVERY: Duration = Duration::from_millis(500);

pub(super) fn plugin(app: &mut App) {
    app.init_resource::<Fetch>().add_systems(Update, follow);
}

/// Where fetching the engine has got to.
#[derive(Resource, Default)]
pub(super) enum Fetch {
    #[default]
    Idle,
    Fetching {
        done: oneshot::Receiver<Result<(), String>>,
        /// The bytes of the archive fetched so far.
        bytes: u64,
        /// The bytes of the whole archive, once the CDN has said: 0
        /// until then.
        total: Arc<AtomicU64>,
    },
    /// It is on this machine, and the window is reopening to start
    /// it.
    Fetched,
    /// It failed, for the reason given.
    Failed(String),
}

impl Fetch {
    /// What the panel shows of it.
    pub(super) fn state(&self) -> State {
        match self {
            Fetch::Idle => State::Idle,
            Fetch::Fetching { bytes, total, .. } => State::Fetching {
                bytes: *bytes,
                total: Some(total.load(Ordering::Relaxed))
                    .filter(|total| *total > 0),
            },
            Fetch::Fetched => State::Fetched,
            Fetch::Failed(why) => State::Failed(why.clone()),
        }
    }
}

/// [`Fetch`] as the panel shows it.
#[derive(Clone, PartialEq)]
pub(super) enum State {
    Idle,
    /// The bytes fetched so far, and of the whole archive when known.
    Fetching {
        bytes: u64,
        total: Option<u64>,
    },
    Fetched,
    Failed(String),
    /// The engine is on this machine, but the helper it starts for
    /// each page is not beside the window, so nothing starts it. No
    /// fetch helps.
    Helperless,
}

/// Reads the [`State`] a panel shows while the engine is not
/// started: [`State::Helperless`] when the engine is on this machine
/// and only the helper is missing, else [`Fetch::state`].
pub(super) fn shown(world: &World) -> State {
    match world.resource::<Fetch>() {
        Fetch::Idle if engine::located().is_some() => {
            State::Helperless
        }
        fetch => fetch.state(),
    }
}

/// Starts fetching the engine, unless it is already being fetched.
pub(super) fn start(world: &mut World) {
    if matches!(world.resource::<Fetch>(), Fetch::Fetching { .. }) {
        return;
    }
    let Some(folder) = engine::fetched() else {
        *world.resource_mut::<Fetch>() = Fetch::Failed(
            "there is no home folder to keep it in".into(),
        );
        return;
    };
    let (tx, done) = oneshot::channel();
    let total = Arc::new(AtomicU64::new(0));
    let tokio = world.resource::<Tokio>().0.clone();
    tokio.spawn_blocking({
        let (tokio, total) = (tokio.clone(), total.clone());
        move || {
            let _ = tx.send(
                fetch(&folder, &tokio, &total)
                    .map_err(|e| e.to_string()),
            );
        }
    });
    *world.resource_mut::<Fetch>() = Fetch::Fetching {
        done,
        bytes: 0,
        total,
    };
}

/// Downloads this version's archive into `folder` and unpacks it
/// there, then removes the archive. Puts the archive's size in
/// `total` as soon as the CDN says it.
fn fetch(
    folder: &Path,
    tokio: &Handle,
    total: &AtomicU64,
) -> Result<(), download_cef::Error> {
    let version = engine::version();
    let index = download_cef::CefIndex::download()?;
    let build = index
        .platform(download_cef::DEFAULT_TARGET)?
        .version(&version)?;
    let file = build.minimal()?;
    if let Some(size) = tokio.block_on(size_of(&file.name)) {
        total.store(size, Ordering::Relaxed);
    }
    let archive = build.download_archive_with_retry(
        folder,
        false,
        Duration::from_secs(15),
        3,
    )?;
    download_cef::extract_target_archive(
        download_cef::DEFAULT_TARGET,
        &archive,
        folder,
        false,
    )?;
    let _ = std::fs::remove_file(archive);
    Ok(())
}

/// Asks CEF's CDN for the size of the archive `name`, in bytes, if it
/// says.
async fn size_of(name: &str) -> Option<u64> {
    // TLS runs on ring, installed once for the process.
    let _ =
        rustls::crypto::ring::default_provider().install_default();
    let answer = reqwest::Client::new()
        .head(format!("{}/{name}", download_cef::DEFAULT_CDN_URL))
        .send()
        .await
        .ok()?;
    // `Response::content_length` reads 0 for a HEAD, whatever the
    // header says.
    answer
        .headers()
        .get(reqwest::header::CONTENT_LENGTH)?
        .to_str()
        .ok()?
        .parse()
        .ok()
}

/// The bytes of the archive being downloaded into `folder`.
fn fetched_bytes(folder: &Path) -> u64 {
    std::fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry.file_name().to_string_lossy().ends_with(".tar.bz2")
        })
        .filter_map(|entry| entry.metadata().ok())
        .map(|meta| meta.len())
        .sum()
}

/// Counts the bytes fetched, and notes when it ends: then, with the
/// engine and its helper both there, it has the window open again to
/// start them.
fn follow(
    time: Res<Time<Real>>,
    mut fetch: ResMut<Fetch>,
    mut counted: Local<Duration>,
    mut commands: Commands,
) {
    let Fetch::Fetching { done, bytes, .. } = &mut *fetch else {
        return;
    };
    match done.try_recv() {
        Ok(Ok(())) if engine::located().is_none() => {
            *fetch = Fetch::Failed(
                "it was unpacked, but the engine is not where the \
                 window looks for it"
                    .into(),
            );
        }
        Ok(Ok(())) if !page::helper().exists() => {
            *fetch = Fetch::Idle;
        }
        Ok(Ok(())) => {
            *fetch = Fetch::Fetched;
            commands.queue(|world: &mut World| {
                crate::saving::close_then(world, Some(reopen));
            });
        }
        Ok(Err(why)) => *fetch = Fetch::Failed(why),
        Err(oneshot::error::TryRecvError::Closed) => {
            *fetch =
                Fetch::Failed("it stopped before it ended".into());
        }
        Err(oneshot::error::TryRecvError::Empty) => {
            if time.elapsed() >= *counted + COUNT_EVERY {
                *counted = time.elapsed();
                let now = engine::fetched()
                    .map_or(0, |folder| fetched_bytes(&folder));
                if *bytes != now {
                    *bytes = now;
                }
            }
        }
    }
}

/// Has the window open again as it closes, to start the engine; the
/// close that [`follow`] asks for takes it.
fn reopen(_: &mut World) -> bool {
    relaunch::ask();
    true
}
