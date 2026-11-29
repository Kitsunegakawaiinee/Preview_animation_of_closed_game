//! Audio: mapping characters to voice files, plus the hooks a sound player plugs into.
//!
//! Nothing is played yet. The UI reports every interesting moment through [`AudioManager`], and
//! the manager works out *which file* belongs to it. Playing it is the job of an
//! [`AudioBackend`] that you add later; no other file has to change.
//!
//! # Folder layout
//! ```text
//! audio_asset/
//!   mo001/    vo_bg.ogg  vo_f1.ogg  vo_f2.ogg  vo_l1.ogg  vo_m1.ogg  vo_s1.ogg ...
//!   mo117/    ...
//!   common_1/ vo_bg.ogg  ...          <- shared by several characters
//! ```
//! * `vo_bg`   plays as background voice when the character is selected
//! * `vo_<group><number>` (`vo_f1`, `vo_l2`, `vo_m3`, `vo_s4` ...) are the click voices;
//!   the group is the letters between `vo_` and the number
//! * folders do not need the same files; whatever exists is used
//!
//! # Which folder belongs to which character (gallery_index.json)
//! 1. `"audio": "common_2"` on the character (or `"audio": false` for none)
//! 2. the ids listed under `"audio": { "shared": { "common_2": [101, 102] } }`
//! 3. the default pattern `defaults.audio` (`"mo{id3}"`), used only when that folder exists
//!
//! # Adding a player
//! ```ignore
//! struct MyBackend { /* sink, decoded clips ... */ }
//! impl AudioBackend for MyBackend {
//!     fn handle(&mut self, ev: &UiEvent) {
//!         match ev {
//!             UiEvent::VoiceBackground { clip: Some(path), .. } => { /* loop this file */ }
//!             UiEvent::VoiceBackground { clip: None, .. } => { /* stop the previous one */ }
//!             UiEvent::VoiceClick { clip, .. } => { /* play once */ }
//!             _ => {}
//!         }
//!     }
//!     fn set_muted(&mut self, muted: bool) { /* silence / resume */ }
//! }
//! // in MoeGalleryApp::new:  app.audio.set_backend(Box::new(MyBackend::new()));
//! ```
//! The music button in the top-right corner already toggles [`AudioManager::set_muted`].

// Hooks are intentionally unused until a backend is added.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Configuration (the "audio" section of gallery_index.json)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct AudioConfig {
    /// Folder (inside the project) that holds one sub-folder per voice set.
    pub dir: String,
    /// File extensions that count as sound files (lower case, no dot).
    pub extensions: Vec<String>,
    /// File name (without extension) of the background voice.
    pub bg: String,
    /// Click voice groups, in the order they are cycled through.
    pub click_groups: Vec<String>,
    pub master_volume: f32,
}

impl Default for AudioConfig {
    fn default() -> Self {
        AudioConfig {
            dir: "audio_asset".to_string(),
            extensions: ["ogg", "mp3", "wav", "flac", "m4a"].iter().map(|s| s.to_string()).collect(),
            bg: "vo_bg".to_string(),
            click_groups: ["f", "l", "m", "s"].iter().map(|s| s.to_string()).collect(),
            master_volume: 1.0,
        }
    }
}

impl AudioConfig {
    /// Reads the `"audio"` object of gallery_index.json (all keys optional).
    pub fn from_json(v: Option<&serde_json::Value>) -> Self {
        let mut c = AudioConfig::default();
        let v = match v {
            Some(v) => v,
            None => return c,
        };
        if let Some(s) = v.get("dir").and_then(|x| x.as_str()) {
            c.dir = s.trim_start_matches("./").trim_end_matches('/').to_string();
        }
        if let Some(s) = v.get("bg").and_then(|x| x.as_str()) {
            c.bg = s.to_string();
        }
        let list = |key: &str| -> Option<Vec<String>> {
            v.get(key).and_then(|x| x.as_array()).map(|a| {
                a.iter()
                    .filter_map(|e| e.as_str())
                    .map(|s| s.trim_start_matches('.').to_ascii_lowercase())
                    .collect()
            })
        };
        if let Some(e) = list("extensions") {
            if !e.is_empty() {
                c.extensions = e;
            }
        }
        if let Some(g) = list("click_groups") {
            c.click_groups = g;
        }
        c
    }

    pub fn folder_path(&self, base_dir: &Path, folder: &str) -> PathBuf {
        base_dir.join(&self.dir).join(folder)
    }
}

// ---------------------------------------------------------------------------
// The voice files of one folder
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
pub struct VoiceSet {
    pub folder: String,
    /// `vo_bg.*` if present
    pub bg: Option<PathBuf>,
    /// click voices by group: "f" -> [vo_f1, vo_f2, ...] (sorted by name)
    pub groups: BTreeMap<String, Vec<PathBuf>>,
}

/// "vo_f12" -> "f";  "vo_bg" -> "bg";  "vo_" -> "" (ignored)
fn group_of(stem: &str) -> String {
    let s = stem.strip_prefix("vo_").unwrap_or(stem);
    s.trim_end_matches(|c: char| c.is_ascii_digit()).to_string()
}

impl VoiceSet {
    /// Scans `<base>/<cfg.dir>/<folder>`. `None` when the folder does not exist.
    pub fn scan(base_dir: &Path, cfg: &AudioConfig, folder: &str) -> Option<VoiceSet> {
        let dir = cfg.folder_path(base_dir, folder);
        let entries = std::fs::read_dir(&dir).ok()?;
        let bg_stem = cfg.bg.to_ascii_lowercase();
        let mut bg: Option<PathBuf> = None;
        let mut groups: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();

        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
        files.sort();
        for path in files {
            let ext = path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).unwrap_or_default();
            if !cfg.extensions.iter().any(|x| *x == ext) {
                continue;
            }
            let stem = match path.file_stem().and_then(|s| s.to_str()) {
                Some(s) => s.to_ascii_lowercase(),
                None => continue,
            };
            if stem == bg_stem {
                bg = Some(path);
                continue;
            }
            let group = group_of(&stem);
            if group.is_empty() {
                continue;
            }
            groups.entry(group).or_default().push(path);
        }
        Some(VoiceSet { folder: folder.to_string(), bg, groups })
    }

    pub fn clip_count(&self) -> usize {
        self.groups.values().map(|v| v.len()).sum::<usize>() + usize::from(self.bg.is_some())
    }

    /// All click clips in the order of `click_groups`, each paired with its group.
    pub fn click_clips(&self, click_groups: &[String]) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        for g in click_groups {
            if let Some(list) = self.groups.get(&g.to_ascii_lowercase()) {
                for p in list {
                    out.push((g.clone(), p.clone()));
                }
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

/// Everything the UI can tell the audio system about.
#[derive(Debug, Clone)]
pub enum UiEvent {
    /// App finished starting up.
    AppStarted,
    CharacterSelected { id: u64 },
    /// Background voice of the selected character. `clip: None` = nothing to play, stop the old one.
    VoiceBackground { id: u64, clip: Option<PathBuf> },
    /// An art level button (right strip) was pressed.
    ArtLevelSelected { id: u64, level: usize },
    /// An animation button (left strip) was pressed.
    AnimationSelected { id: u64, slot: usize, name: String },
    /// The art picture was clicked (the click picture is shown for a moment).
    ArtClicked { id: u64, level: usize },
    /// The click voice chosen for that click (sent right after `ArtClicked`, only if the
    /// character has click voices).
    VoiceClick { id: u64, level: usize, group: String, clip: PathBuf },
    GalleryTabChanged,
    CameraReset,
    /// The music button (top-right) was pressed. `muted` is the NEW state.
    MusicMuteChanged { muted: bool },
}

pub trait AudioBackend {
    fn handle(&mut self, event: &UiEvent);
    /// Mute / unmute everything. Called when the music button is pressed.
    fn set_muted(&mut self, _muted: bool) {}
    /// Called once per frame (fade-outs, streaming ...). Optional.
    fn tick(&mut self) {}
}

/// Default backend: ignores everything.
pub struct NullAudio;

impl AudioBackend for NullAudio {
    fn handle(&mut self, _event: &UiEvent) {}
}

// ---------------------------------------------------------------------------
// Manager
// ---------------------------------------------------------------------------

pub struct AudioManager {
    pub config: AudioConfig,
    backend: Box<dyn AudioBackend>,
    muted: bool,
    base_dir: PathBuf,
    voices: Option<VoiceSet>,
    click_cursor: usize,
}

impl AudioManager {
    pub fn new() -> Self {
        Self {
            config: AudioConfig::default(),
            backend: Box::new(NullAudio),
            muted: false,
            base_dir: PathBuf::from("."),
            voices: None,
            click_cursor: 0,
        }
    }

    /// Tells the manager where the project is and which `audio` settings the index has.
    pub fn configure(&mut self, base_dir: PathBuf, config: AudioConfig) {
        self.base_dir = base_dir;
        self.config = config;
    }

    pub fn set_backend(&mut self, backend: Box<dyn AudioBackend>) {
        self.backend = backend;
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    /// Sets the mute state, tells the backend and reports `UiEvent::MusicMuteChanged`.
    pub fn set_muted(&mut self, muted: bool) {
        if self.muted != muted {
            self.muted = muted;
            self.backend.set_muted(muted);
            self.backend.handle(&UiEvent::MusicMuteChanged { muted });
        }
    }

    /// Toggles mute and returns the new state (used by the music button).
    pub fn toggle_muted(&mut self) -> bool {
        let m = !self.muted;
        self.set_muted(m);
        m
    }

    /// Voice files of the selected character (None = it has no audio folder).
    pub fn voices(&self) -> Option<&VoiceSet> {
        self.voices.as_ref()
    }

    pub fn current_background(&self) -> Option<&Path> {
        self.voices.as_ref().and_then(|v| v.bg.as_deref())
    }

    /// Call when a character is selected: loads its voice folder and reports the background voice.
    pub fn set_character_voices(&mut self, id: u64, folder: Option<&str>) {
        self.voices = folder.and_then(|f| VoiceSet::scan(&self.base_dir, &self.config, f));
        self.click_cursor = 0;
        let clip = self.current_background().map(|p| p.to_path_buf());
        self.emit(UiEvent::VoiceBackground { id, clip });
    }

    /// Call when the art is clicked: reports the click and the voice chosen for it
    /// (the voices are cycled in order: group f, l, m, s ...).
    pub fn art_clicked(&mut self, id: u64, level: usize) {
        self.emit(UiEvent::ArtClicked { id, level });
        let clips = match self.voices {
            Some(ref v) => v.click_clips(&self.config.click_groups),
            None => Vec::new(),
        };
        if clips.is_empty() {
            return;
        }
        let (group, clip) = clips[self.click_cursor % clips.len()].clone();
        self.click_cursor = self.click_cursor.wrapping_add(1);
        self.emit(UiEvent::VoiceClick { id, level, group, clip });
    }

    pub fn emit(&mut self, event: UiEvent) {
        self.backend.handle(&event);
    }

    pub fn tick(&mut self) {
        self.backend.tick();
    }
}

impl Default for AudioManager {
    fn default() -> Self {
        Self::new()
    }
}
