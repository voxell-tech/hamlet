//! The tray beside the realm's server: `hamlet_tray` started for it,
//! and the lock it holds while it shows the realm.

use std::fs::{File, OpenOptions, TryLockError};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use anyhow::Result;
use tokio::time::{Instant, sleep};

use crate::process;

/// The file in the realm's folder a tray holds locked while it runs.
const LOCK: &str = "tray.lock";

/// The tray lock of the realm in `home`, held, or `None` while
/// another tray holds it.
pub fn hold(home: &Path) -> Result<Option<File>> {
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(home.join(LOCK))?;
    match file.try_lock() {
        Ok(()) => Ok(Some(file)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

fn is_held(home: &Path) -> bool {
    // A realm no tray has shown has no lock file.
    let Ok(file) = File::open(home.join(LOCK)) else {
        return false;
    };
    matches!(file.try_lock(), Err(TryLockError::WouldBlock))
}

/// `tray` started for the realm in `home`, in its own session.
pub(crate) fn command(tray: &Path, home: &Path) -> Command {
    let mut command = Command::new(tray);
    command
        .env("HAMLET_HOME", home)
        .env_remove("HAMLET_SERVER")
        .env_remove("HAMLET_TOKEN")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    process::session(&mut command);
    command
}

/// Starts the tray of the realm in `home`, which leaves at once when
/// another already shows it. A copy with no `hamlet_tray` shows none:
/// the server serves the same without it.
pub(crate) fn open(home: &Path) {
    if let Ok(tray) =
        process::find_binary("hamlet_tray", "HAMLET_TRAY")
    {
        let _ = command(&tray, home).spawn();
    }
}

/// Waits, five seconds at most, for the tray of the realm in `home`
/// to leave, as it does once the server is gone: Windows replaces no
/// program that runs.
pub(crate) async fn gone(home: &Path) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while is_held(home) && Instant::now() < deadline {
        sleep(Duration::from_millis(100)).await;
    }
}
