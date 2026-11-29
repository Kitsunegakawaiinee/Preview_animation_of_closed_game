//! `cargo run -- --check-index` : verifies that every file `gallery_index.json` points to exists.
//! (After a release build run the exe with the same flag.)
//! Exit code 0 = no problems, 2 = problems found, 1 = the index itself cannot be used.

use crate::audio::VoiceSet;
use crate::data::{
    load_gallery, resolve_index_path, ART_DIR, GALLERY_INDEX_PATH, SPINE_DIR, THM_DIR, TOKEN_DIR,
};
use crate::spine::SpineAtlas;
use std::fs;
use std::path::Path;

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

/// Returns (report, exit_code).
pub fn check_index(base_dir: &Path) -> (String, i32) {
    let gallery = load_gallery(base_dir);
    if let Some(err) = gallery.error {
        return (format!("ERROR: {}\n", err), 1);
    }
    let short = |p: &Path| p.strip_prefix(base_dir).unwrap_or(p).display().to_string().replace('\\', "/");

    let mut problems: Vec<String> = Vec::new();
    let mut warnings: Vec<String> = gallery.log.iter().skip(1).cloned().collect();
    let mut with_voices = 0usize;

    for e in &gallery.characters {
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

        // voices (missing voices are only a warning: sound is optional)
        if let Some(ref folder) = e.audio_folder {
            match VoiceSet::scan(base_dir, &gallery.audio, folder) {
                None => warnings.push(format!(
                    "{}: voice folder missing: {}",
                    who,
                    short(&gallery.audio.folder_path(base_dir, folder))
                )),
                Some(v) => {
                    with_voices += 1;
                    if v.bg.is_none() {
                        warnings.push(format!("{}: voice folder \"{}\" has no {} file", who, folder, gallery.audio.bg));
                    }
                    if v.click_clips(&gallery.audio.click_groups).is_empty() {
                        warnings.push(format!("{}: voice folder \"{}\" has no click voices", who, folder));
                    }
                }
            }
        }
    }

    let mut out = String::new();
    out.push_str(&format!(
        "Checked {} characters in {} ({}); {} have voices.\n",
        gallery.characters.len(),
        base_dir.display(),
        GALLERY_INDEX_PATH.trim_start_matches("./"),
        with_voices
    ));
    push_limited(&mut out, "PROBLEMS (the app will show an error box)", &problems);
    push_limited(&mut out, "Warnings", &warnings);
    if problems.is_empty() {
        out.push_str("\nOK: every picture / Spine file the index points to exists.\n");
        (out, 0)
    } else {
        out.push_str(&format!("\n{} problem(s), {} warning(s).\n", problems.len(), warnings.len()));
        (out, 2)
    }
}
