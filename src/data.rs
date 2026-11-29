//! Data types and loading logic for the Moe Gallery application.
//!
//! `gallery_index.json` (project folder) is the ONLY index. Nothing else is read:
//! no gamedata.json, no spine_web/index.json, no art_index.json, no thm_index.json,
//! no token_index.json.

#![allow(dead_code)]

use crate::audio::AudioConfig;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const SPINE_DIR: &str = "./spine_web";
pub const ART_DIR: &str = "./moe_art2";
/// Thumbnails (paths come from gallery_index.json).
pub const THM_DIR: &str = "./thm";
/// Tokens (paths come from gallery_index.json).
pub const TOKEN_DIR: &str = "./token";
/// The single index file.
pub const GALLERY_INDEX_PATH: &str = "./gallery_index.json";

// ---------------------------------------------------------------------------
// Data Structs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpineMeta {
    pub id: u64,
    pub atlas: String,
    pub folder: String,
    pub skeleton: String,
    #[serde(default)]
    pub textures: Vec<String>,
}

/// Gallery tab a character is listed under.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Category {
    Free,
    Event,
    Premium,
}

/// One art level of a character: base picture + the picture shown briefly after a click.
#[derive(Debug, Clone)]
pub struct ArtLevel {
    pub level: usize,
    pub base: String,
    pub click: Option<String>,
}

/// Content of `moe_art2/<folder>/info.json`.
#[derive(Debug, Clone, Default)]
pub struct ArtInfo {
    /// Canvas size in pixels (all level pictures share it).
    pub canvas: Option<[f32; 2]>,
    pub levels: Vec<ArtLevel>,
}

impl ArtInfo {
    pub fn level(&self, level: usize) -> Option<&ArtLevel> {
        self.levels.iter().find(|l| l.level == level)
    }

    pub fn default_levels() -> Self {
        ArtInfo {
            canvas: None,
            levels: (1..=5)
                .map(|n| ArtLevel {
                    level: n,
                    base: format!("L{}.png", n),
                    click: Some(format!("L{}_c.png", n)),
                })
                .collect(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct CharacterEntry {
    pub id: u64,
    pub name: String,
    pub category: Category,
    pub spine_meta: Option<SpineMeta>,
    pub art_folder: Option<String>,
    pub animations: Vec<String>,
    /// Thumbnail path (see `resolve_index_path`)
    pub thumb_file: Option<String>,
    /// Token path (see `resolve_index_path`)
    pub token_file: Option<String>,
    pub art_info: ArtInfo,
    /// Voice folder inside the audio directory (e.g. "mo001" or "common_2"); None = no voices
    pub audio_folder: Option<String>,
}

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub enum Mode {
    Spine,
    Art,
}

/// 1 -> "I", 5 -> "V" ...
pub fn roman_numeral(n: u64) -> String {
    const TABLE: [(u64, &str); 13] = [
        (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"),
        (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
    ];
    let mut n = n;
    let mut out = String::new();
    for (value, text) in TABLE {
        while n >= value {
            out.push_str(text);
            n -= value;
        }
    }
    out
}

// ---------------------------------------------------------------------------
// info.json (per character)
// ---------------------------------------------------------------------------

fn digits_to_level(s: &str) -> Option<usize> {
    let d: String = s.chars().filter(|c| c.is_ascii_digit()).collect();
    d.parse::<usize>().ok()
}

fn value_to_level(v: &serde_json::Value) -> Option<usize> {
    match v {
        serde_json::Value::String(s) => digits_to_level(s),
        serde_json::Value::Number(n) => n.as_u64().map(|x| x as usize),
        _ => None,
    }
}

fn level_from_value(level_hint: Option<usize>, fallback: usize, v: &serde_json::Value) -> Option<ArtLevel> {
    use serde_json::Value;
    match v {
        // {"id": "L1", "base": "L1.png", "click": "L1_c.png"}
        Value::Object(obj) => {
            let level = obj.get("id").and_then(value_to_level).or(level_hint).unwrap_or(fallback);
            let base = obj
                .get("base")
                .or_else(|| obj.get("png"))
                .or_else(|| obj.get("file"))
                .and_then(|x| x.as_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| format!("L{}.png", level));
            let click = obj
                .get("click")
                .or_else(|| obj.get("c"))
                .and_then(|x| x.as_str())
                .map(|s| s.to_string());
            Some(ArtLevel { level, base, click })
        }
        // ["L1.png", "L1_c.png"]
        Value::Array(items) => {
            let base = items.get(0).and_then(|x| x.as_str())?.to_string();
            let click = items.get(1).and_then(|x| x.as_str()).map(|s| s.to_string());
            Some(ArtLevel { level: level_hint.unwrap_or(fallback), base, click })
        }
        Value::String(s) => Some(ArtLevel { level: level_hint.unwrap_or(fallback), base: s.clone(), click: None }),
        _ => None,
    }
}

/// Parses an info.json value:
/// `{"char","canvas":[w,h],"levels":[{"id":"L1","base":"L1.png","click":"L1_c.png"}, ...]}`
/// (plus a few looser variants: `level` key, object keyed by level number, `[base, click]` pairs).
pub fn parse_art_info(val: &serde_json::Value) -> ArtInfo {
    use serde_json::Value;
    let mut info = ArtInfo::default();

    if let Some(arr) = val.get("canvas").and_then(|v| v.as_array()) {
        if arr.len() >= 2 {
            if let (Some(w), Some(h)) = (arr[0].as_f64(), arr[1].as_f64()) {
                info.canvas = Some([w as f32, h as f32]);
            }
        }
    }

    match val.get("levels").or_else(|| val.get("level")) {
        Some(Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                if let Some(l) = level_from_value(None, i + 1, item) {
                    info.levels.push(l);
                }
            }
        }
        Some(Value::Object(map)) => {
            for (k, v) in map {
                let hint = digits_to_level(k);
                if let Some(l) = level_from_value(hint, info.levels.len() + 1, v) {
                    info.levels.push(l);
                }
            }
        }
        _ => {}
    }

    info.levels.sort_by_key(|l| l.level);
    info.levels.dedup_by_key(|l| l.level);
    info
}

/// Reads `moe_art2/<folder>/info.json`; falls back to L1..L5 when it is missing.
pub fn load_art_info(base_dir: &Path, folder: &str, log: &mut Vec<String>) -> ArtInfo {
    let path = base_dir.join(ART_DIR).join(folder).join("info.json");
    match fs::read_to_string(&path) {
        Ok(content) => {
            let clean = content.trim_start_matches('\u{feff}');
            match serde_json::from_str::<serde_json::Value>(clean) {
                Ok(v) => {
                    let info = parse_art_info(&v);
                    if info.levels.is_empty() {
                        log.push(format!("{}: info.json has no levels, using L1..L5", folder));
                        let mut d = ArtInfo::default_levels();
                        d.canvas = info.canvas;
                        d
                    } else {
                        info
                    }
                }
                Err(e) => {
                    log.push(format!("{}: info.json parse error: {}", folder, e));
                    ArtInfo::default_levels()
                }
            }
        }
        Err(_) => ArtInfo::default_levels(),
    }
}

/// Resolves a thumbnail / token value from gallery_index.json to a file path.
///
/// Accepted forms:
///   * `"thm/Free/boss_001_thm.png"`    relative to the project folder (what the index uses)
///   * `"/thm/Free/boss_001_thm.png"`   same, with a leading slash
///   * `"boss_001_thm.png"`             bare name, looked up inside `index_dir` (e.g. `./thm`)
pub fn resolve_index_path(base_dir: &Path, index_dir: &str, value: &str) -> PathBuf {
    let v = value.replace('\\', "/");
    if let Some(rooted) = v.strip_prefix('/') {
        return base_dir.join(rooted);
    }
    let folder = index_dir.trim_start_matches("./").trim_end_matches('/');
    if !folder.is_empty() && v.starts_with(&format!("{}/", folder)) {
        return base_dir.join(&v);
    }
    base_dir.join(index_dir).join(&v)
}

// ---------------------------------------------------------------------------
// Category helpers
// ---------------------------------------------------------------------------

/// Key used in gallery_index.json.
pub fn category_key(c: Category) -> &'static str {
    match c {
        Category::Free => "free",
        Category::Event => "event",
        Category::Premium => "premium",
    }
}

/// Accepts the gallery keys plus a few synonyms.
pub fn category_from_key(s: &str) -> Option<Category> {
    match s.trim().to_ascii_lowercase().as_str() {
        "free" | "ticket" => Some(Category::Free),
        "event" | "festival" => Some(Category::Event),
        "premium" | "paid" | "bundle" => Some(Category::Premium),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// gallery_index.json
// ---------------------------------------------------------------------------

/// Folder names used by the `{category_dir}` placeholder (the folders under `thm/`).
#[derive(Debug, Clone)]
pub struct CategoryDirs {
    pub free: String,
    pub event: String,
    pub premium: String,
}

impl CategoryDirs {
    pub fn get(&self, c: Category) -> &str {
        match c {
            Category::Free => &self.free,
            Category::Event => &self.event,
            Category::Premium => &self.premium,
        }
    }
}

/// Patterns used when a character does not list its own value.
/// Placeholders: `{id}` = 7, `{id3}` = 007, `{category}` = free/event/premium,
/// `{category_dir}` = folder name from `category_dirs`.
#[derive(Debug, Clone)]
pub struct IndexDefaults {
    pub art: String,
    pub thumb: String,
    pub token: String,
    pub spine_folder: String,
    pub spine_skeleton: String,
    /// Voice folder pattern (used only when that folder exists)
    pub audio: String,
    pub dirs: CategoryDirs,
}

impl Default for IndexDefaults {
    fn default() -> Self {
        IndexDefaults {
            art: "moetan_{id3}".to_string(),
            thumb: "thm/{category_dir}/boss_{id3}_thm.png".to_string(),
            token: "token/MT{id3}.png".to_string(),
            spine_folder: "moetan_{id3}".to_string(),
            spine_skeleton: "skeleton.json".to_string(),
            audio: "mo{id3}".to_string(),
            dirs: CategoryDirs {
                free: "Free".to_string(),
                event: "event".to_string(),
                premium: "Paid".to_string(),
            },
        }
    }
}

impl IndexDefaults {
    pub fn from_json(v: Option<&serde_json::Value>) -> Self {
        let mut d = IndexDefaults::default();
        let v = match v {
            Some(v) => v,
            None => return d,
        };
        let get = |k: &str| v.get(k).and_then(|x| x.as_str()).map(|s| s.to_string());
        if let Some(x) = get("art") { d.art = x; }
        if let Some(x) = get("thumb") { d.thumb = x; }
        if let Some(x) = get("token") { d.token = x; }
        if let Some(x) = get("spine_folder") { d.spine_folder = x; }
        if let Some(x) = get("spine_skeleton") { d.spine_skeleton = x; }
        if let Some(x) = get("audio") { d.audio = x; }
        if let Some(dirs) = v.get("category_dirs") {
            let g = |k: &str| dirs.get(k).and_then(|x| x.as_str()).map(|s| s.to_string());
            if let Some(x) = g("free") { d.dirs.free = x; }
            if let Some(x) = g("event") { d.dirs.event = x; }
            if let Some(x) = g("premium") { d.dirs.premium = x; }
        }
        d
    }

    pub fn expand(&self, template: &str, id: u64, category: Category) -> String {
        template
            .replace("{id3}", &format!("{:03}", id))
            .replace("{id}", &id.to_string())
            .replace("{category_dir}", self.dirs.get(category))
            .replace("{category}", category_key(category))
    }
}

/// Everything loaded from gallery_index.json.
pub struct Gallery {
    pub characters: Vec<CharacterEntry>,
    pub audio: AudioConfig,
    pub log: Vec<String>,
    /// Set when gallery_index.json is missing or unusable (the app shows it as an error box).
    pub error: Option<String>,
}

impl Gallery {
    fn failed(message: String) -> Gallery {
        Gallery {
            characters: Vec::new(),
            audio: AudioConfig::default(),
            log: vec![message.clone()],
            error: Some(message),
        }
    }
}

/// Reads the animation names of a Spine skeleton (for the animation buttons).
fn read_animation_names(base_dir: &Path, sm: &SpineMeta) -> Vec<String> {
    let mut animations = Vec::new();
    let skel_path = base_dir.join(SPINE_DIR).join(&sm.folder).join(&sm.skeleton);
    if let Ok(skel_str) = fs::read_to_string(&skel_path) {
        let clean = skel_str.trim_start_matches('\u{feff}');
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(clean) {
            if let Some(anims_obj) = val.get("animations").and_then(|v| v.as_object()) {
                for k in anims_obj.keys() {
                    animations.push(k.clone());
                }
            }
        }
    }
    animations.sort();
    animations
}

/// Loads `gallery_index.json` from the project folder:
/// ```json
/// { "version": 2,
///   "defaults": { "art": "moetan_{id3}", "thumb": "thm/{category_dir}/boss_{id3}_thm.png",
///                 "token": "token/MT{id3}.png", "audio": "mo{id3}", ... },
///   "audio": { "dir": "audio_asset", "bg": "vo_bg", "click_groups": ["f","l","m","s"],
///              "shared": { "common_1": [101, 102], "common_2": [] } },
///   "characters": {
///     "1":   { "name": "Wan-Wan Kobold", "category": "free", "spine": "mo1.atlas" },
///     "193": { "name": "...", "category": "premium", "art": "moetan_193_v2", "audio": "common_1" } } }
/// ```
/// Per character only `name` and `category` are needed; `art`, `thumb`, `token`, `spine` and
/// `audio` are optional overrides. `spine` is the atlas file name, or
/// `{ "atlas", "folder", "skeleton" }`. `audio` is a folder name, or `false` for none.
pub fn load_gallery(base_dir: &Path) -> Gallery {
    let path = base_dir.join(GALLERY_INDEX_PATH);
    let shown = path.components().collect::<PathBuf>();

    let content = match fs::read_to_string(&path) {
        Ok(c) => c,
        Err(_) => {
            return Gallery::failed(format!(
                "gallery_index.json not found.\nExpected at: {}\nPut the file in the project folder (next to ui_assets/).",
                shown.display()
            ))
        }
    };
    let root: serde_json::Value = match serde_json::from_str(content.trim_start_matches('\u{feff}')) {
        Ok(v) => v,
        Err(e) => {
            return Gallery::failed(format!(
                "gallery_index.json is not valid JSON.\nFile: {}\nProblem: {}",
                shown.display(),
                e
            ))
        }
    };
    let chars = match root.get("characters").and_then(|v| v.as_object()) {
        Some(c) => c,
        None => {
            return Gallery::failed(format!(
                "gallery_index.json has no \"characters\" object.\nFile: {}",
                shown.display()
            ))
        }
    };

    let mut log = Vec::new();
    let defaults = IndexDefaults::from_json(root.get("defaults"));
    let audio_cfg = AudioConfig::from_json(root.get("audio"));

    // audio.shared: { "common_1": [ids...] }  ->  id -> folder
    let mut shared: HashMap<u64, String> = HashMap::new();
    if let Some(map) = root.get("audio").and_then(|a| a.get("shared")).and_then(|s| s.as_object()) {
        for (folder, ids) in map {
            if let Some(list) = ids.as_array() {
                for v in list {
                    if let Some(id) = v.as_u64() {
                        if let Some(prev) = shared.insert(id, folder.clone()) {
                            if prev != *folder {
                                log.push(format!(
                                    "gallery_index.json: id {} is listed in audio.shared for both \"{}\" and \"{}\" (using \"{}\")",
                                    id, prev, folder, folder
                                ));
                            }
                        }
                    }
                }
            }
        }
    }

    let mut ids: Vec<(u64, &serde_json::Value)> = Vec::new();
    for (k, v) in chars {
        match k.parse::<u64>() {
            Ok(id) => ids.push((id, v)),
            Err(_) => log.push(format!("gallery_index.json: ignoring non-numeric id \"{}\"", k)),
        }
    }
    ids.sort_by_key(|(id, _)| *id);

    let mut entries = Vec::new();
    let (mut spine_count, mut audio_count) = (0usize, 0usize);
    for (id, c) in ids {
        let text = |k: &str| c.get(k).and_then(|x| x.as_str()).map(|s| s.to_string());

        let category = match text("category").and_then(|s| category_from_key(&s)) {
            Some(cat) => cat,
            None => {
                log.push(format!(
                    "gallery_index.json: character {} has no valid \"category\" (free / event / premium); using event",
                    id
                ));
                Category::Event
            }
        };

        // art folder: explicit string, `false` = none, otherwise the pattern
        let art_folder = match c.get("art") {
            Some(serde_json::Value::String(s)) => Some(s.clone()),
            Some(serde_json::Value::Bool(false)) => None,
            _ => Some(defaults.expand(&defaults.art, id, category)),
        };

        let thumb_file = Some(text("thumb").unwrap_or_else(|| defaults.expand(&defaults.thumb, id, category)));
        let token_file = Some(text("token").unwrap_or_else(|| defaults.expand(&defaults.token, id, category)));

        let spine_meta = match c.get("spine") {
            Some(serde_json::Value::String(atlas)) => Some(SpineMeta {
                id,
                atlas: atlas.clone(),
                folder: defaults.expand(&defaults.spine_folder, id, category),
                skeleton: defaults.spine_skeleton.clone(),
                textures: Vec::new(),
            }),
            Some(serde_json::Value::Object(o)) => {
                let g = |k: &str| o.get(k).and_then(|x| x.as_str()).map(|s| s.to_string());
                match g("atlas") {
                    Some(atlas) => Some(SpineMeta {
                        id,
                        atlas,
                        folder: g("folder").unwrap_or_else(|| defaults.expand(&defaults.spine_folder, id, category)),
                        skeleton: g("skeleton").unwrap_or_else(|| defaults.spine_skeleton.clone()),
                        textures: Vec::new(),
                    }),
                    None => {
                        log.push(format!("gallery_index.json: character {} has a spine entry without \"atlas\"", id));
                        None
                    }
                }
            }
            _ => None,
        };
        if spine_meta.is_some() {
            spine_count += 1;
        }

        // voices: explicit folder / false > audio.shared lists > default pattern (only if it exists)
        let audio_folder = match c.get("audio") {
            Some(serde_json::Value::String(s)) => Some(s.clone()),
            Some(serde_json::Value::Bool(false)) => None,
            _ => match shared.get(&id) {
                Some(folder) => Some(folder.clone()),
                None => {
                    let own = defaults.expand(&defaults.audio, id, category);
                    if audio_cfg.folder_path(base_dir, &own).is_dir() {
                        Some(own)
                    } else {
                        None
                    }
                }
            },
        };
        if audio_folder.is_some() {
            audio_count += 1;
        }

        let name = text("name")
            .or_else(|| art_folder.clone())
            .unwrap_or_else(|| format!("Moe #{}", id));

        let animations = match spine_meta {
            Some(ref sm) => read_animation_names(base_dir, sm),
            None => Vec::new(),
        };
        let art_info = match art_folder {
            Some(ref folder) => load_art_info(base_dir, folder, &mut log),
            None => ArtInfo::default(),
        };

        entries.push(CharacterEntry {
            id,
            name,
            category,
            spine_meta,
            art_folder,
            animations,
            thumb_file,
            token_file,
            art_info,
            audio_folder,
        });
    }

    log.insert(
        0,
        format!(
            "Loaded gallery_index.json: {} characters ({} with Spine, {} with voices)",
            entries.len(),
            spine_count,
            audio_count
        ),
    );
    Gallery { characters: entries, audio: audio_cfg, log, error: None }
}
