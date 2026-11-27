//! Audio hooks (background music + sound effects).
//!
//! Nothing is played yet. The UI already reports every interesting moment through
//! [`AudioManager::emit`], so adding sound later only means filling in a backend:
//!
//! ```ignore
//! struct RodioBackend { /* OutputStream, Sink, loaded samples ... */ }
//! impl AudioBackend for RodioBackend {
//!     fn handle(&mut self, ev: &UiEvent) {
//!         match ev {
//!             UiEvent::ArtClicked { .. } => { /* play click sfx */ }
//!             UiEvent::CharacterSelected { .. } => { /* switch bgm */ }
//!             _ => {}
//!         }
//!     }
//! }
//! // in MoeGalleryApp::new:  app.audio.set_backend(Box::new(RodioBackend::new()));
//! ```
//!
//! No other file has to change.

// Hooks are intentionally unused until a backend is added.
#![allow(dead_code)]

use std::path::PathBuf;

/// Everything the UI can tell the audio system about.
#[derive(Debug, Clone)]
pub enum UiEvent {
    /// App finished starting up (good moment to start the menu BGM).
    AppStarted,
    CharacterSelected { id: u64 },
    /// An art level button (right strip) was pressed.
    ArtLevelSelected { id: u64, level: usize },
    /// An animation button (left strip) was pressed.
    AnimationSelected { id: u64, slot: usize, name: String },
    /// The art picture was clicked (the click picture is shown for a moment).
    ArtClicked { id: u64, level: usize },
    GalleryTabChanged,
    CameraReset,
}

/// Paths for audio files. Fill these in when music/effects exist.
#[derive(Debug, Clone, Default)]
pub struct AudioConfig {
    pub bgm_dir: Option<PathBuf>,
    pub sfx_dir: Option<PathBuf>,
    pub master_volume: f32,
}

pub trait AudioBackend {
    fn handle(&mut self, event: &UiEvent);
    /// Called once per frame (fade-outs, streaming ...). Optional.
    fn tick(&mut self) {}
}

/// Default backend: ignores everything.
pub struct NullAudio;

impl AudioBackend for NullAudio {
    fn handle(&mut self, _event: &UiEvent) {}
}

pub struct AudioManager {
    pub config: AudioConfig,
    backend: Box<dyn AudioBackend>,
}

impl AudioManager {
    pub fn new() -> Self {
        Self {
            config: AudioConfig { master_volume: 1.0, ..Default::default() },
            backend: Box::new(NullAudio),
        }
    }

    pub fn set_backend(&mut self, backend: Box<dyn AudioBackend>) {
        self.backend = backend;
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
