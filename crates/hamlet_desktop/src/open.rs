//! The files a link may lead to, and the programs of the system
//! that show one.

use std::path::{Path, PathBuf};
use std::process::Command;

/// The endings of the files the system runs when it is asked to open
/// them, in small letters.
const RUNS: [&str; 34] = [
    "action", "app", "appimage", "bat", "cmd", "com", "command",
    "desktop", "dmg", "exe", "fileloc", "hta", "inetloc", "jar",
    "lnk", "mpkg", "msi", "pif", "pkg", "ps1", "reg", "run", "scpt",
    "scr", "sh", "terminal", "tool", "url", "vbs", "webloc",
    "workflow", "wsf", "wsh", "zsh",
];

/// The endings Windows runs as well, which other systems open in an
/// editor.
const RUNS_ON_WINDOWS: [&str; 13] = [
    "application",
    "appref-ms",
    "chm",
    "cpl",
    "js",
    "jse",
    "msc",
    "msp",
    "py",
    "pyw",
    "scf",
    "settingcontent-ms",
    "vbe",
];

/// The way a file is shown.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Way {
    /// By the program the system keeps for its kind.
    Open,
    /// In its folder, unopened.
    Reveal,
}

/// Whether the system was asked to show or open something.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Launch {
    /// A program of the system was started for it.
    Started,
    /// It was not where it may be shown, or no program started.
    Failed,
}

/// `written` with a leading `~` as the chief's own folder.
fn expand(written: &str) -> PathBuf {
    match (written.strip_prefix("~/"), std::env::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(written),
    }
}

/// The file or folder `written` names, with every link on the way to
/// it followed: itself, or the first of it under `roots`. Nothing if
/// it is not there or lies outside every one of `roots`, which have
/// their own links followed already.
pub fn locate(written: &str, roots: &[PathBuf]) -> Option<PathBuf> {
    let written = expand(written);
    let tries = if written.is_absolute() {
        vec![written]
    } else {
        roots.iter().map(|root| root.join(&written)).collect()
    };
    tries
        .into_iter()
        .filter_map(|path| path.canonicalize().ok())
        .find(|path| roots.iter().any(|root| path.starts_with(root)))
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|file| {
        file.is_file() && file.permissions().mode() & 0o111 != 0
    })
}

#[cfg(not(unix))]
fn is_executable(_: &Path) -> bool {
    false
}

/// The way `path` is shown: a file the system would run is only
/// revealed.
fn way(path: &Path) -> Way {
    let listed = path
        .extension()
        .and_then(|ending| ending.to_str())
        .is_some_and(|ending| {
            let ending = ending.to_ascii_lowercase();
            RUNS.contains(&ending.as_str())
                || cfg!(windows)
                    && RUNS_ON_WINDOWS.contains(&ending.as_str())
        });
    if listed || is_executable(path) {
        Way::Reveal
    } else {
        Way::Open
    }
}

/// The program that shows `path`, which is given the path as one
/// argument and no shell reads.
fn program(path: &Path, way: Way) -> Command {
    if cfg!(target_os = "macos") {
        let mut open = Command::new("open");
        if way == Way::Reveal {
            open.arg("-R");
        }
        open.arg(path);
        open
    } else if cfg!(target_os = "windows") {
        let mut open = Command::new("explorer");
        explorer_args(&mut open, path, way);
        open
    } else {
        let mut open = Command::new("xdg-open");
        match (way, path.parent()) {
            (Way::Reveal, Some(folder)) => open.arg(folder),
            _ => open.arg(path),
        };
        open
    }
}

/// Gives the explorer `path`, quoted by hand: it splits what it is
/// given at commas, and does not read `/select` inside quotes.
#[cfg(windows)]
fn explorer_args(open: &mut Command, path: &Path, way: Way) {
    use std::os::windows::process::CommandExt;

    // The explorer does not read the long form of a path, a share's
    // included.
    let path = path.to_string_lossy();
    let path = match path.strip_prefix(r"\\?\UNC\") {
        Some(share) => format!(r"\\{share}"),
        None => {
            path.strip_prefix(r"\\?\").unwrap_or(&path).to_owned()
        }
    };
    match way {
        Way::Open => open.raw_arg(format!("\"{path}\"")),
        Way::Reveal => open.raw_arg(format!("/select,\"{path}\"")),
    };
}

#[cfg(not(windows))]
fn explorer_args(_: &mut Command, _: &Path, _: Way) {}

/// Shows the file `path` if it is still under `roots`.
pub fn show(path: &Path, roots: &[PathBuf]) -> Launch {
    let Some(path) =
        path.to_str().and_then(|path| locate(path, roots))
    else {
        return Launch::Failed;
    };
    started(&mut program(&path, way(&path)))
}

/// Shows the file `path` if it is still there, with no link leading
/// out of its folder.
pub fn show_file(path: &Path) -> Launch {
    match path.parent().and_then(|folder| folder.canonicalize().ok())
    {
        Some(folder) => show(path, &[folder]),
        None => Launch::Failed,
    }
}

/// Opens `address` in the chief's browser or mail program.
pub fn browse(address: &str) -> Launch {
    let mut open = if cfg!(target_os = "macos") {
        Command::new("open")
    } else if cfg!(target_os = "windows") {
        let mut open = Command::new("rundll32");
        open.arg("url.dll,FileProtocolHandler");
        open
    } else {
        Command::new("xdg-open")
    };
    started(open.arg(address))
}

fn started(command: &mut Command) -> Launch {
    match command.spawn() {
        Ok(_) => Launch::Started,
        Err(_) => Launch::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_path_is_found_only_inside_its_roots() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let all = hamlet_testing::Scratch::new("desktop-open");
        let (project, house) =
            (all.join("project"), all.join("house"));
        std::fs::create_dir_all(project.join("src")).unwrap();
        std::fs::create_dir_all(&house).unwrap();
        std::fs::write(project.join("src/main.rs"), "").unwrap();
        std::fs::write(house.join("NOTES.md"), "").unwrap();
        std::fs::write(all.join("secret.txt"), "").unwrap();
        symlink(all.join("secret.txt"), project.join("door.txt"))
            .unwrap();
        let roots = [project.clone(), house.clone()];
        let found = |written: &str| locate(written, &roots);

        assert_eq!(
            found("src/main.rs"),
            Some(project.join("src/main.rs"))
        );
        assert_eq!(found("NOTES.md"), Some(house.join("NOTES.md")));
        assert_eq!(found("src/../src"), Some(project.join("src")));
        assert_eq!(found("src/lib.rs"), None);
        assert_eq!(found("../secret.txt"), None);
        assert_eq!(found("src/../../secret.txt"), None);
        assert_eq!(found("door.txt"), None);
        let outside = all.join("secret.txt");
        assert_eq!(found(outside.to_str().unwrap()), None);
        assert_eq!(show(&outside, &roots), Launch::Failed);

        let run = project.join("run");
        std::fs::write(&run, "").unwrap();
        assert_eq!(way(&run), Way::Open);
        std::fs::set_permissions(
            &run,
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        assert_eq!(way(&run), Way::Reveal);
        assert_eq!(way(&project.join("Tool.APP")), Way::Reveal);
        assert_eq!(way(&project.join("src")), Way::Open);
    }
}
