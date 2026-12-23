//! The sandbox: MXC, Microsoft's process isolation (ADR 0020). One
//! API starts a command in a ProcessContainer on Windows, in
//! bubblewrap on Linux and under Seatbelt on macOS.

use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::mpsc;
use std::time::Duration;

use hamlet_os::fs::path::text;
use mxc_sdk::v1::policy::{
    ClipboardPolicy, Containment, FilesystemPolicy, NetworkAction,
    NetworkEgressPolicy, NetworkIngressPolicy, NetworkPolicy,
    UiPolicy,
};
use mxc_sdk::v1::{self, ContainerRequest, SpawnOptions};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::runtime::Handle;
use tokio::sync::watch;

use crate::child::{Exit, Stdin, Stdout};
use crate::policy::{
    Policy, canon_text, is_within_text, temp_root, write_roots,
};

/// How often a command is looked at for its end.
const TICK: Duration = Duration::from_millis(10);

/// Bytes a pipe holds between the sandbox's threads and the caller.
const PIPE: usize = 64 * 1024;

/// What a command's input is.
pub(crate) enum Input {
    /// Nothing: the command reads the end of its input at once.
    Null,
    /// What the caller writes.
    Piped,
    /// The file's contents.
    File(fs::File),
}

/// What a machine needs to run MXC, in the words of a refusal.
#[cfg(target_os = "windows")]
const NEEDS: &str = "Windows 11 24H2 build 26100.9278 or later \
                     (25H2 26200.9278, 26H2 26300.9550 or 26H1 \
                     28000.2804), with process isolation enabled";
#[cfg(target_os = "linux")]
const NEEDS: &str =
    "bubblewrap 0.5.0 or later (`apt install bubblewrap`), on a \
     kernel and host policy that allow unprivileged user namespaces \
     (Ubuntu 24.04 restricts them with AppArmor: allow bwrap in a \
     profile, or set kernel.apparmor_restrict_unprivileged_userns=0)";
#[cfg(target_os = "macos")]
const NEEDS: &str = "macOS 15 or later";
#[cfg(not(any(
    target_os = "windows",
    target_os = "linux",
    target_os = "macos"
)))]
const NEEDS: &str = "Windows 11, Linux or macOS";

/// Whether MXC can confine a command on this machine, and if not,
/// why not.
pub(crate) fn probe() -> Result<(), String> {
    // The backend `Containment::Process` picks here, not any other
    // that is available (LXC with no bubblewrap).
    let backend = if cfg!(windows) {
        "processcontainer"
    } else if cfg!(target_os = "macos") {
        "seatbelt"
    } else {
        "bubblewrap"
    };
    if v1::available_backends()
        .iter()
        .any(|available| available.backend == backend)
    {
        return Ok(());
    }
    let reason = v1::platform_support()
        .reason
        .unwrap_or_else(|| "it has no backend here".into());
    Err(format!(
        "The sandbox is not available on this machine: {reason}. \
         Commands, MCP servers and tools added by hand need MXC, \
         which needs {NEEDS}. An agent with Full access can still \
         run commands."
    ))
}

/// A running command, and the thread that watches for its end.
pub(crate) struct Running {
    control: mpsc::Sender<Control>,
    exit: watch::Receiver<Option<Exit>>,
}

enum Control {
    Kill,
}

/// A started command and its pipes.
pub(crate) struct Started {
    pub running: Running,
    pub stdin: Option<Stdin>,
    pub stdout: Stdout,
    pub stderr: Stdout,
}

impl Running {
    /// Kills every process of the command. Dropped, it does so too.
    pub(crate) fn kill(&mut self) {
        let _ = self.control.send(Control::Kill);
    }

    pub(crate) async fn ended(&mut self) -> io::Result<Exit> {
        loop {
            if let Some(exit) = *self.exit.borrow_and_update() {
                return Ok(exit);
            }
            self.exit.changed().await.map_err(|_| {
                io::Error::other("the sandbox lost the command")
            })?;
        }
    }
}

/// Starts `argv`, confined to `policy`, from `cwd`, with `tmp` as its
/// temp folder.
pub(crate) fn spawn(
    policy: &Policy,
    argv: &[String],
    cwd: &str,
    tmp: &str,
    input: Input,
) -> Result<Started, String> {
    let runtime = Handle::try_current()
        .map_err(|_| "no runtime to run a command on".to_owned())?;
    let mut process = v1::spawn(
        request(policy, argv, cwd, tmp),
        SpawnOptions::default(),
    )
    .map_err(|error| {
        let mut words = error.message.clone();
        if let Some(fix) = &error.remediation {
            words.push(' ');
            words.push_str(fix);
        }
        format!("The sandbox could not start the command: {words}")
    })?;
    let missing = || "the sandbox gave no pipe".to_owned();
    let stdin = process.take_stdin().ok_or_else(missing)?;
    let stdout = process.take_stdout().ok_or_else(missing)?;
    let stderr = process.take_stderr().ok_or_else(missing)?;
    let stdin = match input {
        // Dropped, its pipe tells the command its input ended.
        Input::Null => {
            drop(stdin);
            None
        }
        Input::Piped => Some(write_pipe(stdin, runtime.clone())),
        Input::File(mut file) => {
            let mut stdin = stdin;
            std::thread::spawn(move || {
                let _ = io::copy(&mut file, &mut stdin);
            });
            None
        }
    };
    let (control, commands) = mpsc::channel();
    let (done, exit) = watch::channel(None);
    std::thread::spawn(move || {
        watch_command(process, &commands, &done);
    });
    Ok(Started {
        running: Running { control, exit },
        stdin,
        stdout: read_pipe(stdout, runtime.clone()),
        stderr: read_pipe(stderr, runtime),
    })
}

/// Owns the process until it ends: kills it when told to or when
/// nobody holds it, ends everything it started with it, and reports
/// how it ended.
fn watch_command(
    mut process: v1::MxcProcess,
    commands: &mpsc::Receiver<Control>,
    done: &watch::Sender<Option<Exit>>,
) {
    let id = process.id();
    loop {
        match commands.recv_timeout(TICK) {
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Ok(Control::Kill) => {
                end_group(id);
                let _ = process.kill();
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => {
                end_group(id);
                let _ = process.kill();
                // A closed channel returns at once, so the wait for
                // the end is paced here.
                std::thread::sleep(TICK);
            }
        }
        // The leader stays unreaped until `try_wait` below, so its
        // id stays taken and the signal reaches only its own group.
        let seen = peek(id);
        if seen.is_some() {
            end_group(id);
        }
        match process.try_wait() {
            Ok(None) => {}
            Ok(Some(code)) => {
                // No signal to the group from here: the leader is
                // reaped, so its id may be taken again by another
                // group. One that ended between the peek and the
                // wait leaves what it started to MXC's own cleanup.
                let exit = seen.unwrap_or(if code < 0 {
                    Exit::Unknown
                } else {
                    Exit::Code(code)
                });
                let _ = done.send(Some(exit));
                return;
            }
            Err(_) => {
                let _ = done.send(Some(Exit::Unknown));
                return;
            }
        }
    }
}

/// How a command that ended and is not yet reaped ended.
#[cfg(unix)]
fn peek(id: u32) -> Option<Exit> {
    use rustix::process::{WaitId, WaitIdOptions, waitid};
    let pid =
        rustix::process::Pid::from_raw(i32::try_from(id).ok()?)?;
    let options = WaitIdOptions::EXITED
        | WaitIdOptions::NOWAIT
        | WaitIdOptions::NOHANG;
    let status = waitid(WaitId::Pid(pid), options).ok()??;
    Some(match (status.exit_status(), status.terminating_signal()) {
        (Some(code), _) => Exit::Code(code),
        (None, Some(signal)) => Exit::Signal(signal),
        (None, None) => Exit::Unknown,
    })
}

/// A Windows job object ends the processes of a command with it.
#[cfg(not(unix))]
fn peek(_id: u32) -> Option<Exit> {
    None
}

/// Kills the process group the sandbox gave the command, whose
/// leader is `id`: a command that ended takes along what it started.
#[cfg(unix)]
fn end_group(id: u32) {
    use rustix::process::{Pid, Signal, kill_process_group};
    if let Some(pid) = i32::try_from(id).ok().and_then(Pid::from_raw)
    {
        let _ = kill_process_group(pid, Signal::KILL);
    }
}

#[cfg(not(unix))]
fn end_group(_id: u32) {}

/// A sandbox's output as the caller's async reader.
fn read_pipe(
    mut from: Box<dyn Read + Send>,
    runtime: Handle,
) -> Stdout {
    let (mut to, reader) = tokio::io::duplex(PIPE);
    std::thread::spawn(move || {
        let mut buffer = vec![0u8; PIPE];
        loop {
            match from.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if runtime
                        .block_on(to.write_all(&buffer[..n]))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });
    Box::pin(reader)
}

/// The caller's async writer as a sandbox's input.
fn write_pipe(
    mut to: Box<dyn Write + Send>,
    runtime: Handle,
) -> Stdin {
    let (writer, mut from) = tokio::io::duplex(PIPE);
    std::thread::spawn(move || {
        let mut buffer = vec![0u8; PIPE];
        loop {
            match runtime.block_on(from.read(&mut buffer)) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if to.write_all(&buffer[..n]).is_err()
                        || to.flush().is_err()
                    {
                        break;
                    }
                }
            }
        }
    });
    Box::pin(writer)
}

/// MXC's request for `argv` under `policy`.
fn request(
    policy: &Policy,
    argv: &[String],
    cwd: &str,
    tmp: &str,
) -> ContainerRequest {
    let mut request = ContainerRequest::new(command_line(argv));
    request.containment = containment(policy.net);
    request.filesystem = Some(filesystem(policy, tmp));
    request.network = Some(network(policy.net));
    request.working_directory = Some(cwd.to_owned());
    let mut env = policy.env.clone();
    for name in ["TEMP", "TMP", "TMPDIR"] {
        env.insert(name.into(), tmp.to_owned());
    }
    request.environment = Some(env.into_iter().collect());
    request.inherit_default_environment = Some(false);
    request.ui = Some(ui());
    request
}

/// What a command may do with the desktop: on Windows it may load
/// `user32`, which MXC's default denies, so that Node, PowerShell and
/// the like start at all; the clipboard and input stay closed to it.
fn ui() -> UiPolicy {
    UiPolicy {
        disable: !cfg!(windows),
        clipboard: ClipboardPolicy::None,
        allow_input_injection: false,
    }
}

/// The files `policy` lets a command read and write. MXC lets a deny
/// win over a grant and a path nested in another win over it, so a
/// hidden folder's own grants are carved out of it.
fn filesystem(policy: &Policy, tmp: &str) -> FilesystemPolicy {
    let texts = |list: &[std::path::PathBuf]| {
        list.iter().map(|path| text(path)).collect::<Vec<_>>()
    };
    let exists = |path: &String| Path::new(path).exists();
    let mut readonly = texts(&policy.ro);
    if policy.open {
        readonly.extend(machine());
    }
    readonly.extend(texts(&policy.locked));
    readonly.retain(exists);
    let mut readwrite = write_roots(policy, tmp);
    if policy.open {
        readwrite
            .extend(DEVICES.iter().map(|path| (*path).to_owned()));
        if policy.net {
            readwrite
                .extend(NAMES.iter().map(|path| (*path).to_owned()));
        }
    }
    readwrite.retain(exists);
    FilesystemPolicy {
        readonly_paths: readonly,
        readwrite_paths: readwrite,
        denied_paths: hidden(policy, tmp),
        clear_policy_on_exit: None,
    }
}

/// The socket macOS resolves names through. A read-only root denies
/// connecting to any socket in it, which a grant nested in the root
/// restores.
#[cfg(target_os = "macos")]
const NAMES: [&str; 1] = ["/private/var/run/mDNSResponder"];

#[cfg(not(target_os = "macos"))]
const NAMES: [&str; 0] = [];

/// The devices a command writes while it can read all of the machine.
/// A read-only root takes writes from the devices in it, which a
/// grant nested in the root restores (macOS only: Linux mounts its
/// own, see `machine`).
#[cfg(target_os = "macos")]
const DEVICES: [&str; 5] = [
    "/dev/null",
    "/dev/zero",
    "/dev/tty",
    "/dev/dtracehelper",
    "/dev/ptmx",
];

#[cfg(not(target_os = "macos"))]
const DEVICES: [&str; 0] = [];

/// What a command that reads the machine reads: the root of its
/// files.
fn machine() -> Vec<String> {
    if cfg!(windows) {
        let drive = std::env::var("SystemDrive")
            .unwrap_or_else(|_| "C:".into());
        vec![format!("{drive}\\")]
    } else if cfg!(target_os = "linux") {
        // Bubblewrap mounts its own `/dev` and `/proc` first and then
        // the grants over them, and a bind of the host's `/dev` takes
        // the use of its devices away. So each entry of the root is
        // read but those, links, which bubblewrap makes itself, and
        // what the server's account cannot read, which MXC refuses to
        // grant (`/lost+found`, `/root`). The host's `/tmp` is read
        // over the private one bubblewrap makes.
        let Ok(entries) = fs::read_dir("/") else {
            return vec!["/".into()];
        };
        let mut paths = entries
            .flatten()
            .filter(|entry| {
                !matches!(
                    entry.file_name().to_str(),
                    Some("dev" | "proc")
                ) && entry.file_type().is_ok_and(|kind| {
                    !kind.is_symlink()
                        && if kind.is_dir() {
                            fs::read_dir(entry.path()).is_ok()
                        } else {
                            // A pipe or a socket would block the
                            // open.
                            kind.is_file()
                                && fs::File::open(entry.path())
                                    .is_ok()
                        }
                })
            })
            .map(|entry| text(&entry.path()))
            .collect::<Vec<_>>();
        paths.sort();
        paths
    } else {
        vec!["/".into()]
    }
}

/// The paths a command that reads the machine may not, apart from
/// the ones inside them it is granted.
fn hidden(policy: &Policy, tmp: &str) -> Vec<String> {
    if !policy.open {
        return Vec::new();
    }
    let grants = policy
        .ro
        .iter()
        .chain(&policy.rw)
        .map(|path| canon_text(&text(path)))
        .chain([canon_text(tmp)])
        .collect::<Vec<_>>();
    let mut denied = Vec::new();
    // Another house's temp folder is as private as the house.
    for path in policy
        .hidden
        .iter()
        .map(|path| text(path))
        .chain([temp_root()])
    {
        carve(&canon_text(&path), &grants, &mut denied);
    }
    denied
}

/// Adds `path` to `denied`, less what `grants` hold in it: its
/// entries that no grant is in or holds, and the ones that hold a
/// grant less theirs in turn. Linux needs none of that: bubblewrap
/// masks a denied folder and mounts the grants inside it over the
/// mask, so what is made there later stays out of reach.
fn carve(path: &str, grants: &[String], denied: &mut Vec<String>) {
    if !Path::new(path).exists() || grants.iter().any(|g| g == path) {
        return;
    }
    if cfg!(target_os = "linux")
        || !grants.iter().any(|grant| is_within_text(grant, path))
    {
        denied.push(path.to_owned());
        return;
    }
    let Ok(entries) = fs::read_dir(path) else {
        denied.push(path.to_owned());
        return;
    };
    for entry in entries.flatten() {
        let entry = text(&entry.path());
        // MXC resolves a link to what it names, so a link to a grant
        // would take the grant away.
        let real = canon_text(&entry);
        let overlaps = |other: &String| {
            is_within_text(&real, other)
                || is_within_text(other, &real)
        };
        if !grants.iter().any(|grant| is_within_text(&entry, grant))
            && !(real != entry && grants.iter().any(overlaps))
        {
            carve(&entry, grants, denied);
        }
    }
}

/// The network a command reaches: all of it, or none. Linux's
/// bubblewrap puts it in a network namespace of its own, which the
/// host's loopback and inbound connections do not reach, so there the
/// inbound side stays closed, and MXC refuses it open.
fn network(open: bool) -> NetworkPolicy {
    let action = if open {
        NetworkAction::Allow
    } else {
        NetworkAction::Deny
    };
    let inbound = if cfg!(target_os = "linux") {
        NetworkAction::Deny
    } else {
        action
    };
    NetworkPolicy {
        egress: Some(NetworkEgressPolicy {
            default: Some(action),
            ..NetworkEgressPolicy::default()
        }),
        ingress: Some(NetworkIngressPolicy {
            default: Some(inbound),
            host_loopback: Some(inbound),
        }),
        ..NetworkPolicy::default()
    }
}

/// The services a program asks of macOS for users and groups, logs,
/// trust, preferences and audio, and for names and certificates with
/// the network open.
#[cfg(target_os = "macos")]
const SERVICES: [&str; 25] = [
    "com.apple.system.opendirectoryd.libinfo",
    "com.apple.system.opendirectoryd.membership",
    "com.apple.system.DirectoryService.libinfo_v1",
    "com.apple.PowerManagement.control",
    "com.apple.cfprefsd.daemon",
    "com.apple.cfprefsd.agent",
    "com.apple.analyticsd",
    "com.apple.analyticsd.messagetracer",
    "com.apple.appsleep",
    "com.apple.bsd.dirhelper",
    "com.apple.diagnosticd",
    "com.apple.dt.automationmode.reader",
    "com.apple.espd",
    "com.apple.logd",
    "com.apple.logd.events",
    "com.apple.secinitd",
    "com.apple.xpc.activity.unmanaged",
    "com.apple.trustd",
    "com.apple.trustd.agent",
    "com.apple.TrustEvaluationAgent",
    "com.apple.SecurityServer",
    "com.apple.audio.audiohald",
    "com.apple.audio.AudioComponentRegistrar",
    "com.apple.securityd",
    "com.apple.ocspd",
];

#[cfg(target_os = "macos")]
const NET_SERVICES: [&str; 5] = [
    "com.apple.dnssd.service",
    "com.apple.SystemConfiguration.configd",
    "com.apple.SystemConfiguration.DNSConfiguration",
    "com.apple.SystemConfiguration.helper",
    "com.apple.networkd",
];

#[cfg(target_os = "macos")]
fn containment(net: bool) -> Containment {
    use mxc_sdk::v1::configs::SeatbeltConfig;
    let mut config = SeatbeltConfig::default();
    config.extra_mach_lookups = SERVICES
        .iter()
        .chain(NET_SERVICES.iter().filter(|_| net))
        .map(|name| (*name).to_owned())
        .collect();
    Containment::Seatbelt(config)
}

#[cfg(not(target_os = "macos"))]
fn containment(_net: bool) -> Containment {
    Containment::Process
}

/// The one string MXC runs: `argv` as a shell line that replaces the
/// shell, or as a command line of Windows.
#[cfg(not(windows))]
fn command_line(argv: &[String]) -> String {
    let mut line = String::from("exec");
    for word in argv {
        line.push_str(" '");
        line.push_str(&word.replace('\'', r"'\''"));
        line.push('\'');
    }
    line
}

#[cfg(windows)]
fn command_line(argv: &[String]) -> String {
    argv.iter()
        .map(|word| windows_word(word))
        .collect::<Vec<_>>()
        .join(" ")
}

/// `word` as the C runtime reads it back out of a command line.
#[cfg(windows)]
fn windows_word(word: &str) -> String {
    if !word.is_empty()
        && !word.contains([' ', '\t', '\n', '\x0b', '"'])
    {
        return word.to_owned();
    }
    let mut quoted = String::from("\"");
    let mut slashes = 0;
    for c in word.chars() {
        match c {
            '\\' => slashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(slashes * 2 + 1));
                quoted.push('"');
                slashes = 0;
            }
            _ => {
                quoted.push_str(&"\\".repeat(slashes));
                quoted.push(c);
                slashes = 0;
            }
        }
    }
    quoted.push_str(&"\\".repeat(slashes * 2));
    quoted.push('"');
    quoted
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn a_command_line_quotes_each_word() {
        let argv = ["echo", "it's", "a b"].map(String::from);
        assert_eq!(
            command_line(&argv),
            r"exec 'echo' 'it'\''s' 'a b'"
        );
    }
}
