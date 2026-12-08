//! Where the web engine, CEF, is on this machine. The window and its
//! helper both read this file, so they agree on it.
//!
//! A release ships CEF: on Windows beside the window, on macOS in the
//! app's `Frameworks` folder, where the window and its helper apps
//! both find it. Only a build run from source fetches it.

use std::path::PathBuf;

/// The version of CEF the window is built for, as CEF's own builds
/// name it, such as `154.0.34`.
pub fn version() -> String {
    let full = String::from_utf8_lossy(cef::sys::CEF_VERSION);
    full.split(['+', '\0'])
        .next()
        .unwrap_or_default()
        .to_owned()
}

/// The folder CEF of this [`version`] is fetched into, under the
/// user's caches.
pub fn fetched() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library/Caches/Hamlet/cef")
            .join(version()),
    )
}

/// The folder of CEF's framework as fetched, by the machine's kind.
pub fn fetched_framework() -> Option<PathBuf> {
    let kind = format!("cef_macos_{}", std::env::consts::ARCH);
    Some(fetched()?.join(kind))
}

/// The CEF a release ships with the window: on Windows the window's
/// own folder, once `libcef.dll` is in it, on macOS the framework in
/// the app's `Frameworks` folder, found from the window in
/// `Contents/MacOS` or from a helper in `Frameworks/<name>.app`.
#[cfg(windows)]
pub fn bundled() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let folder = exe.parent()?;
    folder
        .join("libcef.dll")
        .exists()
        .then(|| folder.to_path_buf())
}

#[cfg(not(windows))]
pub fn bundled() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // The window sits in `<app>/Contents/MacOS`, so `Frameworks` is
    // beside `MacOS`. A helper sits in `Frameworks/<name>.app/
    // Contents/MacOS`, so `Frameworks` is four folders up.
    let from_window = exe
        .ancestors()
        .nth(2)
        .map(|contents| contents.join("Frameworks"));
    let from_helper = exe.ancestors().nth(4).map(PathBuf::from);
    from_window
        .into_iter()
        .chain(from_helper)
        .map(|frameworks| {
            frameworks.join("Chromium Embedded Framework.framework")
        })
        .find(|framework| {
            framework.join("Chromium Embedded Framework").exists()
        })
}

/// Where CEF is: where `CEF_FRAMEWORK_DIR` or `CEF_PATH` says, else
/// the one a release ships, else where it was fetched, once it has
/// been.
pub fn located() -> Option<PathBuf> {
    std::env::var_os("CEF_FRAMEWORK_DIR")
        .or_else(|| std::env::var_os("CEF_PATH"))
        .map(PathBuf::from)
        .or_else(bundled)
        .or_else(|| {
            fetched_framework().filter(|framework| {
                framework
                    .join("Chromium Embedded Framework.framework")
                    .exists()
            })
        })
}
