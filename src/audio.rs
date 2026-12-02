//! Audio system for Attack on Moe H — Gallery.
//!
//! - Scans `<base_dir>/<audio.dir>/<folder>` for `.mp3` files (`VoiceSet::scan`).
//! - Loops `vo_bg.mp3` when an Extra animation (`slot > 1` or name containing `extra`) is active;
//!   stops `vo_bg.mp3` when returning to Normal (`slot == 1`), switching characters, or entering Art mode.
//! - Pauses `vo_bg.mp3` when clicking the character art/stage, plays a random non-`vo_bg` `.mp3`,
//!   and resumes `vo_bg.mp3` automatically once the click clip finishes.

#![allow(dead_code)]

use std::fs::File;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};

#[derive(Debug, Clone)]
pub struct AudioConfig {
    pub dir: String,
    pub extensions: Vec<String>,
    pub bg: String,
    pub click_groups: Vec<String>,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            dir: "audio_asset".to_string(),
            extensions: vec![".mp3".to_string()],
            bg: "vo_bg".to_string(),
            click_groups: vec![
                "f".to_string(),
                "l".to_string(),
                "m".to_string(),
                "s".to_string(),
            ],
        }
    }
}

impl AudioConfig {
    pub fn from_json(v: Option<&serde_json::Value>) -> Self {
        let mut cfg = Self::default();
        let Some(v) = v else { return cfg };

        if let Some(dir) = v.get("dir").and_then(|x| x.as_str()) {
            cfg.dir = dir.to_string();
        }
        if let Some(exts) = v.get("extensions").and_then(|x| x.as_array()) {
            let list: Vec<String> = exts
                .iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.to_string())
                .collect();
            if !list.is_empty() {
                cfg.extensions = list;
            }
        }
        if let Some(bg) = v.get("bg").and_then(|x| x.as_str()) {
            cfg.bg = bg.to_string();
        }
        if let Some(groups) = v.get("click_groups").and_then(|x| x.as_array()) {
            let list: Vec<String> = groups
                .iter()
                .filter_map(|x| x.as_str())
                .map(|s| s.to_string())
                .collect();
            if !list.is_empty() {
                cfg.click_groups = list;
            }
        }
        cfg
    }

    pub fn folder_path(&self, base_dir: &Path, folder: &str) -> PathBuf {
        base_dir.join(&self.dir).join(folder)
    }
}

#[derive(Debug, Clone, Default)]
pub struct VoiceSet {
    pub folder: PathBuf,
    pub bg: Option<PathBuf>,
    pub clips: Vec<PathBuf>,
}

impl VoiceSet {
    pub fn scan(base_dir: &Path, cfg: &AudioConfig, folder: &str) -> Option<Self> {
        let dir = cfg.folder_path(base_dir, folder);
        if !dir.is_dir() {
            return None;
        }

        let bg_stem = cfg.bg.to_ascii_lowercase();
        let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
            .ok()?
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && has_allowed_ext(p, cfg))
            .collect();
        files.sort();

        let mut bg = None;
        let mut clips = Vec::new();

        for path in files {
            let stem = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if stem == bg_stem {
                bg = Some(path);
            } else {
                clips.push(path);
            }
        }

        Some(Self {
            folder: dir,
            bg,
            clips,
        })
    }

    /// Clickable non-BG `.mp3` clips, filtered by `click_groups` when matching files exist.
    pub fn click_clips(&self, click_groups: &[String]) -> Vec<PathBuf> {
        if click_groups.is_empty() {
            return self.clips.clone();
        }
        let grouped: Vec<PathBuf> = self
            .clips
            .iter()
            .filter(|p| {
                let stem = p
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("")
                    .to_ascii_lowercase();
                let bare = stem.strip_prefix("vo_").unwrap_or(&stem);
                click_groups
                    .iter()
                    .any(|g| bare.starts_with(&g.to_ascii_lowercase()))
            })
            .cloned()
            .collect();

        if grouped.is_empty() {
            self.clips.clone()
        } else {
            grouped
        }
    }
}

fn has_allowed_ext(path: &Path, cfg: &AudioConfig) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    let ext = ext.trim_start_matches('.').to_ascii_lowercase();
    if ext != "mp3" {
        return false;
    }
    if cfg.extensions.is_empty() {
        true
    } else {
        cfg.extensions
            .iter()
            .any(|e| e.trim_start_matches('.').eq_ignore_ascii_case(&ext))
    }
}

#[derive(Debug, Clone)]
pub enum UiEvent {
    AppStarted,
    CharacterSelected { id: u64 },
    ArtLevelSelected { id: u64, level: usize },
    AnimationSelected { id: u64, slot: usize, name: String },
    GalleryTabChanged,
    CameraReset,
}

struct RodioEngine {
    _stream: OutputStream,
    handle: OutputStreamHandle,
    bg_sink: Option<Sink>,
    sfx_sink: Option<Sink>,
    bg_paused_for_sfx: bool,
    active_bg_path: Option<PathBuf>,
}

impl RodioEngine {
    fn new() -> Option<Self> {
        match OutputStream::try_default() {
            Ok((stream, handle)) => Some(Self {
                _stream: stream,
                handle,
                bg_sink: None,
                sfx_sink: None,
                bg_paused_for_sfx: false,
                active_bg_path: None,
            }),
            Err(e) => {
                eprintln!("[AUDIO] Failed to open default audio output stream: {}", e);
                None
            }
        }
    }

    fn build_decoder(&self, path: &Path) -> Option<Decoder<BufReader<File>>> {
        let file = match File::open(path) {
            Ok(f) => f,
            Err(e) => {
                eprintln!("[AUDIO] Failed to open {}: {}", path.display(), e);
                return None;
            }
        };
        match Decoder::new(BufReader::new(file)) {
            Ok(dec) => Some(dec),
            Err(e) => {
                eprintln!("[AUDIO] Failed to decode MP3 {}: {}", path.display(), e);
                None
            }
        }
    }

    fn stop_all(&mut self) {
        if let Some(s) = self.sfx_sink.take() {
            s.stop();
        }
        if let Some(s) = self.bg_sink.take() {
            s.stop();
        }
        self.bg_paused_for_sfx = false;
        self.active_bg_path = None;
    }

    fn stop_bg(&mut self) {
        if let Some(s) = self.bg_sink.take() {
            s.stop();
        }
        self.bg_paused_for_sfx = false;
        self.active_bg_path = None;
    }

    fn play_bg_loop(&mut self, path: &Path, muted: bool, volume: f32) {
        if self.active_bg_path.as_deref() == Some(path) {
            if let Some(s) = &self.bg_sink {
                s.set_volume(if muted { 0.0 } else { volume });
                if !self.bg_paused_for_sfx && s.is_paused() {
                    s.play();
                }
                return;
            }
        }

        self.stop_bg();
        let Some(decoder) = self.build_decoder(path) else { return };
        let Ok(sink) = Sink::try_new(&self.handle) else {
            eprintln!("[AUDIO] Failed to create BG sink");
            return;
        };

        sink.set_volume(if muted { 0.0 } else { volume });
        sink.append(decoder.repeat_infinite());
        if self.sfx_sink.as_ref().is_some_and(|s| !s.empty()) {
            sink.pause();
            self.bg_paused_for_sfx = true;
        } else {
            sink.play();
        }

        self.active_bg_path = Some(path.to_path_buf());
        self.bg_sink = Some(sink);
    }

    fn play_sfx_one_shot(&mut self, path: &Path, muted: bool, volume: f32) {
        if let Some(s) = self.sfx_sink.take() {
            s.stop();
        }

        if let Some(bg) = &self.bg_sink {
            if !bg.is_paused() {
                bg.pause();
            }
            self.bg_paused_for_sfx = true;
        }

        let Some(decoder) = self.build_decoder(path) else {
            // Resume BG if decoding failed
            if self.bg_paused_for_sfx {
                self.bg_paused_for_sfx = false;
                if let Some(bg) = &self.bg_sink {
                    bg.play();
                }
            }
            return;
        };
        let Ok(sink) = Sink::try_new(&self.handle) else {
            eprintln!("[AUDIO] Failed to create SFX sink");
            return;
        };

        sink.set_volume(if muted { 0.0 } else { volume });
        sink.append(decoder);
        sink.play();
        self.sfx_sink = Some(sink);
    }

    fn update_volumes(&self, muted: bool, volume: f32) {
        let v = if muted { 0.0 } else { volume };
        if let Some(s) = &self.bg_sink {
            s.set_volume(v);
        }
        if let Some(s) = &self.sfx_sink {
            s.set_volume(v);
        }
    }

    fn tick(&mut self) {
        if let Some(sfx) = &self.sfx_sink {
            if sfx.empty() {
                self.sfx_sink = None;
                if self.bg_paused_for_sfx {
                    self.bg_paused_for_sfx = false;
                    if let Some(bg) = &self.bg_sink {
                        bg.play();
                    }
                }
            }
        }
    }
}

pub struct AudioManager {
    pub base_dir: PathBuf,
    pub config: AudioConfig,
    pub current_character: Option<u64>,
    pub voices: Option<VoiceSet>,
    pub extra_active: bool,
    pub last_clip: Option<PathBuf>,
    muted: bool,
    volume: f32,
    rng_state: u64,
    engine: Option<RodioEngine>,
}

impl Default for AudioManager {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioManager {
    pub fn new() -> Self {
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(0x9E37_79B9_7F4A_7C15);
        Self {
            base_dir: PathBuf::from("."),
            config: AudioConfig::default(),
            current_character: None,
            voices: None,
            extra_active: false,
            last_clip: None,
            muted: false,
            volume: 1.0,
            rng_state: seed | 1,
            engine: RodioEngine::new(),
        }
    }

    pub fn configure(&mut self, base_dir: PathBuf, config: AudioConfig) {
        self.base_dir = base_dir;
        self.config = config;
    }

    pub fn set_character_voices(&mut self, character_id: u64, audio_folder: Option<&str>) {
        if self.current_character == Some(character_id) {
            return;
        }
        if let Some(eng) = &mut self.engine {
            eng.stop_all();
        }
        self.current_character = Some(character_id);
        self.extra_active = false;
        self.last_clip = None;
        self.voices = audio_folder.and_then(|f| VoiceSet::scan(&self.base_dir, &self.config, f));
    }

    pub fn set_extra_mode(&mut self, active: bool) {
        self.extra_active = active;
        let Some(eng) = &mut self.engine else { return };
        if active {
            if let Some(bg_path) = self.voices.as_ref().and_then(|v| v.bg.as_ref()) {
                eng.play_bg_loop(bg_path, self.muted, self.volume);
            }
        } else {
            eng.stop_bg();
        }
    }

    pub fn play_random_click(&mut self) {
        let Some(ref v) = self.voices else { return };
        let pool = v.click_clips(&self.config.click_groups);
        if pool.is_empty() {
            return;
        }
        let mut idx = (self.next_rand() as usize) % pool.len();
        if pool.len() > 1 && self.last_clip.as_ref() == Some(&pool[idx]) {
            idx = (idx + 1) % pool.len();
        }
        let chosen = pool[idx].clone();
        self.last_clip = Some(chosen.clone());

        if let Some(eng) = &mut self.engine {
            eng.play_sfx_one_shot(&chosen, self.muted, self.volume);
        }
    }

    pub fn art_clicked(&mut self, _id: u64, _level: usize) {
        self.play_random_click();
    }

    pub fn emit(&mut self, event: UiEvent) {
        match event {
            UiEvent::ArtLevelSelected { .. } => {
                self.set_extra_mode(false);
            }
            UiEvent::AnimationSelected { slot, name, .. } => {
                let is_extra = slot == 1 || name.to_ascii_lowercase().contains("extra");
                self.set_extra_mode(is_extra);
            }
            UiEvent::AppStarted
            | UiEvent::CharacterSelected { .. }
            | UiEvent::GalleryTabChanged
            | UiEvent::CameraReset => {}
        }
    }

    pub fn tick(&mut self) {
        if let Some(eng) = &mut self.engine {
            eng.tick();
        }
    }

    pub fn toggle_muted(&mut self) -> bool {
        self.muted = !self.muted;
        if let Some(eng) = &self.engine {
            eng.update_volumes(self.muted, self.volume);
        }
        self.muted
    }

    pub fn is_muted(&self) -> bool {
        self.muted
    }

    fn next_rand(&mut self) -> u64 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }
}