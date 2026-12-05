//! The web IDE listening on a port of this machine's loopback.

use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpListener};
use std::time::Duration;

use tokio::net::TcpStream;
use tokio::task::AbortHandle;
use tokio::time::{Instant, sleep};

use super::LISTEN_WITHIN;

/// The port a server is to listen on.
pub(super) struct Listen {
    port: u16,
}

impl Listen {
    /// A port nothing listens on now.
    pub(super) fn new() -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        Ok(Self {
            port: listener.local_addr()?.port(),
        })
    }

    /// The words that make a server listen here.
    pub(super) fn arguments(&self) -> Vec<String> {
        vec![
            "--host".into(),
            "127.0.0.1".into(),
            "--port".into(),
            self.port.to_string(),
        ]
    }

    /// Where the server is reached, once it runs.
    pub(super) fn serve(
        self,
    ) -> io::Result<(Reach, Option<AbortHandle>)> {
        Ok((Reach { port: self.port }, None))
    }
}

/// Where a running server is reached.
#[derive(Clone)]
pub(super) struct Reach {
    port: u16,
}

impl Reach {
    /// The port of the address that opens the server.
    pub(super) fn port(&self) -> u16 {
        self.port
    }

    /// Whether the server listens within [`LISTEN_WITHIN`].
    pub(super) async fn listening(&self) -> bool {
        let until = Instant::now() + LISTEN_WITHIN;
        let at = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        while Instant::now() < until {
            if TcpStream::connect(at).await.is_ok() {
                return true;
            }
            sleep(Duration::from_millis(200)).await;
        }
        false
    }
}
