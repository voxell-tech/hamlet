//! Opening the window again as it closes, for a change that only a
//! new process takes up: the web engine starts as the window opens
//! and Bevy takes no plugin after that.

use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::{Context, Result};

static ASKED: AtomicBool = AtomicBool::new(false);

/// Requests that the window open again once it has closed.
pub fn ask() {
    ASKED.store(true, Ordering::Relaxed);
}

/// Whether the window was asked to open again.
pub fn asked() -> bool {
    ASKED.load(Ordering::Relaxed)
}

/// Starts this program again with its own arguments, folder and
/// environment, and leaves it running. Called after the window has
/// closed, so the new one reads the view folder as the old one left
/// it.
pub fn start() -> Result<()> {
    let exe = std::env::current_exe()
        .context("Cannot find the window's own program")?;
    let mut command = Command::new(&exe);
    command.args(std::env::args_os().skip(1));
    // Its own group, so it outlives a terminal the window was opened
    // from.
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(
        &mut command,
        0,
    );
    command
        .spawn()
        .with_context(|| format!("Cannot open {}", exe.display()))?;
    Ok(())
}
