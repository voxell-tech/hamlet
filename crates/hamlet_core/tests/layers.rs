//! The window's parts reach the Hamlet crates under them only through
//! `hamlet_core`, as a plugin does. A part may use another part.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use toml::Table;

/// The crate that starts the window, which may use any crate.
const START: &str = "hamlet_app";

/// The Hamlet crates a part may use besides core and the parts, each
/// a helper of that part alone.
const OWN_HELPERS: &[(&str, &str)] = &[
    ("hamlet_realm", "hamlet_vfx"),
    ("hamlet_window", "hamlet_update"),
    ("hamlet_hub", "hamlet_update"),
    ("hamlet_hub", "hamlet_dictation"),
];

/// The Hamlet crates a manifest's `section` names.
fn hamlet_crates(manifest: &Table, section: &str) -> Vec<String> {
    manifest
        .get(section)
        .and_then(|deps| deps.as_table())
        .map(|deps| {
            deps.keys()
                .filter(|name| name.starts_with("hamlet_"))
                .cloned()
                .collect()
        })
        .unwrap_or_default()
}

#[test]
fn a_part_uses_only_core_and_other_parts() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    // Each crate's Hamlet dependencies and dev-dependencies.
    let mut uses = BTreeMap::new();
    for folder in fs::read_dir(crates).unwrap() {
        let file = folder.unwrap().path().join("Cargo.toml");
        let Ok(text) = fs::read_to_string(&file) else {
            continue;
        };
        let manifest = text.parse::<Table>().unwrap();
        let name = manifest["package"]["name"].as_str().unwrap();
        let used = hamlet_crates(&manifest, "dependencies");
        let tests = hamlet_crates(&manifest, "dev-dependencies");
        uses.insert(name.to_owned(), (used, tests));
    }
    // A part is a crate built on core, other than the start.
    let parts: Vec<&String> = uses
        .iter()
        .filter(|(name, (used, _))| {
            *name != START
                && used.iter().any(|used| used == "hamlet_core")
        })
        .map(|(name, _)| name)
        .collect();
    let mut wrong = Vec::new();
    for &name in &parts {
        let (used, tests) = &uses[name];
        for used in used.iter().chain(tests) {
            let allowed = used == "hamlet_core"
                || parts.contains(&used)
                || OWN_HELPERS
                    .contains(&(name.as_str(), used.as_str()));
            if !allowed {
                wrong.push(format!("{name} uses {used}"));
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "a part reaches the crates under it through hamlet_core: {}",
        wrong.join(", "),
    );
}
