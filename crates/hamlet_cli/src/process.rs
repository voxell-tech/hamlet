//! Local server discovery and the lifetimes of the server and window.

#![expect(
    unsafe_code,
    reason = "on Unix a session's leader is made between fork and \
              exec, and on Windows a process is opened by its ID"
)]

pub mod server;

use std::io::{self, Read, Seek, SeekFrom};
#[cfg(unix)]
use std::os::unix::{
    fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    process::{CommandExt, ExitStatusExt},
};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::time::Duration;
use std::{env, fs};

use anyhow::{Context, Result, anyhow, bail};
use hamlet_protocol::client::Confinement;
use hamlet_protocol::client::discovery::{self, Chosen, Running};
use hamlet_update::Version;
#[cfg(unix)]
use rustix::io::Errno;
#[cfg(unix)]
use rustix::process::{Pid, Signal, kill_process, test_kill_process};
use tokio::process::Child;
use tokio::time::{Instant, sleep, timeout};

use crate::client::{self, Greeting, ServerAddress};
use crate::tray;

/// What `hamlet`, `hamlet stop` and `hamlet status` do with the
/// local server.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ServiceAction {
    /// Starts the server, unless one runs, and opens a window on it.
    Start,
    Stop,
    Status,
}

/// A server started for a home that never became ready. It reads as
/// the words for a terminal; `reason` and `log` are for a dialog.
#[derive(Debug)]
pub struct NotReady {
    message: String,
    /// The server's own last error, from its log.
    pub reason: Option<String>,
    pub log: PathBuf,
}

impl std::fmt::Display for NotReady {
    fn fmt(
        &self,
        f: &mut std::fmt::Formatter<'_>,
    ) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for NotReady {}

impl NotReady {
    fn new(home: &Path, why: &str) -> Self {
        let log = home.join("server.log");
        let tail = log_tail(home);
        // The server ends its log with `Error: ` and why it stopped,
        // its causes on the lines after.
        let reason = tail
            .rfind("Error: ")
            .filter(|&at| at == 0 || tail[..at].ends_with('\n'))
            .map(|at| tail[at + "Error: ".len()..].to_owned());
        Self {
            message: format!(
                "Cannot start the server: {why}. Inspect {} and \
                 hamlet status before trying again.\n{tail}",
                log.display()
            ),
            reason,
            log,
        }
    }
}

fn nonempty(name: &str) -> Option<String> {
    env::var(name).ok().filter(|s| !s.is_empty())
}

/// The local home the environment selects.
pub fn home() -> Result<PathBuf> {
    Ok(discovery::home(nonempty)?)
}

/// The server the environment selects.
pub fn address() -> Result<ServerAddress> {
    Ok(ServerAddress::find(nonempty)?)
}

fn running(home: &Path) -> Result<Option<Running>> {
    Ok(Running::read(home)?)
}

/// The longest a server that runs well takes to answer.
const ANSWERS_WITHIN: Duration = Duration::from_secs(2);

async fn greeting(address: &ServerAddress) -> Option<Greeting> {
    timeout(ANSWERS_WITHIN, client::greet(address))
        .await
        .ok()?
        .ok()
}

async fn is_answering(address: &ServerAddress) -> bool {
    greeting(address).await.is_some()
}

/// The home's server, which took the realm's token.
struct Found {
    record: Running,
    address: ServerAddress,
    build: Build,
}

/// A running server's build, beside this program's.
#[derive(Debug, PartialEq, Eq)]
enum Build {
    Same,
    /// An older one, or one of this version whose state this build
    /// cannot read, as two builds from source are.
    Older,
    Newer(Version),
}

impl Build {
    fn of(version: Option<&str>, greeting: Greeting) -> Self {
        let ours = hamlet_update::current();
        match version
            .and_then(|version| version.parse::<Version>().ok())
        {
            Some(theirs) if theirs > ours => Self::Newer(theirs),
            Some(theirs)
                if theirs == ours && greeting == Greeting::Read =>
            {
                Self::Same
            }
            _ => Self::Older,
        }
    }
}

/// The one process `pid` names, never a process group.
#[cfg(unix)]
fn process(pid: u32) -> Option<Pid> {
    i32::try_from(pid).ok().and_then(Pid::from_raw)
}

#[cfg(unix)]
fn is_alive(pid: u32) -> bool {
    // EPERM says the process exists but is not ours to signal.
    process(pid)
        .is_some_and(|pid| test_kill_process(pid) != Err(Errno::SRCH))
}

#[cfg(unix)]
fn signal(pid: u32, signal: Signal) -> Result<()> {
    let pid = process(pid).context("Invalid process ID")?;
    match kill_process(pid, signal) {
        Err(error) if error != Errno::SRCH => {
            Err(io::Error::from(error).into())
        }
        _ => Ok(()),
    }
}

#[cfg(windows)]
mod kernel32 {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::io::{
        AsRawHandle, FromRawHandle, OwnedHandle,
    };
    use std::time::Duration;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn OpenProcess(
            access: u32,
            inherit: i32,
            pid: u32,
        ) -> *mut c_void;
        fn WaitForSingleObject(handle: *mut c_void, ms: u32) -> u32;
        fn TerminateProcess(handle: *mut c_void, code: u32) -> i32;
        fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
    }

    const CTRL_BREAK_EVENT: u32 = 1;

    const PROCESS_TERMINATE: u32 = 0x0001;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const INFINITE: u32 = u32::MAX;
    const WAIT_OBJECT_0: u32 = 0;
    const WAIT_TIMEOUT: u32 = 0x0102;
    const ERROR_ACCESS_DENIED: i32 = 5;

    fn open(pid: u32, access: u32) -> io::Result<OwnedHandle> {
        // SAFETY: the call reads only its arguments.
        let handle = unsafe { OpenProcess(access, 0, pid) };
        if handle.is_null() {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: the handle was just opened, and nothing else owns
        // it.
        Ok(unsafe { OwnedHandle::from_raw_handle(handle) })
    }

    pub(super) fn is_alive(pid: u32) -> bool {
        match open(
            pid,
            SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION,
        ) {
            Ok(process) => {
                // SAFETY: the handle is open while `process` lives.
                let state = unsafe {
                    WaitForSingleObject(process.as_raw_handle(), 0)
                };
                state == WAIT_TIMEOUT
            }
            // Denied says the process exists but is not ours.
            Err(error) => {
                error.raw_os_error() == Some(ERROR_ACCESS_DENIED)
            }
        }
    }

    /// Sends Ctrl-Break to the process group `pid` leads on this
    /// console.
    pub(super) fn interrupt(pid: u32) -> io::Result<()> {
        // SAFETY: the call reads only its arguments.
        if unsafe { GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, pid) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    pub(super) fn terminate(pid: u32) -> io::Result<()> {
        end(&open(pid, PROCESS_TERMINATE)?)
    }

    /// The process `pid`, opened to wait for and to end.
    pub(super) fn open_held(pid: u32) -> io::Result<OwnedHandle> {
        open(
            pid,
            SYNCHRONIZE
                | PROCESS_TERMINATE
                | PROCESS_QUERY_LIMITED_INFORMATION,
        )
    }

    /// Waits `within` at most for `process` to end, and says whether
    /// it has.
    pub(super) fn has_ended(
        process: &OwnedHandle,
        within: Duration,
    ) -> io::Result<bool> {
        let ms = u32::try_from(within.as_millis())
            .unwrap_or(INFINITE)
            .min(INFINITE - 1);
        // SAFETY: the handle is open while `process` lives.
        match unsafe {
            WaitForSingleObject(process.as_raw_handle(), ms)
        } {
            WAIT_OBJECT_0 => Ok(true),
            WAIT_TIMEOUT => Ok(false),
            _ => Err(io::Error::last_os_error()),
        }
    }

    pub(super) fn end(process: &OwnedHandle) -> io::Result<()> {
        // SAFETY: the handle is open while `process` lives.
        if unsafe { TerminateProcess(process.as_raw_handle(), 1) }
            == 0
        {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

#[cfg(windows)]
use kernel32::is_alive;

/// Asks the server `pid` of `home` to stop, and waits until it has.
#[cfg(unix)]
async fn stop(pid: u32, home: &Path) -> Result<()> {
    signal(pid, Signal::TERM)?;
    wait_gone(pid, home, "no SIGKILL was sent").await
}

/// Ends the server `pid` of `home`. Windows has no signal another
/// console can send a detached process, so it is terminated, and the
/// kill-on-close job it put itself in ends pi and every command with
/// it. Its record is removed for it.
#[cfg(windows)]
async fn stop(pid: u32, home: &Path) -> Result<()> {
    kernel32::terminate(pid)?;
    wait_gone(pid, home, "it was terminated").await?;
    match fs::remove_file(home.join("server.json")) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => {
            Err(error.into())
        }
        _ => Ok(()),
    }
}

async fn wait_gone(pid: u32, home: &Path, sent: &str) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while is_alive(pid) {
        anyhow::ensure!(
            Instant::now() < deadline,
            "Process {pid} is still stopping after 30 seconds. \
             Inspect {}; {sent}.",
            home.join("server.log").display()
        );
        sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

/// Waits, thirty seconds at most, for the process `pid` to end.
pub async fn wait_ended(pid: u32) -> Result<()> {
    let deadline = Instant::now() + Duration::from_secs(30);
    while is_alive(pid) {
        anyhow::ensure!(
            Instant::now() < deadline,
            "Process {pid} is still running after 30 seconds."
        );
        sleep(Duration::from_millis(100)).await;
    }
    Ok(())
}

/// What stops `hamlet dev` and `hamlet server`: Ctrl-C and its kin.
struct Stops {
    #[cfg(unix)]
    signals: [tokio::signal::unix::Signal; 3],
    #[cfg(windows)]
    interrupt: tokio::signal::windows::CtrlC,
    #[cfg(windows)]
    brk: tokio::signal::windows::CtrlBreak,
    #[cfg(windows)]
    close: tokio::signal::windows::CtrlClose,
}

impl Stops {
    fn new() -> Result<Self> {
        #[cfg(unix)]
        {
            use tokio::signal::unix::{SignalKind, signal};
            Ok(Self {
                signals: [
                    signal(SignalKind::interrupt())?,
                    signal(SignalKind::terminate())?,
                    signal(SignalKind::hangup())?,
                ],
            })
        }
        #[cfg(windows)]
        {
            use tokio::signal::windows::{
                ctrl_break, ctrl_c, ctrl_close,
            };
            Ok(Self {
                interrupt: ctrl_c()?,
                brk: ctrl_break()?,
                close: ctrl_close()?,
            })
        }
    }

    async fn next(&mut self) {
        #[cfg(unix)]
        {
            let [interrupt, terminate, hangup] = &mut self.signals;
            tokio::select! {
                _ = interrupt.recv() => {}
                _ = terminate.recv() => {}
                _ = hangup.recv() => {}
            }
        }
        #[cfg(windows)]
        {
            tokio::select! {
                _ = self.interrupt.recv() => {}
                _ = self.brk.recv() => {}
                _ = self.close.recv() => {}
            }
        }
    }
}

async fn inspect(home: &Path) -> Result<Option<Found>> {
    let Some(record) = running(home)? else {
        return Ok(None);
    };
    if !is_alive(record.pid) {
        return Ok(None);
    }
    if let Ok(address) = record.address(home)
        && let Some(greeting) = greeting(&address).await
    {
        let build = Build::of(record.version.as_deref(), greeting);
        return Ok(Some(Found {
            record,
            address,
            build,
        }));
    }
    if !is_alive(record.pid) {
        return Ok(None);
    }
    bail!(
        "Process {} for {} is alive but does not answer with the \
         realm's token; it is not ours to touch. Inspect it on its \
         machine; no signal was sent.",
        record.pid,
        home.display()
    )
}

/// The checkout, as a plain path: Bevy's file watcher strips it from
/// the paths it receives, which never hold a `..`. Two folders up
/// from this crate, which Cargo names in full; with its links
/// resolved where it can be found.
fn repo() -> PathBuf {
    let manifest = Path::new(env!("CARGO_MANIFEST_DIR"));
    let root =
        manifest.parent().and_then(Path::parent).unwrap_or(manifest);
    root.canonicalize().unwrap_or_else(|_| root.to_path_buf())
}

fn server_command(
    server: &Path,
    home: &Path,
    port: u16,
    faux: Option<&str>,
) -> Command {
    let mut command = Command::new(server);
    command
        .arg("--port")
        .arg(port.to_string())
        .env("HAMLET_HOME", home);
    if let Some(faux) = faux {
        command.arg("--faux").arg(faux);
    }
    command
}

#[cfg(unix)]
pub fn serve(port: u16, faux: Option<&str>) -> Result<i32> {
    let server = find_binary("hamlet_server", "HAMLET_SERVER_BIN")?;
    let mut command = server_command(&server, &home()?, port, faux);
    Err(command.exec()).context(
        "Cannot start hamlet_server; build it or set \
         HAMLET_SERVER_BIN",
    )
}

/// Serves in the foreground. The server shares this console, so
/// Ctrl-C reaches it, and this process outlives it to give its exit
/// code.
#[cfg(windows)]
pub fn serve(port: u16, faux: Option<&str>) -> Result<i32> {
    let server = find_binary("hamlet_server", "HAMLET_SERVER_BIN")?;
    let command = server_command(&server, &home()?, port, faux);
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            let mut stops = Stops::new()?;
            let mut server = tokio::process::Command::from(command)
                .spawn()
                .context(
                    "Cannot start hamlet_server; build it or set \
                     HAMLET_SERVER_BIN",
                )?;
            loop {
                tokio::select! {
                    status = server.wait() => {
                        return Ok(exit_code(status?));
                    }
                    () = stops.next() => {}
                }
            }
        })
}

#[cfg(unix)]
pub(crate) fn session(command: &mut Command) {
    // SAFETY: the child calls only setsid, which is
    // async-signal-safe, before exec, allocates nothing and touches
    // no shared state.
    unsafe {
        command.pre_exec(|| {
            rustix::process::setsid()?;
            Ok(())
        });
    }
}

#[cfg(windows)]
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

#[cfg(windows)]
pub(crate) fn session(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    command
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP);
}

fn is_executable(path: &Path) -> bool {
    #[cfg(unix)]
    {
        fs::metadata(path)
            .is_ok_and(|m| m.is_file() && m.mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        path.is_file()
    }
}

pub(crate) fn find_binary(
    name: &str,
    variable: &str,
) -> Result<PathBuf> {
    if let Some(path) = nonempty(variable) {
        return Ok(path.into());
    }
    // Prefer the binary built beside this CLI, before an unrelated
    // installation on PATH.
    if let Some(dir) = env::current_exe()?.parent() {
        let path =
            dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        if is_executable(&path) {
            return Ok(path);
        }
    }
    for dir in
        env::split_paths(&env::var_os("PATH").unwrap_or_default())
    {
        let path =
            dir.join(format!("{name}{}", env::consts::EXE_SUFFIX));
        if is_executable(&path) {
            return Ok(path);
        }
    }
    bail!(
        "No {name} found. Build it with cargo build --bin {name}, \
         or set {variable}."
    )
}

fn window_command(app: &Path, address: &ServerAddress) -> Command {
    let mut command = Command::new(app);
    command
        .env("HAMLET_SERVER", &address.url)
        .env("HAMLET_TOKEN", &address.token);
    // The web engine fails when the window starts in System32, where
    // a scheduled task or a service starts what it opens, so the
    // window starts in its own folder instead. A relative HAMLET_VIEW
    // still means the caller's folder.
    #[cfg(windows)]
    if let Some(folder) =
        app.parent().filter(|folder| !folder.as_os_str().is_empty())
    {
        command.current_dir(folder);
        if let Some(view) = env::var_os("HAMLET_VIEW")
            .filter(|view| Path::new(view).is_relative())
            .and_then(|view| std::path::absolute(view).ok())
        {
            command.env("HAMLET_VIEW", view);
        }
    }
    command
}

/// Opens a window on `address` in its own session, and leaves it.
pub fn open_detached(address: &ServerAddress) -> Result<()> {
    open_window(address).map(drop)
}

/// Opens a window on `address`, in its own session. The caller reaps
/// it once it closes.
pub fn open_window(
    address: &ServerAddress,
) -> Result<std::process::Child> {
    const SERVES: &str =
        "No stop was requested; hamlet status reports the server.";
    let app =
        find_binary("hamlet_app", "HAMLET_APP").map_err(|error| {
            anyhow!("Cannot open a window: {error} {SERVES}")
        })?;
    let mut command = window_command(&app, address);
    session(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| {
            // Security software that blocks a program makes Windows
            // deny starting it.
            let advice = if cfg!(windows)
                && error.kind() == io::ErrorKind::PermissionDenied
            {
                "Security software may be blocking it: allow \
                 Hamlet's folder there, then open again."
            } else {
                "Reinstall Hamlet, or set HAMLET_APP to the window's \
                 executable."
            };
            anyhow!(
                "Cannot open a window: {} did not start: \
                 {error}\n\n{advice} {SERVES}",
                app.display()
            )
        })
}

fn exit_code(status: ExitStatus) -> i32 {
    if let Some(code) = status.code() {
        return code;
    }
    #[cfg(unix)]
    {
        128 + status.signal().unwrap_or(1)
    }
    #[cfg(not(unix))]
    {
        1
    }
}

pub async fn window() -> Result<i32> {
    let app = find_binary("hamlet_app", "HAMLET_APP")?;
    let command = window_command(&app, &address()?);
    Ok(exit_code(
        tokio::process::Command::from(command)
            .status()
            .await
            .with_context(|| {
                format!("Cannot open {}", app.display())
            })?,
    ))
}

fn log_tail(home: &Path) -> String {
    let read = (|| -> Result<String> {
        let mut file = fs::File::open(home.join("server.log"))?;
        let start = file.metadata()?.len().saturating_sub(8192);
        file.seek(SeekFrom::Start(start))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        let mut secrets = Vec::new();
        for name in ["HAMLET_API_KEY", "HAMLET_TOKEN"] {
            if let Some(secret) = nonempty(name) {
                secrets.push(secret);
            }
        }
        match fs::read(home.join("credentials.json")) {
            Ok(bytes) => {
                let stored = serde_json::from_slice::<
                    serde_json::Value,
                >(&bytes)?;
                let token = stored["connection"]["token"]
                    .as_str()
                    .context("Invalid connection token")?;
                if !token.is_empty() {
                    secrets.push(token.to_owned());
                }
                let models = stored["models"]
                    .as_object()
                    .context("Invalid model credentials")?;
                for credential in models.values() {
                    let fields = match credential["type"].as_str() {
                        Some("api_key") => &["key"][..],
                        Some("oauth") => &["access", "refresh"][..],
                        _ => bail!("Unknown credential type"),
                    };
                    for field in fields {
                        if let Some(value) = credential.get(field) {
                            let secret = value.as_str().context(
                                "Invalid credential value",
                            )?;
                            if !secret.is_empty() {
                                secrets.push(secret.to_owned());
                            }
                        }
                    }
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
            }
            Err(error) => return Err(error.into()),
        }
        secrets.sort_by_key(|s| std::cmp::Reverse(s.len()));
        for secret in secrets {
            text = text.replace(&secret, "[REDACTED]");
        }
        Ok(text.trim_end().into())
    })();
    read.unwrap_or_else(|_| {
        "The end of server.log could not be read safely.".into()
    })
}

fn mkdir(home: &Path) -> Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    builder.mode(0o700);
    builder.create(home)?;
    Ok(())
}

/// Starts a server for `home`, or finds the one another `hamlet`
/// started meanwhile, whatever its build.
async fn start(home: &Path) -> Result<Found> {
    mkdir(home)?;
    let mut log = fs::OpenOptions::new();
    log.create(true).append(true);
    #[cfg(unix)]
    log.mode(0o600);
    let log = log.open(home.join("server.log"))?;
    let log_start = log.metadata()?.len();
    let server = find_binary("hamlet_server", "HAMLET_SERVER_BIN")?;
    let mut command = server_command(&server, home, 0, None);
    session(&mut command);
    command
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log);
    let mut child = command.spawn().context(
        "Cannot start the server process; check HAMLET_SERVER_BIN",
    )?;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        if let Ok(Some(found)) = inspect(home).await {
            return Ok(found);
        }
        if child.try_wait()?.is_some() {
            let recent =
                fs::read(home.join("server.log")).unwrap_or_default();
            let recent = String::from_utf8_lossy(
                recent.get(log_start as usize..).unwrap_or_default(),
            );
            if !recent.contains("A server already runs for ")
                && !recent.contains("EADDRINUSE")
            {
                return Err(NotReady::new(
                    home,
                    "it exited before becoming ready",
                )
                .into());
            }
        }
        sleep(Duration::from_millis(100)).await;
    }
    Err(NotReady::new(
        home,
        "it did not become ready within 15 seconds",
    )
    .into())
}

/// The server the environment selects: the local home's, started
/// unless it serves, with its tray, or the one `HAMLET_SERVER` names.
pub async fn ensure() -> Result<ServerAddress> {
    match discovery::choose(nonempty)? {
        Chosen::At(address) => Ok(address),
        Chosen::Home(home) => ensure_in(&home).await,
    }
}

/// The local home's server, started unless it serves, with its tray,
/// whatever `HAMLET_SERVER` says: after an update, which stopped the
/// home's server, the one the old window was open on is gone.
pub async fn ensure_local() -> Result<ServerAddress> {
    ensure_in(&home()?).await
}

async fn ensure_in(home: &Path) -> Result<ServerAddress> {
    let address = serving(home).await?.address;
    tray::open(home);
    Ok(address)
}

/// The home's server for this program to open on, started when none
/// serves and in an older build's place.
async fn serving(home: &Path) -> Result<Found> {
    let Some(found) = inspect(home).await? else {
        return start(home).await;
    };
    match found.build {
        Build::Same => Ok(found),
        Build::Older => {
            stop(found.record.pid, home).await?;
            tray::gone(home).await;
            start(home).await
        }
        Build::Newer(version) => bail!(
            "The server for {} is Hamlet {version}, newer than this \
             Hamlet {}. Open Hamlet {version}, or stop its server \
             first, from the tray or with hamlet stop.",
            home.display(),
            hamlet_update::current()
        ),
    }
}

/// Stops the local home's server, if one serves, whichever server
/// the environment otherwise selects, and waits for its tray to
/// leave.
pub async fn stop_home() -> Result<()> {
    let home = home()?;
    if let Some(found) = inspect(&home).await? {
        stop(found.record.pid, &home).await?;
    }
    tray::gone(&home).await;
    Ok(())
}

/// Closes `window` as `hamlet dev` closes its own, and waits for it,
/// ten seconds at most before it is killed.
pub fn end_window(window: &mut std::process::Child) -> Result<()> {
    #[cfg(unix)]
    signal(window.id(), Signal::TERM)?;
    // The window has no console to take an event on.
    #[cfg(windows)]
    window.kill()?;
    let deadline =
        std::time::Instant::now() + Duration::from_secs(10);
    while window.try_wait()?.is_none() {
        if std::time::Instant::now() >= deadline {
            window.kill()?;
            window.wait()?;
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// The window, ready to open on `address`.
pub fn window_for(address: &ServerAddress) -> Result<Command> {
    Ok(window_command(
        &find_binary("hamlet_app", "HAMLET_APP")?,
        address,
    ))
}

pub async fn service(action: ServiceAction) -> Result<i32> {
    let address = match discovery::choose(nonempty)? {
        Chosen::Home(home) => {
            return local_service(action, &home).await;
        }
        Chosen::At(address) => address,
    };
    anyhow::ensure!(
        action != ServiceAction::Stop,
        "Cannot stop HAMLET_SERVER here. A server elsewhere is \
         stopped on its own machine."
    );
    if action == ServiceAction::Status {
        let live = is_answering(&address).await;
        println!(
            "hamlet: {} at {}",
            if live { "running" } else { "not answering" },
            address.url
        );
        return Ok(i32::from(!live));
    }
    open_detached(&address)?;
    Ok(0)
}

async fn local_service(
    action: ServiceAction,
    home: &Path,
) -> Result<i32> {
    let found = match action {
        ServiceAction::Start => Some(serving(home).await?),
        ServiceAction::Stop | ServiceAction::Status => {
            inspect(home).await?
        }
    };
    if let (ServiceAction::Start, Some(found)) = (action, &found)
        && let Some(Confinement::Unavailable { reason }) =
            &found.record.confinement
    {
        println!("The server's sandbox is unavailable: {reason}");
    }
    let Some(Found {
        record, address, ..
    }) = found
    else {
        let stale = running(home)?.is_some();
        if action == ServiceAction::Stop {
            if stale {
                fs::remove_file(home.join("server.json"))?;
            }
            // A tray can still be closing its windows after its
            // server has gone.
            tray::gone(home).await;
        }
        println!(
            "hamlet: {}not running",
            if stale { "stale server.json; " } else { "" }
        );
        return Ok(i32::from(action != ServiceAction::Stop));
    };
    if action == ServiceAction::Stop {
        stop(record.pid, home).await?;
        tray::gone(home).await;
        println!("hamlet: stopped");
    } else {
        println!(
            "hamlet: running at {}; pid {}; started {}; log {}",
            record.url,
            record.pid,
            record.started,
            home.join("server.log").display()
        );
        if action == ServiceAction::Start {
            tray::open(home);
            open_detached(&address)?;
        }
    }
    Ok(0)
}

fn canonical(path: &Path) -> Result<PathBuf> {
    match fs::canonicalize(path) {
        Ok(path) => Ok(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            let parent =
                path.parent().context("No parent for home")?;
            Ok(canonical(parent)?
                .join(path.file_name().context("No name for home")?))
        }
        Err(error) => Err(error.into()),
    }
}

fn dev_home(chosen: Option<&str>) -> Result<PathBuf> {
    // On Unix the temp folder is shared by every account.
    #[cfg(unix)]
    let scratch =
        format!("hamlet-dev-{}", rustix::process::getuid().as_raw());
    #[cfg(windows)]
    let scratch = "hamlet-dev";
    let path = chosen
        .map(PathBuf::from)
        .or_else(|| nonempty("HAMLET_HOME").map(PathBuf::from))
        .unwrap_or_else(|| env::temp_dir().join(scratch));
    let path = std::path::absolute(&path)?;
    let ordinary = discovery::home(|name| {
        if name == "HAMLET_HOME" {
            None
        } else {
            nonempty(name)
        }
    })?;
    anyhow::ensure!(
        chosen != Some("~/.hamlet")
            && canonical(&path)? != canonical(&ordinary)?,
        "hamlet dev refuses ~/.hamlet; choose a scratch realm with \
         --home or HAMLET_HOME."
    );
    if !path.exists() {
        mkdir(&path)?;
    }
    let stat = fs::symlink_metadata(&path)?;
    let unsafe_reason = if stat.is_symlink() {
        Some("a symbolic link")
    } else if !stat.is_dir() {
        Some("not a directory")
    } else {
        shared(&stat)
    };
    if let Some(reason) = unsafe_reason {
        bail!("unsafe scratch realm {}: {reason}.", path.display());
    }
    Ok(path)
}

/// Why a scratch home's folder is open to other accounts, if it is.
#[cfg(unix)]
fn shared(stat: &fs::Metadata) -> Option<&'static str> {
    if stat.uid() != rustix::process::getuid().as_raw() {
        Some("not owned by the current user")
    } else if stat.mode() & 0o022 != 0 {
        Some("writable by group or others")
    } else {
        None
    }
}

/// Why a scratch home's folder is open to other accounts: never, as
/// Windows grants its owner access to a folder made under the
/// profile.
#[cfg(windows)]
fn shared(_: &fs::Metadata) -> Option<&'static str> {
    None
}

/// The checkout's `name` executable as Cargo builds it, with the
/// cargo `features` given and the executables `beside` it, else the
/// one `variable` names.
async fn dev_binary(
    name: &str,
    variable: &str,
    features: &[&str],
    beside: &[&str],
) -> Result<PathBuf> {
    if let Some(path) = nonempty(variable) {
        return Ok(path.into());
    }
    let root = repo();
    anyhow::ensure!(
        root.join("Cargo.toml").is_file(),
        "hamlet dev needs a source checkout or {variable}."
    );
    eprintln!("hamlet: building {name}");
    let mut command = tokio::process::Command::new("cargo");
    command
        .current_dir(&root)
        .args([
            "build",
            "--bin",
            name,
            "--message-format=json-render-diagnostics",
        ])
        .args(features.iter().flat_map(|f| ["--features", f]))
        .args(beside.iter().flat_map(|b| ["--bin", b]))
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    // `cargo run` set these for this process. Build scripts such as
    // ring's track them, so inheriting them rebuilds ring, rustls and
    // reqwest on every `hamlet dev` under `cargo run`.
    for (variable, _) in env::vars_os() {
        let leaked = variable.to_str().is_some_and(|variable| {
            variable.starts_with("CARGO_PKG_")
                || variable.starts_with("CARGO_BIN_")
                || matches!(
                    variable,
                    "CARGO_MANIFEST_DIR"
                        | "CARGO_MANIFEST_PATH"
                        | "CARGO_CRATE_NAME"
                        | "CARGO_PRIMARY_PACKAGE"
                )
        });
        if leaked {
            command.env_remove(variable);
        }
    }
    // Not `output`, which pipes stderr too and hides the progress.
    let output = command
        .spawn()
        .with_context(|| {
            format!("Cannot build {name}; install Rust and Cargo")
        })?
        .wait_with_output()
        .await?;
    anyhow::ensure!(
        output.status.success(),
        "The {name} build failed; no server was started."
    );
    for line in output.stdout.split(|b| *b == b'\n') {
        if let Ok(value) =
            serde_json::from_slice::<serde_json::Value>(line)
            && value["reason"] == "compiler-artifact"
            && value["target"]["name"] == name
            && let Some(path) = value["executable"].as_str()
        {
            return Ok(path.into());
        }
    }
    bail!("Cargo did not report the built {name} executable.")
}

async fn wait_child(child: &mut Child) -> Result<()> {
    timeout(Duration::from_secs(30), child.wait())
        .await
        .context(
            "Child is still stopping after 30 seconds; it was not \
             killed",
        )??;
    Ok(())
}

/// The address of the dev server `server` once it answers there.
async fn ready(
    server: &mut Child,
    home: &Path,
) -> Result<ServerAddress> {
    loop {
        if let Some(status) = server.try_wait()? {
            bail!(
                "The server exited before becoming ready ({status})."
            );
        }
        if let Ok(Some(record)) = running(home)
            && Some(record.pid) == server.id()
        {
            let address = record.address(home)?;
            if is_answering(&address).await {
                return Ok(address);
            }
        }
        sleep(Duration::from_millis(50)).await;
    }
}

/// Forgets the dev window once it closed, saying the server still
/// serves.
fn window_closed(
    window: &mut Option<Child>,
    home: &Path,
    address: &ServerAddress,
) -> Result<()> {
    if let Some(child) = window
        && child.try_wait()?.is_some()
    {
        *window = None;
        eprintln!(
            "hamlet: window closed; still serving {} at {}; Ctrl-C \
             stops",
            home.display(),
            address.url
        );
    }
    Ok(())
}

/// What `hamlet dev` builds the window with.
#[derive(Clone, Copy, Default, Debug)]
pub struct Built {
    /// The window reloads saved shaders and tuning files.
    pub hot: bool,
    /// The window has Web panels, and the web engine's helper is
    /// built beside it.
    pub web: bool,
    /// The window dictates into the composer.
    pub dictation: bool,
}

/// Serves a scratch home from the checkout's server and opens the
/// checkout's window on it, built as `built` says.
pub async fn develop(
    port: u16,
    faux: Option<&str>,
    chosen: Option<&str>,
    built: Built,
) -> Result<i32> {
    let Built {
        hot,
        web,
        dictation,
    } = built;
    let home = dev_home(chosen)?;
    let server =
        dev_binary("hamlet_server", "HAMLET_SERVER_BIN", &[], &[])
            .await?;
    let mut features = Vec::new();
    if hot {
        features.push("hamlet_app/hot-reload");
    }
    if web {
        features.push("hamlet_web/web");
    }
    if dictation {
        features.push("hamlet_app/dictation");
    }
    let mut beside = vec!["hamlet_tray"];
    if web {
        beside.push("hamlet_web_helper");
    }
    let app =
        dev_binary("hamlet_app", "HAMLET_APP", &features, &beside)
            .await?;
    // A window chosen by HAMLET_APP may have no tray beside it.
    let tray =
        nonempty("HAMLET_TRAY").map(PathBuf::from).or_else(|| {
            Some(app.with_file_name(format!(
                "hamlet_tray{}",
                env::consts::EXE_SUFFIX
            )))
            .filter(|tray| is_executable(tray))
        });
    let mut stops = Stops::new()?;
    let mut command = server_command(&server, &home, port, faux);
    // The server is kept from the terminal's Ctrl-C, and this
    // process asks it to stop.
    #[cfg(unix)]
    session(&mut command);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(
        &mut command,
        CREATE_NEW_PROCESS_GROUP,
    );
    command.stdin(Stdio::null());
    let mut server =
        tokio::process::Command::from(command).spawn()?;
    let started = server
        .id()
        .map_or_else(|| "?".to_string(), |pid| pid.to_string());
    eprintln!(
        "hamlet: started the server (pid {started}) on {}; waiting \
         up to 15 s for it to answer",
        home.display()
    );
    let mut window = None;
    let result = async {
        let ready = ready(&mut server, &home);
        let ready = timeout(Duration::from_secs(15), ready);
        let address = tokio::select! {
            ready = ready => ready.with_context(|| {
                format!(
                    "The server (pid {started}) did not become ready \
                     within 15 seconds; its home is {}",
                    home.display()
                )
            })??,
            () = stops.next() => return Ok(0),
        };
        eprintln!(
            "hamlet: the server answers at {}; opening the window",
            address.url
        );
        let mut command = window_command(&app, &address);
        command.env(
            "HAMLET_VIEW",
            std::path::absolute(home.join("window"))?,
        );
        // Bevy watches the files under CARGO_MANIFEST_DIR, which must
        // be the checkout for it to see the saved shaders and tuning.
        if hot {
            command.env("CARGO_MANIFEST_DIR", repo());
        }
        session(&mut command);
        let child = tokio::process::Command::from(command)
            .spawn()
            .with_context(|| {
                format!("Cannot open {}", app.display())
            })?;
        window = Some(child);
        if let Some(tray) = &tray {
            // Its windows are this command's, on the same view, and
            // close with the server as this command's does.
            let mut command = tray::command(tray, &home);
            command
                .arg("--close-windows")
                .env("HAMLET_APP", &app)
                .env("HAMLET_VIEW", home.join("window"));
            // The windows it opens inherit this, as the first one
            // does.
            if hot {
                command.env("CARGO_MANIFEST_DIR", repo());
            }
            if let Err(error) = command.spawn() {
                eprintln!("hamlet: serving without a tray: {error}");
            }
        }
        loop {
            tokio::select! {
                () = stops.next() => return Ok(0),
                status = server.wait() => {
                    return Ok(exit_code(status?));
                }
                _ = sleep(Duration::from_millis(50)) => {
                    window_closed(&mut window, &home, &address)?;
                }
            }
        }
    }
    .await;
    #[cfg(unix)]
    for pid in [window.as_ref().and_then(Child::id), server.id()]
        .into_iter()
        .flatten()
    {
        signal(pid, Signal::TERM)?;
    }
    #[cfg(windows)]
    {
        // The window has no console to take an event on.
        if let Some(child) = &mut window {
            end(child)?;
        }
        if let Some(pid) = server.id() {
            kernel32::interrupt(pid)?;
        }
    }
    let closing = async {
        let window_closed = async {
            if let Some(child) = &mut window {
                wait_child(child).await?;
            }
            Ok::<_, anyhow::Error>(())
        };
        tokio::try_join!(window_closed, wait_child(&mut server))?;
        Ok::<_, anyhow::Error>(())
    };
    tokio::select! {
        closed = closing => closed?,
        () = stops.next() => {
            if let Some(child) = &mut window {
                end(child)?;
                child.wait().await?;
            }
            end(&mut server)?;
            server.wait().await?;
            return Ok(130);
        }
    }
    result
}

/// Kills `child`, unless it has been waited for.
fn end(child: &mut Child) -> io::Result<()> {
    if child.id().is_some() {
        child.start_kill()
    } else {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_is_this_build_only_by_its_version_and_its_state() {
        let ours = hamlet_update::current();
        let newer = Version::new(ours.major + 1, 0, 0);
        let ours = ours.to_string();
        assert_eq!(
            Build::of(Some(&ours), Greeting::Read),
            Build::Same
        );
        for (version, greeting) in [
            (None, Greeting::Read),
            (Some("not a version"), Greeting::Read),
            (Some("0.0.0"), Greeting::Read),
            (Some(ours.as_str()), Greeting::Unread),
        ] {
            assert_eq!(
                Build::of(version, greeting),
                Build::Older,
                "{version:?} {greeting:?}"
            );
        }
        assert_eq!(
            Build::of(Some(&newer.to_string()), Greeting::Unread),
            Build::Newer(newer)
        );
    }
}
