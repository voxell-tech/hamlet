//! A command that runs: its end, its pipes, and what it takes with
//! it.

use std::io;
use std::pin::Pin;
use std::process::ExitStatus;

use hamlet_os::process::{self, Tree};
use tokio::io::{AsyncRead, AsyncWrite};

use crate::mxc;

/// A command's input, written by the caller.
pub type Stdin = Pin<Box<dyn AsyncWrite + Send>>;

/// A command's output or error output, read by the caller.
pub type Stdout = Pin<Box<dyn AsyncRead + Send>>;

/// How a command ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Code(i32),
    /// Ended by a signal, when the system says which.
    Signal(i32),
    /// Ended with neither, as a command the sandbox killed does on
    /// Windows.
    Unknown,
}

impl Exit {
    /// The exit code of a command, or 128 and the signal that ended
    /// it.
    pub fn code(self) -> i32 {
        match self {
            Self::Code(code) => code,
            Self::Signal(signal) => 128 + signal,
            Self::Unknown => 1,
        }
    }

    /// How a probe ended: its exit code, or the signal that ended it.
    pub fn word(self) -> String {
        match self {
            Self::Code(code) => code.to_string(),
            Self::Signal(signal) => match signal {
                1 => "SIGHUP".into(),
                2 => "SIGINT".into(),
                6 => "SIGABRT".into(),
                9 => "SIGKILL".into(),
                11 => "SIGSEGV".into(),
                13 => "SIGPIPE".into(),
                15 => "SIGTERM".into(),
                other => format!("SIG{other}"),
            },
            Self::Unknown => {
                "ended without an exit code or signal".into()
            }
        }
    }
}

impl From<ExitStatus> for Exit {
    fn from(status: ExitStatus) -> Self {
        if let Some(code) = status.code() {
            return Self::Code(code);
        }
        #[cfg(unix)]
        if let Some(signal) =
            std::os::unix::process::ExitStatusExt::signal(&status)
        {
            return Self::Signal(signal);
        }
        Self::Unknown
    }
}

/// The processes of a running command.
///
/// A command the sandbox confines ends with every process it
/// started. One run with no sandbox, as a Full access agent's is,
/// can leave processes running: its [`Leftovers`](process::Leftovers).
/// Dropped before it is released, it kills them all.
pub struct Child(Inner);

enum Inner {
    Unconfined(Box<Tree>),
    Sandboxed(mxc::Running),
}

impl Child {
    pub(crate) fn unconfined(tree: Tree) -> Self {
        Self(Inner::Unconfined(Box::new(tree)))
    }

    pub(crate) fn sandboxed(running: mxc::Running) -> Self {
        Self(Inner::Sandboxed(running))
    }

    /// Kills every process of the command now.
    pub fn kill(&mut self) {
        match &mut self.0 {
            Inner::Unconfined(tree) => tree.kill(),
            Inner::Sandboxed(running) => running.kill(),
        }
    }

    /// Waits for the command to end.
    pub async fn ended(&mut self) -> io::Result<Exit> {
        match &mut self.0 {
            Inner::Unconfined(tree) => {
                tree.ended().await.map(Exit::from)
            }
            Inner::Sandboxed(running) => running.ended().await,
        }
    }

    /// The command ended: what it started keeps running, as its
    /// leftovers, if anything does. A sandboxed command has none.
    pub fn release(self) -> Option<process::Leftovers> {
        match self.0 {
            Inner::Unconfined(tree) => tree.release(),
            Inner::Sandboxed(_) => None,
        }
    }
}

/// A command that started, with its pipes. A command given no input
/// to write has no `stdin`.
pub struct Spawned {
    pub child: Child,
    pub stdin: Option<Stdin>,
    pub stdout: Stdout,
    pub stderr: Stdout,
}
