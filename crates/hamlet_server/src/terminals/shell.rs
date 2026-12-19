//! How the chief's shell starts, and the tasks that read and type
//! into it.

use std::collections::BTreeMap;
use std::path::Path;

use hamlet_os::process::pty::{self, Size};
use hamlet_protocol::client::{TerminalKind, TerminalView};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::mpsc;
use tokio::task::AbortHandle;

use super::screen::lock;
use super::{Feed, Printed, new_id};
use crate::core::Core;
#[cfg(windows)]
use crate::tools::builtin::shell::Shells;

pub(super) enum Key {
    Bytes(Vec<u8>),
    Resize(Size),
}

/// How a shell is started.
pub(super) struct Launch {
    argv: Vec<String>,
    env: BTreeMap<String, String>,
    cwd: String,
}

/// Starts `launch` on a terminal of `size`, printing to `feed`.
pub(super) fn start(
    launch: Launch,
    size: Size,
    feed: Feed,
) -> (mpsc::UnboundedSender<Key>, Vec<AbortHandle>) {
    let (keys, mut typed) = mpsc::unbounded_channel::<Key>();
    let opened = pty::open(
        pty::Command {
            argv: &launch.argv,
            env: &launch.env,
            cwd: &launch.cwd,
        },
        size,
    );
    let (mut session, mut input, mut output) = match opened {
        Ok(opened) => opened,
        Err(error) => {
            feed.print_lines(&format!(
                "\n[The shell could not start: {error}]\n"
            ));
            ended(&feed, -1);
            return (keys, Vec::new());
        }
    };
    let answering = keys.clone();
    let reader = tokio::spawn(async move {
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match output.read(&mut buffer).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let answers = feed.print(&buffer[..n]);
                    if !answers.is_empty() {
                        let _ = answering.send(Key::Bytes(answers));
                    }
                }
            }
        }
        let _ = session.ended().await;
        feed.report(Printed::Exited {
            id: feed.id.clone(),
        });
    });
    let writer = tokio::spawn(async move {
        while let Some(key) = typed.recv().await {
            match key {
                Key::Bytes(bytes) => {
                    if input.write_all(&bytes).await.is_err() {
                        break;
                    }
                }
                Key::Resize(size) => {
                    let _ = input.resize(size);
                }
            }
        }
    });
    (keys, vec![reader.abort_handle(), writer.abort_handle()])
}

fn ended(feed: &Feed, code: i64) {
    lock(&feed.screen).ended = Some(code);
    feed.report(Printed::Ended {
        id: feed.id.clone(),
        code,
    });
}

/// The environment every shell gets on top of its own.
fn terminal_env(env: &mut BTreeMap<String, String>) {
    for (name, value) in [
        ("TERM", "xterm-256color"),
        ("COLORTERM", "truecolor"),
        ("TERM_PROGRAM", "Hamlet"),
        ("BASH_SILENCE_DEPRECATION_WARNING", "1"),
    ] {
        env.insert(name.into(), value.into());
    }
}

/// The program and arguments of the chief's own shell: their login
/// shell.
#[cfg(not(windows))]
fn login_shell() -> Vec<String> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| "/bin/bash".into());
    vec![shell, "-l".into()]
}

/// The program and arguments of the chief's own shell: the one the
/// agents' first shell tool runs, PowerShell where it is found, and
/// else `cmd`. `SHELL` is not read: only a Git Bash session sets it,
/// to a path no Windows program opens.
#[cfg(windows)]
fn login_shell() -> Vec<String> {
    Shells::local().interactive().unwrap_or_else(|| {
        let cmd = std::env::var("ComSpec")
            .ok()
            .filter(|cmd| !cmd.is_empty())
            .unwrap_or_else(|| "cmd.exe".into());
        vec![cmd]
    })
}

/// The folder the chief's shell starts in.
#[cfg(not(windows))]
fn home_folder(env: &BTreeMap<String, String>) -> String {
    env.get("HOME").cloned().unwrap_or_else(|| "/".into())
}

/// The folder the chief's shell starts in: `%USERPROFILE%`, else
/// the home `%HOMEDRIVE%%HOMEPATH%` names, else the system drive's
/// root.
#[cfg(windows)]
fn home_folder(_: &BTreeMap<String, String>) -> String {
    let var = |name: &str| {
        std::env::var(name).ok().filter(|value| !value.is_empty())
    };
    var("USERPROFILE")
        .or_else(|| {
            let drive = var("HOMEDRIVE")?;
            Some(format!("{drive}{}", var("HOMEPATH")?))
        })
        .unwrap_or_else(|| {
            let drive =
                var("SystemDrive").unwrap_or_else(|| "C:".into());
            format!("{drive}\\")
        })
}

/// The chief's own shell, in their home folder.
pub(super) fn unbounded() -> Launch {
    let mut env = std::env::vars()
        .filter(|(name, _)| !name.starts_with("HAMLET_"))
        .collect::<BTreeMap<_, _>>();
    terminal_env(&mut env);
    let cwd = home_folder(&env);
    Launch {
        argv: login_shell(),
        env,
        cwd,
    }
}

/// Opens the chief's shell at `size`. Its id.
pub(super) fn open(core: &mut Core<'_, '_>, size: Size) -> String {
    let launch = unbounded();
    // Without the `.exe` of a Windows program.
    let shell = Path::new(&launch.argv[0])
        .file_stem()
        .and_then(|name| name.to_str())
        .unwrap_or("shell")
        .to_owned();
    let number = core.terminals.next;
    core.terminals.next += 1;
    let view = TerminalView {
        agent: None,
        cols: size.cols,
        cwd: launch.cwd.clone(),
        exit: None,
        hamlet: None,
        id: new_id(),
        kind: TerminalKind::Shell,
        last: None,
        named: false,
        name: format!("{shell} {number}"),
        rows: size.rows,
        running: false,
        call: None,
        title: String::new(),
    };
    core.terminals.insert(
        view,
        Some(launch),
        Vec::new(),
        &core.inputs,
    )
}

/// How a kept terminal of `view` starts again, if it can.
pub(super) fn relaunch(view: &TerminalView) -> Option<Launch> {
    (view.agent.is_none() && view.hamlet.is_none()).then(unbounded)
}
