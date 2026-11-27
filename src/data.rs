//! Data types and loading logic for the Moe Gallery application.

#![allow(dead_code)]

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const SPINE_DIR: &str = "./spine_web";
pub const ART_DIR: &str = "./moe_art2";
pub const GAMEDATA_PATH: &str = "./gamedata.json";
/// Thumbnails (`thm/thm_index.json` maps id -> file name inside this folder).
pub const THM_DIR: &str = "./thm";
/// Tokens (`token/token_index.json` maps id -> file name inside this folder).
pub const TOKEN_DIR: &str = "./token";
/// Shared UI sprites (buttons, backgrounds, heart, stars ...).
pub const UI_DIR: &str = "./ui_assets";

// ---------------------------------------------------------------------------
// Data Structs
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GameCharInfo {
    pub id: u64,
    pub name: String,
    pub tier: Option<u64>,
    pub rarity: Option<u64>,
    #[serde(rename = "baseDamage")]
    pub base_damage: Option<f64>,
    #[serde(rename = "costType", default)]
    pub cost_type: Option<String>,
}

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

impl Category {
    /// Maps `costType` from gamedata.json onto the three gallery tabs.
    /// Change this one function if you want a different split.
    pub fn from_cost_type(cost_type: Option<&str>) -> Self {
        match cost_type {
            Some("Free") | Some("Ticket") => Category::Free,
            Some("Festival") => Category::Event,
            Some("Bundle") => Category::Premium,
            _ => Category::Event,
        }
    }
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
    pub tier_text: String,
    pub spine_meta: Option<SpineMeta>,
    pub art_folder: Option<String>,
    pub animations: Vec<String>,
    // --- added for the new gallery layout ---
    pub tier: Option<u64>,
    pub rarity: Option<u64>,
    pub category: Category,
    /// File name inside `thm/`
    pub thumb_file: Option<String>,
    /// File name inside `token/`
    pub token_file: Option<String>,
    pub art_info: ArtInfo,
}

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub enum Mode {
    Spine,
    Art,
}

/// Resolves a value from thm_index.json / token_index.json to a file path.
///
/// Accepted forms:
///   * `"MT001.png"`                    bare name, looked up inside `index_dir` (e.g. `./token`)
///   * `"Free/boss_001_thm.png"`        relative to `index_dir`
///   * `"/thm/Free/boss_001_thm.png"`   rooted at the project folder (leading slash)
///   * `"thm/Free/boss_001_thm.png"`    already starts with the index folder name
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
// info.json parsing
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
            let level = obj
                .get("id")
                .and_then(value_to_level)
                .or(level_hint)
                .unwrap_or(fallback);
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
        Value::String(s) => Some(ArtLevel {
            level: level_hint.unwrap_or(fallback),
            base: s.clone(),
            click: None,
        }),
        _ => None,
    }
}

/// Parses an info.json value. Accepts the documented format
/// `{"char","canvas":[w,h],"levels":[{"id":"L1","base":"L1.png","click":"L1_c.png"}, ...]}`
/// and a few looser variants (`level` key, object keyed by level number, `[base, click]` pairs).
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

    let levels = val.get("levels").or_else(|| val.get("level"));
    match levels {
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

/// `{"1": "file.png", ...}` -> id -> file name
fn load_id_file_index(path: &Path, label: &str, log: &mut Vec<String>) -> HashMap<u64, String> {
    let mut out = HashMap::new();
    match fs::read_to_string(path) {
        Ok(content) => {
            let clean = content.trim_start_matches('\u{feff}');
            match serde_json::from_str::<BTreeMap<String, String>>(clean) {
                Ok(raw) => {
                    for (k, v) in raw {
                        if let Ok(id) = k.parse::<u64>() {
                            out.insert(id, v);
                        }
                    }
                    log.push(format!("{} index loaded: {} items", label, out.len()));
                }
                Err(e) => log.push(format!("{} index parse error: {}", label, e)),
            }
        }
        Err(_) => log.push(format!("{} index not found ({:?})", label, path)),
    }
    out
}

// ---------------------------------------------------------------------------
// Data Loading
// ---------------------------------------------------------------------------

pub fn load_characters(base_dir: &Path) -> (Vec<CharacterEntry>, Vec<String>) {
    let mut log = Vec::new();

    // --- gamedata.json ---
    let mut gamedata_map: HashMap<u64, GameCharInfo> = HashMap::new();
    let gamedata_file = base_dir.join(GAMEDATA_PATH);
    if let Ok(content) = fs::read_to_string(&gamedata_file) {
        let clean = content.trim_start_matches('\u{feff}');
        match serde_json::from_str::<Vec<GameCharInfo>>(clean) {
            Ok(items) => {
                let count = items.len();
                for item in items {
                    gamedata_map.insert(item.id, item);
                }
                log.push(format!("Loaded gamedata.json: {} items", count));
            }
            Err(e) => log.push(format!("gamedata.json parse error: {}", e)),
        }
    } else {
        log.push("gamedata.json not found".to_string());
    }

    // --- spine_web/index.json ---
    let mut spine_map: HashMap<u64, SpineMeta> = HashMap::new();
    let spine_index_file = base_dir.join(SPINE_DIR).join("index.json");
    if let Ok(content) = fs::read_to_string(&spine_index_file) {
        let clean = content.trim_start_matches('\u{feff}').trim();
        let repaired = if !clean.ends_with('}') {
            format!("{}\n}}", clean)
        } else {
            clean.to_string()
        };
        match serde_json::from_str::<BTreeMap<String, SpineMeta>>(&repaired) {
            Ok(raw_map) => {
                let count = raw_map.len();
                for (k, v) in raw_map {
                    if let Ok(id) = k.parse::<u64>() {
                        spine_map.insert(id, v);
                    }
                }
                log.push(format!("Spine index loaded: {} items", count));
            }
            Err(e) => log.push(format!("spine index.json parse error: {}", e)),
        }
    } else {
        log.push("spine_web/index.json not found".to_string());
    }

    // --- moe_art2/art_index.json ---
    let mut art_map: HashMap<u64, String> = HashMap::new();
    let art_index_file = base_dir.join(ART_DIR).join("art_index.json");
    if let Ok(content) = fs::read_to_string(&art_index_file) {
        let clean = content.trim_start_matches('\u{feff}');
        match serde_json::from_str::<BTreeMap<String, String>>(clean) {
            Ok(raw_map) => {
                let count = raw_map.len();
                for (k, v) in raw_map {
                    if let Ok(id) = k.parse::<u64>() {
                        art_map.insert(id, v);
                    }
                }
                log.push(format!("Art index loaded: {} items", count));
            }
            Err(e) => log.push(format!("art_index.json parse error: {}", e)),
        }
    } else {
        log.push("moe_art2/art_index.json not found".to_string());
    }

    // --- thumbnails + tokens ---
    let thm_map = load_id_file_index(&base_dir.join(THM_DIR).join("thm_index.json"), "Thumbnail", &mut log);
    let token_map = load_id_file_index(&base_dir.join(TOKEN_DIR).join("token_index.json"), "Token", &mut log);

    // --- Build merged list ---
    let mut all_ids: Vec<u64> = Vec::new();
    all_ids.extend(spine_map.keys());
    all_ids.extend(art_map.keys());
    all_ids.sort_unstable();
    all_ids.dedup();

    let mut entries = Vec::new();
    for &id in &all_ids {
        let ginfo = gamedata_map.get(&id);
        let s_meta = spine_map.get(&id).cloned();
        let a_folder = art_map.get(&id).cloned();

        let name = if let Some(gi) = ginfo {
            gi.name.clone()
        } else if let Some(ref sm) = s_meta {
            sm.folder.clone()
        } else if let Some(ref af) = a_folder {
            af.clone()
        } else {
            format!("Moe #{}", id)
        };

        let tier_text = ginfo
            .and_then(|gi| gi.tier)
            .map(|t| format!("Tier {}", t))
            .unwrap_or_default();

        let category = Category::from_cost_type(ginfo.and_then(|gi| gi.cost_type.as_deref()));

        // Pre-read animation names from the skeleton JSON
        let mut animations = Vec::new();
        if let Some(ref sm) = s_meta {
            let skel_path = base_dir
                .join(SPINE_DIR)
                .join(&sm.folder)
                .join(&sm.skeleton);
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
        }
        animations.sort();

        let art_info = match a_folder {
            Some(ref folder) => load_art_info(base_dir, folder, &mut log),
            None => ArtInfo::default(),
        };

        entries.push(CharacterEntry {
            id,
            name,
            tier_text,
            spine_meta: s_meta,
            art_folder: a_folder,
            animations,
            tier: ginfo.and_then(|gi| gi.tier),
            rarity: ginfo.and_then(|gi| gi.rarity),
            category,
            thumb_file: thm_map.get(&id).cloned(),
            token_file: token_map.get(&id).cloned(),
            art_info,
        });
    }

    log.push(format!("Total registered characters: {}", entries.len()));
    (entries, log)
}
