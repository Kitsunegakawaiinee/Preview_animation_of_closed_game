//! Build script: embeds every picture / font found in `<project>/ui_assets/` into the executable.
//!
//! * Put this file next to `Cargo.toml` (NOT inside `src/`).
//! * No change to `Cargo.toml` is needed.
//! * If `ui_assets/` is missing or empty the build still succeeds (nothing is embedded).
//! * Files on disk are still preferred at run time, so you can edit sprites without rebuilding.

use std::env;
use std::fs;
use std::path::Path;

fn collect(root: &Path, dir: &Path, out: &mut Vec<(String, String)>) {
    let entries = match fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect(root, &path, out);
            continue;
        }
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .unwrap_or_default();
        if !matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "ttf" | "otf") {
            continue;
        }
        if let Ok(rel) = path.strip_prefix(root) {
            let rel = rel.to_string_lossy().replace('\\', "/");
            out.push((rel, path.to_string_lossy().to_string()));
        }
    }
}

fn main() {
    let manifest = env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR");
    let out_dir = env::var("OUT_DIR").expect("OUT_DIR");

    let root = Path::new(&manifest).join("ui_assets");
    let mut entries: Vec<(String, String)> = Vec::new();
    collect(&root, &root, &mut entries);
    entries.sort();

    let mut code = String::from("pub static EMBEDDED: &[(&str, &[u8])] = &[\n");
    for (rel, abs) in &entries {
        code.push_str(&format!("    ({:?}, include_bytes!({:?})),\n", rel, abs));
    }
    code.push_str("];\n");
    fs::write(Path::new(&out_dir).join("embedded_assets.rs"), code).expect("write embedded_assets.rs");

    println!("cargo:rerun-if-changed=ui_assets");
    println!("cargo:rerun-if-changed=build.rs");
}
