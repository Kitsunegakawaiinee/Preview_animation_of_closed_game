//! Tools for `gallery_index.json`
//!
//!   cargo run -- --build-index     builds gallery_index.json from the old index files
//!   cargo run -- --check-index     verifies that every file the index points to exists
//!
//! Both can be combined: `cargo run -- --build-index --check-index`.
//! (After `cargo build --release` use the exe directly: `moe_gallery.exe --check-index`.)

use crate::data::{
    category_from_key, load_characters, read_legacy_sources, resolve_index_path, Category,
    IndexDefaults, ART_DIR, GALLERY_INDEX_PATH, SPINE_DIR, THM_DIR, TOKEN_DIR,
};
use crate::spine::SpineAtlas;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

fn json_str(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

/// "/thm/Free/a.png" -> "thm/Free/a.png";  "MT001.png" -> "token/MT001.png"
fn normalize_rel(value: &str, default_dir: &str) -> String {
    let v = value.replace('\\', "/");
    let v = v.trim_start_matches('/').to_string();
    if v.contains('/') {
        v
    } else {
        format!("{}/{}", default_dir.trim_start_matches("./"), v)
    }
}

/// Category from the thumbnail's folder name (Free / Paid / event ...), if it can be recognised.
fn category_from_thumb(value: &str, defaults: &IndexDefaults) -> Option<Category> {
    let v = value.replace('\\', "/");
    let segs: Vec<&str> = v.split('/').filter(|s| !s.is_empty()).collect();
    if segs.len() < 2 {
        return None;
    }
    let folder = segs[segs.len() - 2].to_ascii_lowercase();
    for c in [Category::Free, Category::Event, Category::Premium] {
        if defaults.dirs.get(c).to_ascii_lowercase() == folder {
            return Some(c);
        }
    }
    category_from_key(&folder)
}

/// Builds gallery_index.json next to gamedata.json. Returns a human-readable report.
pub fn build_index(base_dir: &Path) -> Result<String, String> {
    let mut log = Vec::new();
    let src = read_legacy_sources(base_dir, &mut log);
    let defaults = IndexDefaults::default();

    let mut ids: BTreeSet<u64> = BTreeSet::new();
    ids.extend(src.art.keys());
    ids.extend(src.spine.keys());
    if ids.is_empty() {
        return Err(format!(
            "No characters found in the old index files under {}.\n  Looked for spine_web/index.json and moe_art2/art_index.json.\n{}",
            base_dir.display(),
            log.join("\n")
        ));
    }

    let mut warnings: Vec<String> = Vec::new();
    let only_pictures: Vec<u64> = src
        .thumb
        .keys()
        .chain(src.token.keys())
        .filter(|id| !ids.contains(id))
        .copied()
        .collect::<BTreeSet<u64>>()
        .into_iter()
        .collect();
    if !only_pictures.is_empty() {
        warnings.push(format!(
            "ids with a thumbnail/token but no art or spine (left out): {:?}",
            only_pictures
        ));
    }

    let mut lines: Vec<String> = Vec::new();
    let (mut art_over, mut thumb_over, mut token_over, mut spine_obj, mut spine_n) = (0, 0, 0, 0, 0);
    let mut no_gamedata: Vec<u64> = Vec::new();

    for &id in &ids {
        let g = src.gamedata.get(&id);
        if g.is_none() {
            no_gamedata.push(id);
        }
        let thumb_legacy = src.thumb.get(&id);
        let category = thumb_legacy
            .and_then(|t| category_from_thumb(t, &defaults))
            .unwrap_or_else(|| Category::from_cost_type(g.and_then(|x| x.cost_type.as_deref())));

        let spine = src.spine.get(&id);
        let art = src.art.get(&id);
        let name = g
            .map(|x| x.name.clone())
            .or_else(|| spine.map(|s| s.folder.clone()))
            .or_else(|| art.cloned())
            .unwrap_or_else(|| format!("Moe #{}", id));

        let mut parts: Vec<String> = Vec::new();
        parts.push(format!("\"name\": {}", json_str(&name)));
        parts.push(format!("\"category\": {}", json_str(crate::data::category_key(category))));
        if let Some(t) = g.and_then(|x| x.tier) {
            parts.push(format!("\"tier\": {}", t));
        }
        if let Some(r) = g.and_then(|x| x.rarity) {
            parts.push(format!("\"rarity\": {}", r));
        }

        if let Some(a) = art {
            if *a != defaults.expand(&defaults.art, id, category) {
                parts.push(format!("\"art\": {}", json_str(a)));
                art_over += 1;
            }
        }
        if let Some(t) = thumb_legacy {
            let norm = normalize_rel(t, THM_DIR);
            if norm != defaults.expand(&defaults.thumb, id, category) {
                parts.push(format!("\"thumb\": {}", json_str(&norm)));
                thumb_over += 1;
            }
        }
        if let Some(t) = src.token.get(&id) {
            let norm = normalize_rel(t, TOKEN_DIR);
            if norm != defaults.expand(&defaults.token, id, category) {
                parts.push(format!("\"token\": {}", json_str(&norm)));
                token_over += 1;
            }
        }
        if let Some(s) = spine {
            spine_n += 1;
            let folder_default = defaults.expand(&defaults.spine_folder, id, category);
            if s.folder == folder_default && s.skeleton == defaults.spine_skeleton {
                parts.push(format!("\"spine\": {}", json_str(&s.atlas)));
            } else {
                spine_obj += 1;
                parts.push(format!(
                    "\"spine\": {{ \"folder\": {}, \"atlas\": {}, \"skeleton\": {} }}",
                    json_str(&s.folder),
                    json_str(&s.atlas),
                    json_str(&s.skeleton)
                ));
            }
        }
        lines.push(format!("    \"{}\": {{ {} }}", id, parts.join(", ")));
    }

    let mut out = String::new();
    out.push_str("{\n  \"version\": 1,\n  \"defaults\": {\n");
    out.push_str(&format!("    \"art\": {},\n", json_str(&defaults.art)));
    out.push_str(&format!("    \"thumb\": {},\n", json_str(&defaults.thumb)));
    out.push_str(&format!("    \"token\": {},\n", json_str(&defaults.token)));
    out.push_str(&format!("    \"spine_folder\": {},\n", json_str(&defaults.spine_folder)));
    out.push_str(&format!("    \"spine_skeleton\": {},\n", json_str(&defaults.spine_skeleton)));
    out.push_str(&format!(
        "    \"category_dirs\": {{ \"free\": {}, \"event\": {}, \"premium\": {} }}\n",
        json_str(&defaults.dirs.free),
        json_str(&defaults.dirs.event),
        json_str(&defaults.dirs.premium)
    ));
    out.push_str("  },\n  \"characters\": {\n");
    out.push_str(&lines.join(",\n"));
    out.push_str("\n  }\n}\n");

    // sanity: the text must parse back
    serde_json::from_str::<serde_json::Value>(&out).map_err(|e| format!("internal error, generated JSON is invalid: {}", e))?;

    // write atomically (temp file + rename) and keep one backup
    let target = base_dir.join(GALLERY_INDEX_PATH);
    let tmp = base_dir.join("gallery_index.json.tmp");
    let had_old = target.is_file();
    if had_old {
        let _ = fs::copy(&target, base_dir.join("gallery_index.json.bak"));
    }
    fs::write(&tmp, out.as_bytes()).map_err(|e| format!("cannot write {}: {}", tmp.display(), e))?;
    fs::rename(&tmp, &target).map_err(|e| format!("cannot replace {}: {}", target.display(), e))?;

    if !no_gamedata.is_empty() {
        warnings.push(format!(
            "no entry in gamedata.json for ids {:?} (name falls back to the folder name - edit \"name\" in gallery_index.json)",
            no_gamedata
        ));
    }

    let mut report = String::new();
    report.push_str(&format!("Wrote {}\n", target.display()));
    if had_old {
        report.push_str("  (the previous file was kept as gallery_index.json.bak)\n");
    }
    report.push_str(&format!(
        "  {} characters, {} with Spine.\n  Listed explicitly (everything else follows the defaults): {} art folder(s), {} thumbnail(s), {} token(s), {} spine entries with a non-default folder/skeleton.\n",
        ids.len(), spine_n, art_over, thumb_over, token_over, spine_obj
    ));
    for w in warnings {
        report.push_str(&format!("  WARNING: {}\n", w));
    }
    report.push_str("Next: run with --check-index to verify that every file exists.\n");
    Ok(report)
}

fn push_limited(out: &mut String, title: &str, items: &[String]) {
    if items.is_empty() {
        return;
    }
    out.push_str(&format!("\n{} ({}):\n", title, items.len()));
    for it in items.iter().take(40) {
        out.push_str(&format!("  - {}\n", it));
    }
    if items.len() > 40 {
        out.push_str(&format!("  ... and {} more\n", items.len() - 40));
    }
}

/// Verifies every file referenced by the index. Returns (report, no_problems).
pub fn check_index(base_dir: &Path) -> (String, bool) {
    let (entries, log) = load_characters(base_dir);
    let short = |p: &Path| p.strip_prefix(base_dir).unwrap_or(p).display().to_string().replace('\\', "/");

    let mut problems: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = Vec::new();

    for e in &entries {
        let who = format!("[{}] {}", e.id, e.name);

        match e.thumb_file {
            Some(ref v) => {
                let p = resolve_index_path(base_dir, THM_DIR, v);
                if !p.is_file() {
                    problems.push(format!("{}: thumbnail missing: {}", who, short(&p)));
                }
            }
            None => problems.push(format!("{}: no thumbnail listed", who)),
        }
        match e.token_file {
            Some(ref v) => {
                let p = resolve_index_path(base_dir, TOKEN_DIR, v);
                if !p.is_file() {
                    problems.push(format!("{}: token missing: {}", who, short(&p)));
                }
            }
            None => problems.push(format!("{}: no token listed", who)),
        }

        match e.art_folder {
            Some(ref folder) => {
                let dir = base_dir.join(ART_DIR).join(folder);
                if !dir.is_dir() {
                    problems.push(format!("{}: art folder missing: {}", who, short(&dir)));
                } else {
                    if !dir.join("info.json").is_file() {
                        warnings.push(format!("{}: {}/info.json missing (L1..L5 assumed)", who, short(&dir)));
                    }
                    for lv in &e.art_info.levels {
                        let base = dir.join(&lv.base);
                        if !base.is_file() {
                            problems.push(format!("{}: art level {} missing: {}", who, lv.level, short(&base)));
                        }
                        if let Some(ref c) = lv.click {
                            let cp = dir.join(c);
                            if !cp.is_file() {
                                warnings.push(format!("{}: click picture missing: {}", who, short(&cp)));
                            }
                        }
                    }
                }
            }
            None => warnings.push(format!("{}: no art folder (art levels will show an error box)", who)),
        }

        if let Some(ref sm) = e.spine_meta {
            let dir = base_dir.join(SPINE_DIR).join(&sm.folder);
            let atlas = dir.join(&sm.atlas);
            let skel = dir.join(&sm.skeleton);
            if !skel.is_file() {
                problems.push(format!("{}: spine skeleton missing: {}", who, short(&skel)));
            }
            match fs::read_to_string(&atlas) {
                Err(_) => problems.push(format!("{}: spine atlas missing: {}", who, short(&atlas))),
                Ok(text) => {
                    for page in SpineAtlas::parse(&text).pages {
                        let pp = dir.join(&page.name);
                        if !pp.is_file() {
                            problems.push(format!("{}: spine texture missing: {}", who, short(&pp)));
                        }
                    }
                }
            }
        }
    }

    let mut out = String::new();
    out.push_str(&format!("Checked {} characters ({}).\n", entries.len(), base_dir.display()));
    if let Some(first) = log.first() {
        out.push_str(&format!("Index: {}\n", first));
    }
    push_limited(&mut out, "PROBLEMS (the app will show an error box)", &problems);
    push_limited(&mut out, "Warnings", &warnings);
    if problems.is_empty() {
        out.push_str("\nOK: every file the index points to exists.\n");
    } else {
        out.push_str(&format!("\n{} problem(s), {} warning(s).\n", problems.len(), warnings.len()));
    }
    (out, problems.is_empty())
}
