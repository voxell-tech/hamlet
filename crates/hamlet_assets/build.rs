//! Lists the files of `assets/skins/`, so that a new skin needs only
//! its file.

use std::fmt::Write;
use std::path::Path;

fn main() -> std::io::Result<()> {
    let folder = Path::new("../../assets/skins");
    println!("cargo::rerun-if-changed={}", folder.display());
    let mut names = std::fs::read_dir(folder)?
        .map(|entry| Ok(entry?.file_name()))
        .collect::<std::io::Result<Vec<_>>>()?;
    names.sort();
    let mut list = String::from("&[\n");
    for name in names {
        let name = name.to_string_lossy();
        if name.ends_with(".toml") {
            let _ = writeln!(list, "file!(\"skins/{name}\"),");
        }
    }
    list.push(']');
    let out = std::env::var_os("OUT_DIR").unwrap_or_default();
    std::fs::write(Path::new(&out).join("skins.rs"), list)
}
