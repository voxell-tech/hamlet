//! Commands and file operations confined to a policy (S12, C18), and
//! the secrets taken out of what they give back (C32).

mod child;
mod env;
mod mxc;
mod policy;
pub mod scrub;

use std::collections::BTreeMap;
use std::process::Stdio;

use hamlet_os::process::{self, Limits, Tree};

pub use self::child::{Child, Exit, Spawned, Stdin, Stdout};
pub use self::env::{
    AllLeftovers, Env, ExecError, FileError, FileInfo, FileKind,
    Launch, Leftovers, Piped, Ran, errno_name,
};
pub use self::policy::{
    LimitError, Policy, SetupError, host_env, is_within, policy_hash,
};

/// Where Homebrew installs on Linux.
const LINUXBREW: &str = "/home/linuxbrew/.linuxbrew";

/// The way commands are confined on this machine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sandbox(Kind);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// MXC, on every platform (ADR 0020).
    Mxc,
    /// MXC cannot run here, for the reason. Nothing it would confine
    /// starts.
    Unavailable(&'static str),
    /// Full access: one agent's commands run as the server's account
    /// does, on any platform, because a chief gave it (ADR 0018).
    Unconfined,
}

impl Sandbox {
    /// No confinement, for the commands of an agent a chief gave full
    /// access.
    pub fn unconfined() -> Self {
        Self(Kind::Unconfined)
    }

    /// The sandbox of this machine, probed: MXC where it runs, and
    /// else one that refuses every command and says why (C18).
    pub fn detect() -> Self {
        match mxc::probe() {
            Ok(()) => Self(Kind::Mxc),
            // One reason for the whole run of the server.
            Err(reason) => Self(Kind::Unavailable(Box::leak(
                reason.into_boxed_str(),
            ))),
        }
    }

    /// The sandbox tests run their commands in. Where MXC cannot run,
    /// the tests that start a command fail with the reason, and the
    /// ones that only work with files still run. Hosted Windows
    /// runners have no process isolation, so there the commands run
    /// with no confinement, and tests that assert confinement are
    /// for Unix.
    pub fn testing() -> Self {
        let sandbox = Self::detect();
        if cfg!(windows) && sandbox.unavailable().is_some() {
            return Self::unconfined();
        }
        sandbox
    }

    /// Whether a command with the network open reaches the host's
    /// own network: its `localhost` and its inbound connections.
    /// Linux's bubblewrap gives each command a network of its own.
    pub fn shares_host_network(&self) -> bool {
        match self.0 {
            Kind::Mxc => !cfg!(target_os = "linux"),
            Kind::Unavailable(_) => false,
            Kind::Unconfined => true,
        }
    }

    /// The name a policy is hashed with.
    pub fn name(&self) -> &str {
        match self.0 {
            Kind::Mxc => "mxc",
            Kind::Unavailable(_) => "unavailable",
            Kind::Unconfined => "unconfined",
        }
    }

    /// Why commands cannot be confined here, when they cannot.
    pub fn unavailable(&self) -> Option<&'static str> {
        match self.0 {
            Kind::Unavailable(reason) => Some(reason),
            Kind::Mxc | Kind::Unconfined => None,
        }
    }

    /// `argv`, run from `cwd` as `policy` confines it, with `tmp` as
    /// its temp folder and `limits` held where the sandbox cannot
    /// hold them itself.
    pub(crate) fn spawn(
        &self,
        policy: &Policy,
        argv: &[String],
        cwd: &str,
        tmp: &str,
        limits: &Limits,
        input: mxc::Input,
    ) -> Result<Spawned, String> {
        match self.0 {
            Kind::Unavailable(reason) => Err(reason.to_owned()),
            Kind::Mxc => {
                let started =
                    mxc::spawn(policy, argv, cwd, tmp, input)?;
                Ok(Spawned {
                    child: Child::sandboxed(started.running),
                    stdin: started.stdin,
                    stdout: started.stdout,
                    stderr: started.stderr,
                })
            }
            Kind::Unconfined => {
                unconfined(policy, argv, cwd, tmp, limits, input)
            }
        }
    }
}

/// `argv` with the policy's environment and no confinement.
fn unconfined(
    policy: &Policy,
    argv: &[String],
    cwd: &str,
    tmp: &str,
    limits: &Limits,
    input: mxc::Input,
) -> Result<Spawned, String> {
    let mut env = policy.env.clone();
    for name in ["TEMP", "TMP", "TMPDIR"] {
        env.insert(name.into(), tmp.to_owned());
    }
    let command = |stdin| process::Command {
        argv,
        env: &env,
        cwd,
        stdin,
    };
    let failed = |error: std::io::Error| {
        format!(
            "spawn {} {}",
            argv.first().map_or("", String::as_str),
            errno_name(&error)
        )
    };
    let (tree, stdin, stdout, stderr) = match input {
        mxc::Input::Piped => {
            let (tree, stdin, stdout, stderr) =
                Tree::spawn_piped(command(Stdio::piped()), limits)
                    .map_err(failed)?;
            let stdin: Stdin = Box::pin(stdin);
            (tree, Some(stdin), stdout, stderr)
        }
        mxc::Input::Null | mxc::Input::File(_) => {
            let stdin = match input {
                mxc::Input::File(file) => Stdio::from(file),
                _ => Stdio::null(),
            };
            let (tree, stdout, stderr) =
                Tree::spawn(command(stdin), limits)
                    .map_err(failed)?;
            (tree, None, stdout, stderr)
        }
    };
    Ok(Spawned {
        child: Child::unconfined(tree),
        stdin,
        stdout: Box::pin(stdout),
        stderr: Box::pin(stderr),
    })
}

/// The environment tools start from on this platform.
pub fn base_env() -> BTreeMap<String, String> {
    if cfg!(target_os = "linux") {
        BTreeMap::from([
            (
                "PATH".into(),
                format!(
                    "/usr/local/bin:/usr/bin:/bin:{LINUXBREW}/bin"
                ),
            ),
            ("HOME".into(), "/tmp".into()),
            ("LANG".into(), "C.UTF-8".into()),
        ])
    } else {
        host_env()
    }
}
