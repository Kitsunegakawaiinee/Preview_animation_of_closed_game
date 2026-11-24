//! Data types and loading logic for the Moe Gallery application.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

pub const SPINE_DIR: &str = "./spine_web";
pub const ART_DIR: &str = "./moe_art2";
pub const GAMEDATA_PATH: &str = "./gamedata.json";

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

#[derive(Debug, Clone)]
pub struct CharacterEntry {
    pub id: u64,
    pub name: String,
    pub tier_text: String,
    pub spine_meta: Option<SpineMeta>,
    pub art_folder: Option<String>,
    pub animations: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub enum Mode {
    Spine,
    Art,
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

        entries.push(CharacterEntry {
            id,
            name,
            tier_text,
            spine_meta: s_meta,
            art_folder: a_folder,
            animations,
        });
    }

    log.push(format!("Total registered characters: {}", entries.len()));
    (entries, log)
}
