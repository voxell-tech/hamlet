//! What a packaged Hamlet runs when it is opened from a menu, the
//! Finder or a shortcut: the home's server, started unless it serves,
//! then the window on it. Opened that way it has no terminal, so a
//! failure is shown in a dialog too. Given `--update <file>`, it
//! first waits for the process `--after <pid>` names, stops the
//! server and puts that update in place, then on Unix hands on to the
//! launcher the update put at its path (docs/releases.md#updates).

use std::ffi::OsString;
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
#[cfg(unix)]
use std::process::Command;

use anyhow::{Context, Result};
use hamlet_update::{Applied, Install};
use rfd::{MessageButtons, MessageDialog, MessageLevel};
use tokio::runtime::Runtime;

use crate::process::{self, NotReady};

/// The longest text a dialog shows; the rest stays in the log.
const LONGEST: usize = 1500;

/// Opens Hamlet, and gives the process's exit code.
pub fn run() -> i32 {
    let mut args = std::env::args_os().skip(1);
    let Ok(update) = Update::parse(&mut args) else {
        eprintln!(
            "usage: hamlet_launch [--update <file> [--after <pid>]]"
        );
        return 2;
    };
    let opened = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(anyhow::Error::from)
        .and_then(|runtime| {
            let updating = update.is_some();
            if let Some(update) = update {
                // Linux names a program replaced while it runs
                // "... (deleted)", so its path is noted first.
                #[cfg(unix)]
                let launcher = std::env::current_exe().ok();
                match self::update(&runtime, &update) {
                    Ok(Applied::Handed) => return Ok(()),
                    Ok(Applied::Installed) => {
                        #[cfg(unix)]
                        if let Some(launcher) = launcher {
                            use std::os::unix::process::CommandExt;
                            let error =
                                updated_launcher(&launcher).exec();
                            eprintln!(
                                "Error: cannot run {}: {error}",
                                launcher.display()
                            );
                        }
                    }
                    // The copy that is there opens all the same.
                    Err(error) => {
                        eprintln!("Error: {error:#}");
                        show("Hamlet could not update", &error);
                    }
                }
            }
            open(runtime, updating)
        });
    match opened {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("Error: {error:#}");
            show("Hamlet could not start", &error);
            1
        }
    }
}

/// The update `--update` hands over.
struct Update {
    file: PathBuf,
    /// The window that handed it over, which holds Hamlet's programs
    /// open until it is gone.
    after: Option<u32>,
}

impl Update {
    /// The update `args` ask for, none when they are empty.
    fn parse(
        args: &mut impl Iterator<Item = OsString>,
    ) -> Result<Option<Self>, ()> {
        let Some(flag) = args.next() else {
            return Ok(None);
        };
        if flag != "--update" {
            return Err(());
        }
        let file = PathBuf::from(args.next().ok_or(())?);
        let after = match args.next() {
            None => None,
            Some(flag) if flag == "--after" => Some(
                args.next()
                    .and_then(|pid| pid.to_str()?.parse().ok())
                    .ok_or(())?,
            ),
            Some(_) => return Err(()),
        };
        match args.next() {
            None => Ok(Some(Self { file, after })),
            Some(_) => Err(()),
        }
    }
}

/// Waits for the window that handed the update over, stops the home's
/// server, which holds Hamlet's programs open, and puts the update in
/// place.
fn update(runtime: &Runtime, update: &Update) -> Result<Applied> {
    if let Some(pid) = update.after {
        runtime.block_on(process::wait_ended(pid)).context(
            "Hamlet's window did not close, so the update was not \
             installed",
        )?;
    }
    runtime.block_on(process::stop_home())?;
    hamlet_update::apply(&update.file, &Install::here())
}

#[cfg(unix)]
fn updated_launcher(launcher: &Path) -> Command {
    let mut command = Command::new(launcher);
    // The update stopped the server the old window was open on.
    command
        .env_remove("HAMLET_SERVER")
        .env_remove("HAMLET_TOKEN");
    command
}

/// Starts the home's server unless it serves, and opens the window on
/// it; after an update, on the home's whatever `HAMLET_SERVER` names,
/// as the update stopped the home's server and the one named is the
/// one the old window was open on.
fn open(runtime: Runtime, updated: bool) -> Result<()> {
    let address = runtime.block_on(async {
        if updated {
            process::ensure_local().await
        } else {
            process::ensure().await
        }
    });
    runtime.shutdown_background();
    let address = address?;
    // On Unix the window takes this process's place, so the Dock and
    // the desktop's launcher see the app they opened become the
    // window.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let mut window = process::window_for(&address)?;
        Err(anyhow::Error::from(window.exec())
            .context("Cannot open the window"))
    }
    #[cfg(windows)]
    process::open_detached(&address)
}

/// Tells the chief what went wrong, in the system's own dialog.
pub fn show(title: &str, error: &anyhow::Error) {
    let text = match error.downcast_ref::<NotReady>() {
        Some(NotReady {
            reason: Some(reason),
            log,
            ..
        }) => format!(
            "{reason}\n\nWhat the server wrote is in {}.",
            log.display()
        ),
        _ => format!("{error:#}"),
    };
    let text = match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    };
    MessageDialog::new()
        .set_level(MessageLevel::Error)
        .set_title(title)
        .set_description(text)
        .set_buttons(MessageButtons::Ok)
        .show();
}

#[cfg(all(test, unix))]
mod tests {
    use std::ffi::OsStr;

    use super::*;

    #[test]
    fn the_updated_launcher_is_not_given_the_stopped_server() {
        let command = updated_launcher(Path::new("hamlet_launch"));
        let removed = command
            .get_envs()
            .filter(|(_, value)| value.is_none())
            .map(|(name, _)| name)
            .collect::<Vec<_>>();
        assert!(removed.contains(&OsStr::new("HAMLET_SERVER")));
        assert!(removed.contains(&OsStr::new("HAMLET_TOKEN")));
        assert_eq!(command.get_args().count(), 0);
    }
}
