//! The web IDE listening on a named pipe. The sandbox's container
//! keeps the host out of its loopback, so the server makes a pipe
//! in the container's own folder of the pipe namespace and the
//! window reaches it through a port here, which relays each
//! connection to the pipe.

use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::time::Duration;

use hamlet_os::pipe;
use tokio::io::copy_bidirectional;
use tokio::net::{TcpListener as Listener, TcpStream};
use tokio::task::{AbortHandle, JoinSet, spawn_blocking};
use tokio::time::{Instant, sleep};

use super::LISTEN_WITHIN;

/// The pipe a server is to make, and the port that relays to it.
pub(super) struct Listen {
    name: String,
    listener: TcpListener,
}

impl Listen {
    /// A pipe name no server has, and a port nothing listens on.
    pub(super) fn new() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        listener.set_nonblocking(true)?;
        let id = uuid::Uuid::new_v4().simple();
        Ok(Self {
            name: format!("hamlet-ide-{id}"),
            listener,
        })
    }

    /// The words that make a server listen here.
    pub(super) fn arguments(&self) -> Vec<String> {
        vec![
            "--socket-path".into(),
            format!(r"\\.\pipe\{}", self.name),
        ]
    }

    /// Starts the relay, which ends when its handle aborts.
    pub(super) fn serve(
        self,
    ) -> io::Result<(Reach, Option<AbortHandle>)> {
        let port = self.listener.local_addr()?.port();
        let listener = Listener::from_std(self.listener)?;
        let reach = Reach {
            port,
            name: self.name,
        };
        let relay = tokio::spawn(relay(listener, reach.name.clone()));
        Ok((reach, Some(relay.abort_handle())))
    }
}

/// Where a running server is reached.
#[derive(Clone)]
pub(super) struct Reach {
    port: u16,
    name: String,
}

impl Reach {
    /// The port of the address that opens the server.
    pub(super) fn port(&self) -> u16 {
        self.port
    }

    /// Whether the server's pipe exists within [`LISTEN_WITHIN`].
    pub(super) async fn listening(&self) -> bool {
        let until = Instant::now() + LISTEN_WITHIN;
        while Instant::now() < until {
            if find(&self.name).await.is_some() {
                return true;
            }
            sleep(Duration::from_millis(200)).await;
        }
        false
    }
}

/// The path of the pipe `name`, if it exists.
async fn find(name: &str) -> Option<PathBuf> {
    let name = name.to_owned();
    spawn_blocking(move || pipe::find(&name)).await.ok()?.ok()?
}

/// Relays each connection to `listener` to a connection of its own
/// to the pipe `name`. The connections end with the task. A failed
/// accept, such as a connection reset before it was taken, ends only
/// that connection.
async fn relay(listener: Listener, name: String) {
    let mut path: Option<PathBuf> = None;
    let mut connections = JoinSet::new();
    loop {
        let Ok((mut stream, _)) = listener.accept().await else {
            // Paced, so an error that lasts, such as no handles
            // left, does not busy-loop.
            sleep(Duration::from_millis(50)).await;
            continue;
        };
        while connections.try_join_next().is_some() {}
        if path.is_none() {
            path = find(&name).await;
        }
        let Some(path) = path.clone() else {
            continue;
        };
        connections.spawn(async move {
            let _ = relayed(&mut stream, &path).await;
        });
    }
}

/// Copies between `stream` and the pipe at `path` until either ends.
async fn relayed(
    stream: &mut TcpStream,
    path: &Path,
) -> io::Result<()> {
    let mut client = pipe::connect(path).await?;
    copy_bidirectional(stream, &mut client).await?;
    Ok(())
}
