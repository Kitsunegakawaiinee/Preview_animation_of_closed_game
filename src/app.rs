//! Main application UI — MoeGalleryApp struct, egui/eframe logic.
//!
//! Layout follows the HTML prototype:
//!   * left sidebar  : Free / Event / Premium tabs, collection counter, 3-column thumbnail grid
//!   * stage         : art picture (or Spine animation) with drag-pan + wheel-zoom
//!   * left strip    : MT token + animation buttons  (Spine animations)
//!   * right strip   : zoom slider + art level buttons LV5..LV1
//!   * bottom HUD    : heart / CP, name, climax bar, intimacy bar  (static, only the name changes)

#![allow(deprecated)]

use arboard::Clipboard;
use eframe::egui::{
    self, epaint, Align2, Color32, FontData, FontFamily, FontId, Id, Pos2, Rect, Sense, Shape,
    TextureHandle, TextureOptions, Vec2,
};
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::assets;
use crate::audio::{AudioManager, UiEvent};
use crate::data::{
    load_gallery, resolve_index_path, roman_numeral, Category, CharacterEntry, Mode, ART_DIR,
    SPINE_DIR, THM_DIR, TOKEN_DIR,
};
use crate::spine::{SpineAtlas, SpineInstance, SpineSkeleton};

// ---------------------------------------------------------------------------
// Tunables (the prototype's CSS variables)
// ---------------------------------------------------------------------------

/// How long the "click" picture stays on screen after the art is clicked.
const CLICK_FLASH: Duration = Duration::from_millis(300);

const SIDEBAR_WIDTH_FRAC: f32 = 0.28;
const SIDEBAR_MIN_W: f32 = 265.0;
const SIDEBAR_MAX_W: f32 = 380.0;

const THUMB_STAR_SIZE: f32 = 16.0;
const ROMAN_FONT_SIZE: f32 = 27.0;
/// Thickness of the dark outline around the roman numeral (bolder look like the game).
const ROMAN_OUTLINE: f32 = 2.3;
const THUMB_ASPECT: f32 = 0.63; // width / height

const LV_BTN_SIZE: f32 = 48.0;
const EX_BTN_SIZE: f32 = 44.0;

const HUD_MAX_WIDTH: f32 = 600.0;
const HUD_HEIGHT: f32 = 88.0;
const CP_HEART_W: f32 = 84.0;
const CP_HEART_H: f32 = 72.0;

const ZOOM_MIN: f32 = 0.3;
const ZOOM_MAX: f32 = 4.0;
const SLIDER_ZOOM_MIN: f32 = 0.6;
const SLIDER_ZOOM_MAX: f32 = 2.0;

/// HUD texts that are intentionally static (only the name changes).
const HUD_CP_TEXT: &str = "CP: 200/200";
const HUD_EXP_TEXT: &str = "Intimacy Exp: 79100 / 79100";

/// Name of the bold font family (Fredoka Bold when the font file is found, otherwise
/// the default egui font, so it is always safe to use).
const BOLD_FAMILY: &str = "fredoka-bold";
static BOLD_LOADED: AtomicBool = AtomicBool::new(false);

/// Folders searched for the Fredoka .ttf files (relative to the working directory).
const FONT_DIRS: [&str; 4] = ["ui_assets/fonts", "fonts", "ui_assets", "assets/fonts"];

fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD_FAMILY.into()))
}

fn find_font(base_dir: &Path, names: &[&str]) -> Option<Vec<u8>> {
    // 1) loose files next to the project
    for dir in FONT_DIRS {
        for name in names {
            let p = base_dir.join(dir).join(name);
            if let Ok(bytes) = std::fs::read(&p) {
                return Some(bytes);
            }
        }
    }
    // 2) copy embedded into the executable (ui_assets/fonts/*.ttf at build time)
    for name in names {
        for rel in [format!("fonts/{}", name), name.to_string()] {
            if let Some(b) = assets::embedded_bytes(&rel) {
                return Some(b.to_vec());
            }
        }
    }
    None
}

/// Installs Fredoka (regular + bold) if the font files exist; keeps egui's default fonts as
/// fallback for symbols. Missing files are not an error.
fn setup_fonts(ctx: &egui::Context, base_dir: &Path) {
    let mut fonts = egui::FontDefinitions::default();

    if let Some(bytes) = find_font(base_dir, &["Fredoka-Regular.ttf", "Fredoka-Medium.ttf"]) {
        fonts.font_data.insert("fredoka".to_owned(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "fredoka".to_owned());
    }

    let mut bold_list: Vec<String> = Vec::new();
    if let Some(bytes) = find_font(base_dir, &["Fredoka-Bold.ttf", "Fredoka-SemiBold.ttf"]) {
        fonts.font_data.insert("fredoka-bold".to_owned(), FontData::from_owned(bytes).into());
        bold_list.push("fredoka-bold".to_owned());
        BOLD_LOADED.store(true, Ordering::Relaxed);
    }
    bold_list.extend(
        fonts
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default(),
    );
    fonts
        .families
        .insert(FontFamily::Name(BOLD_FAMILY.into()), bold_list);

    ctx.set_fonts(fonts);
}

/// Every thumbnail card shows this rank (roman numeral) and this many stars.
const DISPLAY_TIER: u64 = 5;
const DISPLAY_STARS: u64 = 3;

/// bg-moe-book.png placement, measured from the game screenshot:
/// ~109% of the sidebar width, centred horizontally, anchored to the bottom.
const BOOK_BG_WIDTH_FACTOR: f32 = 1.093;
const BOOK_BG_BOTTOM_OVERHANG: f32 = 0.0145;

/// Top buttons on the stage (height in px). Sprites: btn_profile_2.png / icon-menu-music.png
const PROFILE_BTN_HEIGHT: f32 = 64.0;
const MUSIC_BTN_HEIGHT: f32 = 54.0;

/// "Profile" pop-up texts (change freely).
const PROFILE_POPUP_TITLE: &str = "Profile";
const PROFILE_POPUP_TEXT: &str = "This feature isn't available yet.\nComing soon!";
const PROFILE_POPUP_OK: &str = "OK";

/// Thumbnails decoded per frame (keeps scrolling smooth).
const MAX_THUMB_LOADS_PER_FRAME: usize = 6;

// ---------------------------------------------------------------------------
// Loaded Texture Helper
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct LoadedTexture {
    handle: TextureHandle,
    size: Vec2,
    /// Alpha channel (only kept for art pictures, used for click hit-testing)
    alpha: Option<Arc<Vec<u8>>>,
    px: [usize; 2],
}

fn decode_texture(
    ctx: &egui::Context,
    name: &str,
    path: &Path,
    keep_alpha: bool,
) -> Result<LoadedTexture, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{:?}: {}", path, e))?;
    decode_texture_bytes(ctx, name, &bytes, keep_alpha).map_err(|e| format!("{:?}: {}", path, e))
}

fn decode_texture_bytes(
    ctx: &egui::Context,
    name: &str,
    bytes: &[u8],
    keep_alpha: bool,
) -> Result<LoadedTexture, String> {
    let img = image::load_from_memory(bytes).map_err(|e| e.to_string())?;
    let size = [img.width() as usize, img.height() as usize];
    let rgba = img.to_rgba8().into_raw();
    let alpha = if keep_alpha {
        Some(Arc::new(rgba.chunks_exact(4).map(|p| p[3]).collect::<Vec<u8>>()))
    } else {
        None
    };
    let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
    let handle = ctx.load_texture(name, color_image, TextureOptions::LINEAR);
    Ok(LoadedTexture {
        handle,
        size: Vec2::new(size[0] as f32, size[1] as f32),
        alpha,
        px: size,
    })
}

// ---------------------------------------------------------------------------
// Small drawing helpers
// ---------------------------------------------------------------------------

/// Translucent white with plain (gamma-space) premultiplication, like the HTML prototype.
/// (egui's `from_white_alpha` premultiplies in linear space and looks much brighter.)
fn white_a(a: u8) -> Color32 {
    Color32::from_rgba_premultiplied(a, a, a, a)
}

fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgba_premultiplied(
        l(a.r(), b.r()),
        l(a.g(), b.g()),
        l(a.b(), b.b()),
        l(a.a(), b.a()),
    )
}

fn rounded_rect_points(rect: Rect, r: f32, seg: usize) -> Vec<Pos2> {
    let r = r.min(rect.width() / 2.0).min(rect.height() / 2.0).max(0.0);
    let corners = [
        (Pos2::new(rect.left() + r, rect.top() + r), std::f32::consts::PI),
        (Pos2::new(rect.right() - r, rect.top() + r), std::f32::consts::PI * 1.5),
        (Pos2::new(rect.right() - r, rect.bottom() - r), 0.0),
        (Pos2::new(rect.left() + r, rect.bottom() - r), std::f32::consts::FRAC_PI_2),
    ];
    let mut pts = Vec::new();
    for (c, start) in corners {
        for i in 0..=seg {
            let a = start + std::f32::consts::FRAC_PI_2 * (i as f32 / seg as f32);
            pts.push(Pos2::new(c.x + r * a.cos(), c.y + r * a.sin()));
        }
    }
    pts
}

/// Rounded rectangle filled with a vertical gradient.
fn paint_gradient_rounded(painter: &egui::Painter, rect: Rect, radius: f32, top: Color32, bottom: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let pts = rounded_rect_points(rect, radius, 6);
    let h = rect.height().max(1.0);
    let col = |p: Pos2| lerp_color(top, bottom, ((p.y - rect.top()) / h).clamp(0.0, 1.0));
    let mut mesh = egui::Mesh::default();
    let center = rect.center();
    mesh.vertices.push(epaint::Vertex { pos: center, uv: epaint::WHITE_UV, color: col(center) });
    for p in &pts {
        mesh.vertices.push(epaint::Vertex { pos: *p, uv: epaint::WHITE_UV, color: col(*p) });
    }
    let n = pts.len() as u32;
    for i in 0..n {
        mesh.indices.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % n]);
    }
    painter.add(Shape::mesh(mesh));
}

fn paint_image(painter: &egui::Painter, tex: &LoadedTexture, rect: Rect, tint: Color32) {
    painter.image(
        tex.handle.id(),
        rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        tint,
    );
}

/// Error box shown in place of any picture that could not be found.
fn paint_missing(painter: &egui::Painter, rect: Rect, what: &str) {
    if rect.width() < 2.0 || rect.height() < 2.0 {
        return;
    }
    let p = painter.with_clip_rect(rect);
    let border = Color32::from_rgb(0xff, 0x5a, 0x5a);
    let bw = 2.0_f32.min(rect.width() / 4.0).min(rect.height() / 4.0);
    p.rect_filled(rect, 0.0, Color32::from_rgb(0x7a, 0x0b, 0x16));
    p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(rect.width(), bw)), 0.0, border);
    p.rect_filled(Rect::from_min_size(Pos2::new(rect.left(), rect.bottom() - bw), Vec2::new(rect.width(), bw)), 0.0, border);
    p.rect_filled(Rect::from_min_size(rect.min, Vec2::new(bw, rect.height())), 0.0, border);
    p.rect_filled(Rect::from_min_size(Pos2::new(rect.right() - bw, rect.top()), Vec2::new(bw, rect.height())), 0.0, border);
    if rect.width().min(rect.height()) < 40.0 {
        p.text(rect.center(), Align2::CENTER_CENTER, "!", FontId::proportional(14.0), Color32::WHITE);
    } else {
        let size = (rect.width() / 14.0).clamp(8.0, 12.0);
        let galley = p.layout(
            format!("MISSING\n{}", what),
            FontId::proportional(size),
            Color32::WHITE,
            rect.width() - 8.0,
        );
        let pos = rect.center() - galley.size() / 2.0;
        p.galley(pos, galley, Color32::WHITE);
    }
}

/// CSS `object-fit: cover; object-position: top`.
fn paint_image_cover_top(painter: &egui::Painter, tex: &LoadedTexture, rect: Rect) {
    let img_aspect = tex.size.x / tex.size.y.max(1.0);
    let box_aspect = rect.width() / rect.height().max(1.0);
    let uv = if img_aspect > box_aspect {
        // image is wider: crop left/right
        let vis = box_aspect / img_aspect;
        Rect::from_min_max(Pos2::new((1.0 - vis) / 2.0, 0.0), Pos2::new((1.0 + vis) / 2.0, 1.0))
    } else {
        // image is taller: crop bottom
        let vis = img_aspect / box_aspect;
        Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, vis))
    };
    painter.image(tex.handle.id(), rect, uv, Color32::WHITE);
}

/// CSS `object-fit: contain`.
fn contain_rect(outer: Rect, content: Vec2) -> Rect {
    let aspect = content.x / content.y.max(1.0);
    let mut size = outer.size();
    if size.x / size.y.max(1.0) > aspect {
        size.x = size.y * aspect;
    } else {
        size.y = size.x / aspect;
    }
    Rect::from_center_size(outer.center(), size)
}

/// Heavy roman numeral like the game: thick dark outline, drop shadow, extra-bold white fill.
fn paint_roman(painter: &egui::Painter, pos: Pos2, text: &str) {
    let font = bold_font(ROMAN_FONT_SIZE);
    let outline = rgb(0x5a0b3a);
    painter.text(pos + Vec2::new(0.0, 2.5), Align2::LEFT_BOTTOM, text, font.clone(), Color32::from_black_alpha(160));
    for i in 0..16 {
        let a = i as f32 / 16.0 * std::f32::consts::TAU;
        painter.text(
            pos + Vec2::new(a.cos() * ROMAN_OUTLINE, a.sin() * ROMAN_OUTLINE),
            Align2::LEFT_BOTTOM,
            text,
            font.clone(),
            outline,
        );
    }
    for (dx, dy) in [(-0.45, 0.0), (0.45, 0.0), (0.0, -0.45), (0.0, 0.0)] {
        painter.text(pos + Vec2::new(dx, dy), Align2::LEFT_BOTTOM, text, font.clone(), Color32::WHITE);
    }
}

fn text_outlined(
    painter: &egui::Painter,
    pos: Pos2,
    anchor: Align2,
    text: &str,
    font: FontId,
    fill: Color32,
    outline: Color32,
    w: f32,
) {
    const DIRS: [(f32, f32); 8] = [
        (-1.0, -1.0), (0.0, -1.0), (1.0, -1.0), (-1.0, 0.0),
        (1.0, 0.0), (-1.0, 1.0), (0.0, 1.0), (1.0, 1.0),
    ];
    let font = bold_font(font.size);
    for (dx, dy) in DIRS {
        painter.text(pos + Vec2::new(dx * w, dy * w), anchor, text, font.clone(), outline);
    }
    painter.text(pos, anchor, text, font, fill);
}

/// Bold text: real Fredoka Bold when installed, otherwise pseudo-bold (two passes half a pixel apart).
fn text_bold(painter: &egui::Painter, pos: Pos2, anchor: Align2, text: &str, font: FontId, color: Color32) {
    let font = bold_font(font.size);
    if !BOLD_LOADED.load(Ordering::Relaxed) {
        painter.text(pos + Vec2::new(0.5, 0.0), anchor, text, font.clone(), color);
    }
    painter.text(pos, anchor, text, font, color);
}


fn uv_px(tex: &LoadedTexture, x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
    Rect::from_min_max(
        Pos2::new(x0 / tex.size.x, y0 / tex.size.y),
        Pos2::new(x1 / tex.size.x, y1 / tex.size.y),
    )
}

/// Horizontal 3-slice of the pixel region `src = [x, y, w, h]` of `tex`.
/// The rounded end caps keep their proportions (they scale with the height), the middle stretches.
fn paint_hslice(painter: &egui::Painter, tex: &LoadedTexture, src: [f32; 4], cap_px: f32, rect: Rect, tint: Color32) {
    if rect.width() <= 0.0 || rect.height() <= 0.0 {
        return;
    }
    let (x0, y0, x1, y1) = (src[0], src[1], src[0] + src[2], src[1] + src[3]);
    let scale = rect.height() / src[3].max(1.0);
    let cap_d = (cap_px * scale).min(rect.width() / 2.0);
    let id = tex.handle.id();
    let l = Rect::from_min_max(rect.min, Pos2::new(rect.left() + cap_d, rect.bottom()));
    let m = Rect::from_min_max(Pos2::new(rect.left() + cap_d, rect.top()), Pos2::new(rect.right() - cap_d, rect.bottom()));
    let r = Rect::from_min_max(Pos2::new(rect.right() - cap_d, rect.top()), rect.max);
    painter.image(id, l, uv_px(tex, x0, y0, x0 + cap_px, y1), tint);
    painter.image(id, m, uv_px(tex, x0 + cap_px, y0, x1 - cap_px, y1), tint);
    painter.image(id, r, uv_px(tex, x1 - cap_px, y0, x1, y1), tint);
}

/// Classic 9-slice: `m = [left, top, right, bottom]` margins in source pixels, drawn 1:1.
fn paint_nine_slice(painter: &egui::Painter, tex: &LoadedTexture, rect: Rect, m: [f32; 4], tint: Color32) {
    let (w, h) = (tex.size.x, tex.size.y);
    let ml = m[0].min(rect.width() / 2.0);
    let mr = m[2].min(rect.width() / 2.0);
    let mt = m[1].min(rect.height() / 2.0);
    let mb = m[3].min(rect.height() / 2.0);
    let xs = [rect.left(), rect.left() + ml, rect.right() - mr, rect.right()];
    let ys = [rect.top(), rect.top() + mt, rect.bottom() - mb, rect.bottom()];
    let us = [0.0, m[0], w - m[2], w];
    let vs = [0.0, m[1], h - m[3], h];
    for j in 0..3 {
        for i in 0..3 {
            let dst = Rect::from_min_max(Pos2::new(xs[i], ys[j]), Pos2::new(xs[i + 1], ys[j + 1]));
            if dst.width() <= 0.0 || dst.height() <= 0.0 {
                continue;
            }
            painter.image(tex.handle.id(), dst, uv_px(tex, us[i], vs[j], us[i + 1], vs[j + 1]), tint);
        }
    }
}

// Source regions inside your HUD sprites (pixels)
/// bar_bg.png holds three stacked capsules: [x, y, w, h]
const BAR_BG_NAME: [f32; 4] = [0.0, 0.0, 41.0, 24.0];
const BAR_BG_CLIMAX: [f32; 4] = [0.0, 27.0, 41.0, 12.0];
const BAR_BG_EXP: [f32; 4] = [0.0, 42.0, 41.0, 18.0];
/// bottom_panel_bg.png 9-slice margins [left, top, right, bottom]
const PANEL_SLICE: [f32; 4] = [12.0, 16.0, 12.0, 12.0];



// ---------------------------------------------------------------------------
// Light-weight snapshot of a character for the thumbnail grid
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct CardData {
    id: u64,
    name: String,
    thumb_file: Option<String>,
}

// ---------------------------------------------------------------------------
// App State
// ---------------------------------------------------------------------------

pub struct MoeGalleryApp {
    // Data
    characters: Vec<CharacterEntry>,
    selected_id: Option<u64>,
    filter: Category,
    mode: Mode,
    /// Art level shown in Art mode (1..=5)
    art_level: usize,
    /// Animation button shown in Spine mode (1..=3)
    anim_slot: usize,
    log_messages: Vec<String>,
    base_dir: PathBuf,

    // Textures
    ui_cache: HashMap<String, Option<LoadedTexture>>,
    /// UI sprites that could not be found on disk or inside the executable
    missing_assets: Vec<String>,
    /// files already reported as missing (so the log is not flooded)
    reported_missing: HashSet<String>,
    /// time (egui seconds) the Profile pop-up was opened; None = closed
    profile_popup_opened: Option<f64>,
    /// set when gallery_index.json is missing / unusable (shown as an error box)
    index_error: Option<String>,
    thumb_cache: HashMap<String, Option<LoadedTexture>>,
    art_cache: HashMap<String, Option<LoadedTexture>>,
    thumb_loads_this_frame: usize,

    // Art click feedback
    click_until: Option<Instant>,

    // Spine runtime
    active_spine_id: Option<u64>,
    spine_instance: Option<SpineInstance>,
    last_frame_time: Instant,

    // Camera (zoom + pan) — shared for both Art and Spine modes
    cam_zoom: f32,
    cam_offset: Vec2,

    // Misc UI
    toast: Option<(String, Instant)>,

    // Audio hooks (silent for now)
    pub audio: AudioManager,
}

impl MoeGalleryApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let (base_dir, root_log) = assets::resolve_base_dir();
        let gallery = load_gallery(&base_dir);
        let characters = gallery.characters;
        let mut load_log = gallery.log;
        for l in root_log.into_iter().rev() {
            load_log.insert(0, l);
        }

        let mut app = Self {
            characters,
            selected_id: None,
            filter: Category::Event,
            mode: Mode::Art,
            art_level: 1,
            anim_slot: 1,
            log_messages: load_log,
            base_dir,
            ui_cache: HashMap::new(),
            missing_assets: Vec::new(),
            reported_missing: HashSet::new(),
            profile_popup_opened: None,
            index_error: gallery.error,
            thumb_cache: HashMap::new(),
            art_cache: HashMap::new(),
            thumb_loads_this_frame: 0,
            click_until: None,
            active_spine_id: None,
            spine_instance: None,
            last_frame_time: Instant::now(),
            cam_zoom: 1.0,
            cam_offset: Vec2::ZERO,
            toast: None,
            audio: AudioManager::new(),
        };

        setup_fonts(&cc.egui_ctx, &app.base_dir);
        app.setup_theme(&cc.egui_ctx);
        app.preload_ui_assets(&cc.egui_ctx);
        app.log("Moe Gallery Native Client initialized.");
        let (audio_base, audio_cfg) = (app.base_dir.clone(), gallery.audio);
        app.audio.configure(audio_base, audio_cfg);
        app.audio.emit(UiEvent::AppStarted);

        // Start on the Event tab (like the prototype); fall back to whichever tab has characters.
        let first = app
            .characters
            .iter()
            .find(|c| c.category == app.filter)
            .or_else(|| app.characters.first())
            .map(|c| (c.id, c.category));
        if let Some((id, cat)) = first {
            app.filter = cat;
            app.select_character(id);
        }

        app
    }

    // -----------------------------------------------------------------------
    // Logging
    // -----------------------------------------------------------------------

    fn log(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        println!("[LOG] {}", text);
        self.log_messages.push(text);
    }

    fn copy_log_to_clipboard(&mut self) {
        let text = self.log_messages.join("\n");
        match Clipboard::new() {
            Ok(mut cb) => match cb.set_text(text) {
                Ok(_) => self.show_toast("Log copied to clipboard"),
                Err(e) => self.log(format!("Failed to copy: {}", e)),
            },
            Err(e) => self.log(format!("Clipboard unavailable: {}", e)),
        }
    }

    fn show_toast(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }

    // -----------------------------------------------------------------------
    // Theme
    // -----------------------------------------------------------------------

    fn setup_theme(&self, ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::TRANSPARENT;
        visuals.window_fill = Color32::from_rgb(0x15, 0x11, 0x1f);
        visuals.widgets.noninteractive.fg_stroke.color = Color32::WHITE;
        visuals.selection.bg_fill = Color32::from_rgb(0xe8, 0x3e, 0x93);
        ctx.set_visuals(visuals);
    }

    // -----------------------------------------------------------------------
    // Texture access
    // -----------------------------------------------------------------------

    fn ui_tex(&mut self, ctx: &egui::Context, file: &str) -> Option<LoadedTexture> {
        if let Some(c) = self.ui_cache.get(file) {
            return c.clone();
        }
        let loaded = match assets::load_bytes(&self.base_dir, file) {
            Some((bytes, _src)) => decode_texture_bytes(ctx, &format!("ui_{}", file), &bytes, false).ok(),
            None => None,
        };
        self.ui_cache.insert(file.to_string(), loaded.clone());
        loaded
    }

    /// Loads every UI sprite once at start-up and reports what is missing (log + on-screen note).
    fn preload_ui_assets(&mut self, ctx: &egui::Context) {
        let mut disk = 0;
        let mut embedded = 0;
        let mut missing = Vec::new();
        for file in assets::UI_ASSET_FILES {
            let src = assets::load_bytes(&self.base_dir, file).map(|(_, s)| s);
            match src {
                Some(assets::Source::Disk) => disk += 1,
                Some(assets::Source::Embedded) => embedded += 1,
                None => missing.push(file.to_string()),
            }
            let _ = self.ui_tex(ctx, file);
        }
        // the tab sprite may also be called btn_MoetanGroup_2.png
        if missing.iter().any(|m| m == "btn_MoetanGroup.png")
            && assets::load_bytes(&self.base_dir, "btn_MoetanGroup_2.png").is_some()
        {
            missing.retain(|m| m != "btn_MoetanGroup.png");
        }
        let total = assets::UI_ASSET_FILES.len();
        self.log(format!(
            "UI assets: {}/{} found ({} from {}/ui_assets, {} embedded in the program)",
            total - missing.len(),
            total,
            disk,
            self.base_dir.display(),
            embedded
        ));
        if !missing.is_empty() {
            self.log(format!("UI assets MISSING: {}", missing.join(", ")));
        }
        self.missing_assets = missing;
    }

    /// First existing sprite of several candidate file names.
    fn ui_tex_any(&mut self, ctx: &egui::Context, files: &[&str]) -> Option<LoadedTexture> {
        for f in files {
            if let Some(t) = self.ui_tex(ctx, f) {
                return Some(t);
            }
        }
        None
    }

    /// Thumbnail picture. `value` comes from gallery_index.json: a path relative to the project
    /// ("thm/Free/boss_001_thm.png"), with or without a leading slash, or a bare file name.
    fn thumb_tex(&mut self, ctx: &egui::Context, value: &str) -> Option<LoadedTexture> {
        let path = resolve_index_path(&self.base_dir, THM_DIR, value);
        let key = path.to_string_lossy().to_string();
        if let Some(c) = self.thumb_cache.get(&key) {
            return c.clone();
        }
        if self.thumb_loads_this_frame >= MAX_THUMB_LOADS_PER_FRAME {
            ctx.request_repaint();
            return None;
        }
        self.thumb_loads_this_frame += 1;
        let loaded = self.load_file_tex(ctx, "thm", &path);
        self.thumb_cache.insert(key, loaded.clone());
        loaded
    }

    /// Token picture (gallery_index.json value, same path rules as thumbnails).
    fn token_tex(&mut self, ctx: &egui::Context, value: &str) -> Option<LoadedTexture> {
        let path = resolve_index_path(&self.base_dir, TOKEN_DIR, value);
        let key = path.to_string_lossy().to_string();
        if let Some(c) = self.thumb_cache.get(&key) {
            return c.clone();
        }
        let loaded = self.load_file_tex(ctx, "token", &path);
        self.thumb_cache.insert(key, loaded.clone());
        loaded
    }

    /// Path relative to the project folder (shorter error boxes).
    fn short_path(&self, p: &Path) -> String {
        p.strip_prefix(&self.base_dir).unwrap_or(p).display().to_string().replace('\\', "/")
    }

    /// Reads + decodes one picture; a missing / broken file is logged once.
    fn load_file_tex(&mut self, ctx: &egui::Context, kind: &str, path: &Path) -> Option<LoadedTexture> {
        let name = format!("{}_{}", kind, path.display());
        match decode_texture(ctx, &name, path, false) {
            Ok(t) => Some(t),
            Err(e) => {
                if self.reported_missing.insert(path.to_string_lossy().to_string()) {
                    self.log(format!("MISSING {} picture: {}", kind, e));
                }
                None
            }
        }
    }

    fn art_tex(&mut self, ctx: &egui::Context, folder: &str, file: &str) -> Option<LoadedTexture> {
        let key = format!("{}/{}", folder, file);
        if let Some(c) = self.art_cache.get(&key) {
            return c.clone();
        }
        let path = self.base_dir.join(ART_DIR).join(folder).join(file);
        let loaded = self.load_file_tex_alpha(ctx, &key, &path);
        self.art_cache.insert(key, loaded.clone());
        loaded
    }

    fn load_file_tex_alpha(&mut self, ctx: &egui::Context, key: &str, path: &Path) -> Option<LoadedTexture> {
        match decode_texture(ctx, &format!("art_{}", key), path, true) {
            Ok(t) => Some(t),
            Err(e) => {
                if self.reported_missing.insert(path.to_string_lossy().to_string()) {
                    self.log(format!("MISSING art picture: {}", e));
                }
                None
            }
        }
    }

    // -----------------------------------------------------------------------
    // Character Selection
    // -----------------------------------------------------------------------

    fn select_character(&mut self, id: u64) {
        self.selected_id = Some(id);
        // Always start on Art level 1 when selecting a new character
        self.mode = Mode::Art;
        self.anim_slot = 1;
        self.click_until = None;
        self.reset_camera();
        // Art pictures only matter for the current character
        self.art_cache.clear();
        // Spine data only for the current character
        if self.active_spine_id != Some(id) {
            self.spine_instance = None;
            self.active_spine_id = None;
        }

        if let Some(entry) = self.characters.iter().find(|c| c.id == id).cloned() {
            self.art_level = entry.art_info.levels.first().map(|l| l.level).unwrap_or(1);
            self.log(format!("Selected: {} (ID: {})", entry.name, id));
        }
        self.audio.emit(UiEvent::CharacterSelected { id });
        let voice_folder = self.characters.iter().find(|c| c.id == id).and_then(|c| c.audio_folder.clone());
        self.audio.set_character_voices(id, voice_folder.as_deref());
    }

    fn selected_entry(&self) -> Option<CharacterEntry> {
        self.selected_id
            .and_then(|id| self.characters.iter().find(|c| c.id == id).cloned())
    }

    fn set_art_level(&mut self, level: usize) {
        self.mode = Mode::Art;
        self.art_level = level;
        self.click_until = None;
        self.reset_camera();
        if let Some(id) = self.selected_id {
            self.audio.emit(UiEvent::ArtLevelSelected { id, level });
        }
    }

    // -----------------------------------------------------------------------
    // Camera Controls
    // -----------------------------------------------------------------------

    fn reset_camera(&mut self) {
        self.cam_zoom = 1.0;
        self.cam_offset = Vec2::ZERO;
    }

    fn adjust_zoom(&mut self, factor: f32) {
        self.cam_zoom = (self.cam_zoom * factor).clamp(ZOOM_MIN, ZOOM_MAX);
    }

    // -----------------------------------------------------------------------
    // Spine Runtime
    // -----------------------------------------------------------------------

    fn load_spine_character(&mut self, entry: &CharacterEntry, ctx: &egui::Context) -> bool {
        if self.active_spine_id == Some(entry.id) && self.spine_instance.is_some() {
            return true;
        }

        let sm = match entry.spine_meta {
            Some(ref s) => s,
            None => {
                self.spine_instance = None;
                self.active_spine_id = None;
                return false;
            }
        };

        let folder_path = self.base_dir.join(SPINE_DIR).join(&sm.folder);

        let skel_str = match std::fs::read_to_string(folder_path.join(&sm.skeleton)) {
            Ok(s) => s,
            Err(e) => {
                self.log(format!("Cannot read skeleton: {}", e));
                self.spine_instance = None;
                self.active_spine_id = None;
                return false;
            }
        };

        let atlas_str = match std::fs::read_to_string(folder_path.join(&sm.atlas)) {
            Ok(s) => s,
            Err(e) => {
                self.log(format!("Cannot read atlas: {}", e));
                self.spine_instance = None;
                self.active_spine_id = None;
                return false;
            }
        };

        let atlas = SpineAtlas::parse(&atlas_str);
        let skeleton = match SpineSkeleton::parse(&skel_str) {
            Some(s) => s,
            None => {
                self.log("Failed to parse Spine skeleton.");
                self.spine_instance = None;
                self.active_spine_id = None;
                return false;
            }
        };

        // Atlas files often omit `pma: true` even when textures are premultiplied.
        let has_pma = true;

        let mut textures = HashMap::new();
        for page in &atlas.pages {
            let tex_path = folder_path.join(&page.name);
            if let Ok(img) = image::open(&tex_path) {
                let size = [img.width() as usize, img.height() as usize];
                let rgba = img.to_rgba8();
                let pixels = rgba.into_raw();
                let color_image = crate::spine::atlas_page_color_image(
                    size,
                    &pixels,
                    has_pma,
                );
                let handle = ctx.load_texture(
                    format!("{}_{}", sm.folder, page.name),
                    color_image,
                    TextureOptions::LINEAR,
                );
                textures.insert(page.name.clone(), handle);
            }
        }

        self.log(format!(
            "Loaded Spine [{}] ({}): {} page(s), has_pma={}",
            entry.name,
            sm.folder,
            textures.len(),
            has_pma
        ));

        let instance = SpineInstance::new(skeleton, atlas, textures);
        self.active_spine_id = Some(entry.id);
        self.spine_instance = Some(instance);
        true
    }

    /// Animation name for a left-strip slot (1..=3): the one containing `lv<slot>`.
    fn animation_for_slot(anims: &[String], slot: usize) -> Option<String> {
        let re = Regex::new(&format!(r"(?i)lv{}", slot)).ok();
        anims
            .iter()
            .find(|nm| re.as_ref().map_or(false, |r| r.is_match(nm)))
            .or_else(|| {
                if slot == 1 {
                    let re_fallback = Regex::new(r"(?i)lv1|idle|loop|stand").ok();
                    anims
                        .iter()
                        .find(|nm| re_fallback.as_ref().map_or(false, |r| r.is_match(nm)))
                        .or_else(|| anims.first())
                } else {
                    None
                }
            })
            .cloned()
    }

    fn play_animation_slot(&mut self, slot: usize, ctx: &egui::Context) {
        let entry = match self.selected_entry() {
            Some(e) => e,
            None => return,
        };
        let name = match Self::animation_for_slot(&entry.animations, slot) {
            Some(n) => n,
            None => return,
        };
        if !self.load_spine_character(&entry, ctx) {
            return;
        }
        self.mode = Mode::Spine;
        self.anim_slot = slot;
        self.reset_camera();
        if let Some(ref mut inst) = self.spine_instance {
            inst.set_animation(&name);
        }
        self.log(format!("Playing animation: {}", name));
        self.audio.emit(UiEvent::AnimationSelected { id: entry.id, slot, name });
    }

    // -----------------------------------------------------------------------
    // Background
    // -----------------------------------------------------------------------

    fn paint_background(&mut self, ctx: &egui::Context) {
        let screen = ctx.screen_rect();
        let painter = ctx.layer_painter(egui::LayerId::background());
        match self.ui_tex(ctx, "rubbing_bg.png") {
            Some(t) => paint_image(&painter, &t, screen, Color32::WHITE),
            // no own artwork: plain dark red + the warning note at the top of the stage
            None => {
                painter.rect_filled(screen, 0.0, Color32::from_rgb(0x3a, 0x0a, 0x14));
            }
        }
    }

    // -----------------------------------------------------------------------
    // Sidebar
    // -----------------------------------------------------------------------

    fn draw_sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let modal = self.profile_popup_opened.is_some();
        let panel = ui.max_rect();
        // my-1.5 ml-1.5 (6px) rounded-xl, 2.5px white border
        let book = Rect::from_min_max(
            Pos2::new(panel.left() + 6.0, panel.top() + 6.0),
            Pos2::new(panel.right(), panel.bottom() - 6.0),
        );
        let painter = ui.painter().clone();
        painter.rect_filled(book.translate(Vec2::new(0.0, 3.0)).expand(2.0), 14.0, Color32::from_black_alpha(70));
        painter.rect_filled(book.expand(2.5), 14.0, white_a(245));
        match self.ui_tex(ctx, "bg-moe-book.png") {
            Some(t) => {
                // Measured from the game screenshot: ~109% of the sidebar width,
                // centred horizontally and anchored to the bottom edge.
                let aspect = t.size.y / t.size.x.max(1.0);
                let w = (book.width() * BOOK_BG_WIDTH_FACTOR).max(book.height() / aspect);
                let h = w * aspect;
                let x = book.center().x - w / 2.0;
                let y = book.bottom() + book.width() * BOOK_BG_BOTTOM_OVERHANG - h;
                paint_image(
                    &painter.with_clip_rect(book),
                    &t,
                    Rect::from_min_size(Pos2::new(x, y), Vec2::new(w, h)),
                    Color32::WHITE,
                );
            }
            None => paint_missing(&painter, book, "bg-moe-book.png"),
        }

        let inner = book.shrink2(Vec2::new(8.0, 8.0));
        ui.allocate_ui_at_rect(inner, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);

            // ---- tabs ----
            let tab_w = (ui.available_width() - 12.0) / 3.0;
            let tabs = [
                (Category::Free, "menu_Free.png"),
                (Category::Event, "menu_Event.png"),
                (Category::Premium, "menu_Premium.png"),
            ];
            ui.horizontal(|ui| {
                for (cat, icon) in tabs {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(tab_w, 44.0), Sense::click());
                    let active = self.filter == cat;
                    let tint = if active {
                        Color32::from_gray(140)
                    } else if resp.hovered() {
                        Color32::from_gray(255)
                    } else {
                        Color32::from_gray(235)
                    };
                    let p = ui.painter_at(rect.expand(1.0));
                    let rect = if active {
                        Rect::from_center_size(rect.center() + Vec2::new(0.0, 1.0), rect.size() * 0.98)
                    } else if resp.hovered() {
                        rect.translate(Vec2::new(0.0, -1.0))
                    } else {
                        rect
                    };
                    match self.ui_tex_any(ctx, &["btn_MoetanGroup_2.png", "btn_MoetanGroup.png"]) {
                        Some(t) => paint_image(&p, &t, rect, tint),
                        None => paint_missing(&p, rect, "btn_MoetanGroup.png"),
                    }
                    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(32.0));
                    match self.ui_tex(ctx, icon) {
                        Some(t) => paint_image(&p, &t, icon_rect, Color32::WHITE),
                        None => paint_missing(&p, icon_rect, icon),
                    }
                    if resp.clicked() && !modal && self.filter != cat {
                        self.filter = cat;
                        self.audio.emit(UiEvent::GalleryTabChanged);
                    }
                }
            });

            // ---- collection counter ----
            let in_tab = self.characters.iter().filter(|c| c.category == self.filter).count();
            let (brect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width() - 6.0, 32.0), Sense::hover());
            let bp = ui.painter_at(brect);
            paint_gradient_rounded(&bp, brect, 6.0, rgb(0xff3d9e), rgb(0xe11d82));
            // 2px borders: light top, dark bottom
            let top_line = Rect::from_min_size(Pos2::new(brect.left() + 4.0, brect.top()), Vec2::new(brect.width() - 8.0, 2.0));
            let bot_line = Rect::from_min_size(Pos2::new(brect.left() + 4.0, brect.bottom() - 2.0), Vec2::new(brect.width() - 8.0, 2.0));
            bp.rect_filled(top_line, 1.0, rgb(0xff99cc));
            bp.rect_filled(bot_line, 1.0, rgb(0x9e0b56));
            let shadow = Color32::from_rgba_premultiplied(60, 0, 30, 217);
            for (txt, pos, anchor, size) in [
                ("Collection :".to_string(), Pos2::new(brect.left() + 12.0, brect.center().y), Align2::LEFT_CENTER, 13.0),
                (format!("{} / {}", in_tab, in_tab), Pos2::new(brect.right() - 12.0, brect.center().y), Align2::RIGHT_CENTER, 14.0),
            ] {
                bp.text(pos + Vec2::new(0.0, 1.0), anchor, &txt, bold_font(size), shadow);
                bp.text(pos, anchor, &txt, bold_font(size), Color32::WHITE);
            }

            // ---- grid ----
            let cards: Vec<CardData> = self
                .characters
                .iter()
                .filter(|c| c.category == self.filter)
                .map(|c| CardData {
                    id: c.id,
                    name: c.name.clone(),
                    thumb_file: c.thumb_file.clone(),
                })
                .collect();

            let gap = 4.0;
            ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
            let card_w = ((ui.available_width() - 14.0 - gap * 2.0) / 3.0).floor().max(40.0);
            let card_h = (card_w / THUMB_ASPECT).round();
            let rows = (cards.len() + 2) / 3;

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show_rows(ui, card_h, rows, |ui, range| {
                    for row in range {
                        ui.horizontal(|ui| {
                            for card in cards.iter().skip(row * 3).take(3) {
                                let selected = self.selected_id == Some(card.id);
                                if self.draw_card(ui, ctx, card, Vec2::new(card_w, card_h), selected) && !modal {
                                    self.select_character(card.id);
                                }
                            }
                        });
                    }
                });
        });
    }

    /// One thumbnail card. Returns true when clicked.
    fn draw_card(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        card: &CardData,
        size: Vec2,
        selected: bool,
    ) -> bool {
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return resp.clicked();
        }
        let painter = ui.painter_at(rect);

        // z0: card background
        let bg_file = if selected { "gallery_thm_bg_select_1.png" } else { "gallery_thm_bg.png" };
        match self.ui_tex(ctx, bg_file) {
            Some(t) => paint_image(&painter, &t, rect, Color32::WHITE),
            None => paint_missing(&painter, rect, bg_file),
        }

        // z10: portrait (2px border, 18px bottom margin)
        let inner = Rect::from_min_max(
            Pos2::new(rect.left() + 2.0, rect.top() + 2.0),
            Pos2::new(rect.right() - 2.0, rect.bottom() - 18.0),
        );
        let thumb = match card.thumb_file {
            Some(ref f) => self.thumb_tex(ctx, f),
            None => None,
        };
        match thumb {
            Some(t) => paint_image_cover_top(&painter.with_clip_rect(inner), &t, inner),
            None => {
                let what = match card.thumb_file {
                    Some(ref f) => self.short_path(&resolve_index_path(&self.base_dir, THM_DIR, f)),
                    None => format!("no thumbnail listed for id {}", card.id),
                };
                paint_missing(&painter, inner, &what);
            }
        }

        // z15: gold selection frame
        if selected {
            match self.ui_tex(ctx, "gallery_thm_bg_select_2.png") {
                Some(t) => paint_image(&painter, &t, rect, Color32::WHITE),
                None => paint_missing(&painter, rect, "gallery_thm_bg_select_2.png"),
            }
        }

        // z20: roman numeral + stars
        paint_roman(&painter, Pos2::new(rect.left() + 6.0, rect.bottom() - 1.0), &roman_numeral(DISPLAY_TIER));
        let star_tex = self.ui_tex(ctx, "gallery_thm_star_on.png");
        let mut x = rect.right() - 6.0 - THUMB_STAR_SIZE;
        for _ in 0..DISPLAY_STARS {
            let r = Rect::from_min_size(
                Pos2::new(x, rect.bottom() - 4.0 - THUMB_STAR_SIZE),
                Vec2::splat(THUMB_STAR_SIZE),
            );
            match star_tex {
                Some(ref t) => paint_image(&painter, t, r, Color32::WHITE),
                None => paint_missing(&painter, r, "gallery_thm_star_on.png"),
            }
            x -= THUMB_STAR_SIZE + 1.0;
        }

        resp.on_hover_text(&card.name).clicked()
    }

    // -----------------------------------------------------------------------
    // Stage (art / spine) + overlays
    // -----------------------------------------------------------------------
    fn draw_stage(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let stage = ui.max_rect();
        let entry = self.selected_entry();

        // --- stage interaction (pan / zoom / click) ---
        let modal = self.profile_popup_opened.is_some();
        let resp = ui.interact(stage, Id::new("stage_area"), Sense::click_and_drag());
        if resp.dragged() && !modal {
            self.cam_offset += resp.drag_delta();
        }
        if resp.hovered() && !modal {
            let (smooth, raw, pinch) = ctx.input(|i| (i.smooth_scroll_delta.y, i.raw_scroll_delta.y, i.zoom_delta()));
            let scroll = if smooth.abs() > 0.001 { smooth } else { raw };
            if scroll.abs() > 0.001 {
                self.adjust_zoom((scroll * 0.004).exp());
            } else if (pinch - 1.0).abs() > 0.001 {
                self.adjust_zoom(pinch);
            }
        }

        // ambient bokeh
        let painter = ui.painter().with_clip_rect(stage);
        painter.circle_filled(Pos2::new(stage.left() + stage.width() * 0.22, stage.top() + stage.height() * 0.12 + 72.0), 72.0, white_a(9));
        painter.circle_filled(Pos2::new(stage.right() - stage.width() * 0.25, stage.top() + stage.height() * 0.38), 96.0, Color32::from_rgba_premultiplied(12, 9, 10, 12));
        painter.circle_filled(Pos2::new(stage.left() + stage.width() * 0.35, stage.bottom() - stage.height() * 0.20), 80.0, Color32::from_rgba_premultiplied(8, 7, 6, 8));

        // rig box: 92% width (max 740), 96% height, centred
        let rig_w = (stage.width() * 0.92).min(740.0);
        let rig_h = stage.height() * 0.96;
        let rig = Rect::from_center_size(stage.center(), Vec2::new(rig_w, rig_h));

        if let Some(ref entry) = entry {
            match self.mode {
                Mode::Art => self.draw_art(ui, ctx, &resp, stage, rig, entry),
                Mode::Spine => {
                    if resp.clicked() && !modal {
                        self.audio.play_random_click();
                    }
                    if let Some(ref inst) = self.spine_instance {
                        inst.render_fit(ui, rig, stage, self.cam_zoom, self.cam_offset);
                    } else {
                        painter.text(
                            stage.center(),
                            Align2::CENTER_CENTER,
                            "No Spine animation data available",
                            FontId::proportional(16.0),
                            white_a(200),
                        );
                    }
                }
            }
        } else {
            painter.text(
                stage.center(),
                Align2::CENTER_CENTER,
                "Pick a character from the list",
                FontId::proportional(16.0),
                white_a(200),
            );
        }

        self.draw_left_strip(ui, ctx, stage, entry.as_ref());
        self.draw_right_strip(ui, ctx, stage, entry.as_ref());
        self.draw_hud(ui, ctx, stage, entry.as_ref());
        self.draw_top_buttons(ui, ctx, stage);
        self.draw_toast(ui, stage);
        self.draw_asset_warning(ui, stage);
        self.draw_index_error(ui, stage);
    }

    fn draw_art(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        stage_resp: &egui::Response,
        stage: Rect,
        rig: Rect,
        entry: &CharacterEntry,
    ) {
        let painter = ui.painter().with_clip_rect(stage);
        let folder = match entry.art_folder {
            Some(ref f) => f.clone(),
            None => {
                paint_missing(&painter, rig.shrink(rig.width() * 0.2), "no art listed for this character");
                return;
            }
        };

        let level = self.art_level;
        let (base_file, click_file) = match entry.art_info.level(level) {
            Some(l) => (l.base.clone(), l.click.clone()),
            None => (format!("L{}.png", level), Some(format!("L{}_c.png", level))),
        };

        let base = self.art_tex(ctx, &folder, &base_file);
        let click = match click_file {
            Some(ref f) => self.art_tex(ctx, &folder, f),
            None => None,
        };

        let base = match base {
            Some(b) => b,
            None => {
                let what = format!("{}/{}/{}", ART_DIR.trim_start_matches("./"), folder, base_file);
                let box_rect = contain_rect(rig, Vec2::new(1092.0, 1400.0));
                paint_missing(&painter, box_rect, &what);
                return;
            }
        };

        // click picture is shown for a short time
        let flashing = self.click_until.map_or(false, |t| Instant::now() < t);
        if let Some(t) = self.click_until {
            if Instant::now() >= t {
                self.click_until = None;
            } else {
                ctx.request_repaint_after(t - Instant::now());
            }
        }
        let shown = if flashing { click.as_ref().unwrap_or(&base) } else { &base };

        // fixed canvas so base / click pictures never jump around
        let canvas = entry
            .art_info
            .canvas
            .map(|c| Vec2::new(c[0], c[1]))
            .unwrap_or(base.size);
        let fit = contain_rect(rig, canvas);
        let draw_rect = Rect::from_center_size(
            fit.center() + self.cam_offset,
            fit.size() * self.cam_zoom,
        );
        painter.image(
            shown.handle.id(),
            draw_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );

        // click on the picture (ignore transparent pixels)
        if stage_resp.clicked() && self.profile_popup_opened.is_none() {
            if let Some(pos) = stage_resp.interact_pointer_pos() {
                if draw_rect.contains(pos) {
                    let u = (pos.x - draw_rect.left()) / draw_rect.width();
                    let v = (pos.y - draw_rect.top()) / draw_rect.height();
                    let opaque = match base.alpha {
                        Some(ref a) => {
                            let x = ((u * base.px[0] as f32) as usize).min(base.px[0].saturating_sub(1));
                            let y = ((v * base.px[1] as f32) as usize).min(base.px[1].saturating_sub(1));
                            a.get(y * base.px[0] + x).copied().unwrap_or(255) > 16
                        }
                        None => true,
                    };
                    if opaque && click.is_some() {
                        self.click_until = Some(Instant::now() + CLICK_FLASH);
                        ctx.request_repaint();
                        self.audio.art_clicked(entry.id, level);
                    }
                }
            }
        }
    }

    // -----------------------------------------------------------------------
    // Round sprite button used by both strips
    // -----------------------------------------------------------------------

    #[allow(clippy::too_many_arguments)]
    fn sprite_button(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        id: &str,
        center: Pos2,
        size: f32,
        active: bool,
        enabled: bool,
        norm_file: &str,
        act_file: &str,
    ) -> bool {
        let base_rect = Rect::from_center_size(center, Vec2::splat(size));
        let resp = ui.interact(base_rect, Id::new(id), if enabled { Sense::click() } else { Sense::hover() });
        let scale = if active { 1.13 } else if resp.hovered() && enabled { 1.08 } else { 1.0 };
        let rect = Rect::from_center_size(center, Vec2::splat(size * scale));
        let painter = ui.painter().clone();
        let tint = if enabled { Color32::WHITE } else { white_a(90) };

        let file = if active { act_file } else { norm_file };
        match self.ui_tex(ctx, file) {
            // the sprites already contain their own glow, so no extra halo
            Some(t) => paint_image(&painter, &t, contain_rect(rect, t.size), tint),
            None => paint_missing(&painter, rect, file),
        }
        enabled && resp.clicked() && self.profile_popup_opened.is_none()
    }

    // -----------------------------------------------------------------------
    // Left strip: MT token + animation buttons
    // -----------------------------------------------------------------------

    fn draw_left_strip(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        stage: Rect,
        entry: Option<&CharacterEntry>,
    ) {
        let pad_x = 6.0;
        let pad_y = 10.0;
        let token = 48.0;
        let gap = 8.0;
        let n = 3;
        let height = pad_y * 2.0 + token + 2.0 + 1.0 + gap + n as f32 * EX_BTN_SIZE + (n as f32 - 1.0) * gap;
        let width = token + pad_x * 2.0;
        let strip = Rect::from_min_size(
            Pos2::new(stage.left() + 8.0, stage.center().y - height / 2.0),
            Vec2::new(width, height),
        );
        let painter = ui.painter().clone();
        painter.rect_filled(strip.expand(1.0), 13.0, white_a(51));
        painter.rect_filled(strip, 12.0, Color32::from_black_alpha(115));

        // MT token
        let cx = strip.center().x;
        let mut y = strip.top() + pad_y;
        let token_rect = Rect::from_min_size(Pos2::new(cx - token / 2.0, y), Vec2::splat(token));
        let token_value = entry.and_then(|e| e.token_file.clone());
        let token_tex = match token_value {
            Some(ref f) => self.token_tex(ctx, f),
            None => None,
        };
        match token_tex {
            Some(t) => paint_image(&painter, &t, contain_rect(token_rect, t.size), Color32::WHITE),
            None => {
                let what = match token_value {
                    Some(ref f) => self.short_path(&resolve_index_path(&self.base_dir, TOKEN_DIR, f)),
                    None => "no token listed".to_string(),
                };
                paint_missing(&painter, token_rect, &what);
            }
        }
        y += token + 2.0;
        painter.rect_filled(
            Rect::from_min_size(Pos2::new(cx - 14.0, y), Vec2::new(28.0, 1.0)),
            0.0,
            white_a(64),
        );
        y += 1.0 + gap;

        let anims: Vec<String> = entry.map(|e| e.animations.clone()).unwrap_or_default();
        let has_spine = entry.map_or(false, |e| e.spine_meta.is_some());
        let mut clicked_slot = None;
        // top button = animation 3, bottom = animation 1
        for slot in (1..=n).rev() {
            let center = Pos2::new(cx, y + EX_BTN_SIZE / 2.0);
            let enabled = has_spine && Self::animation_for_slot(&anims, slot).is_some();
            let active = self.mode == Mode::Spine && self.anim_slot == slot;
            if self.sprite_button(
                ui,
                ctx,
                &format!("anim_btn_{}", slot),
                center,
                EX_BTN_SIZE,
                active,
                enabled,
                &format!("btn_extra_lv_norm_{}.png", slot),
                &format!("btn_extra_lv_act_{}.png", slot),
            ) {
                clicked_slot = Some(slot);
            }
            y += EX_BTN_SIZE + gap;
        }
        if let Some(slot) = clicked_slot {
            self.play_animation_slot(slot, ctx);
        }
    }

    // -----------------------------------------------------------------------
    // Right strip: zoom slider + art level buttons
    // -----------------------------------------------------------------------

    fn draw_right_strip(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        stage: Rect,
        entry: Option<&CharacterEntry>,
    ) {
        let top = stage.top() + stage.height() * 0.15;
        let bottom = stage.bottom() - stage.height() * 0.14;
        let cx = stage.right() - 14.0 - LV_BTN_SIZE / 2.0;
        let painter = ui.painter().clone();

        // ---- zoom group ----
        let mut y = top;
        let small = 20.0;
        let zoom_btn = |ui: &mut egui::Ui, painter: &egui::Painter, id: &str, center: Pos2, label: &str| -> bool {
            let rect = Rect::from_center_size(center, Vec2::splat(small));
            let resp = ui.interact(rect, Id::new(id), Sense::click());
            painter.circle_filled(center, small / 2.0 + 1.0, rgb(0xf0a8cc));
            painter.circle_filled(center, small / 2.0, if resp.hovered() { rgb(0xffe4f0) } else { Color32::WHITE });
            text_bold(painter, center, Align2::CENTER_CENTER, label, FontId::proportional(12.0), rgb(0x6a1b4d));
            resp.clicked()
        };

        let modal = self.profile_popup_opened.is_some();
        if zoom_btn(ui, &painter, "zoom_plus", Pos2::new(cx, y + small / 2.0), "+") && !modal {
            self.adjust_zoom(1.15);
        }
        y += small + 4.0;

        let track_h = 96.0;
        let track = Rect::from_min_size(Pos2::new(cx - 4.0, y), Vec2::new(8.0, track_h));
        let track_hit = track.expand2(Vec2::new(8.0, 6.0));
        let track_resp = ui.interact(track_hit, Id::new("zoom_track"), Sense::click_and_drag());
        if (track_resp.dragged() || track_resp.clicked()) && !modal {
            if let Some(p) = track_resp.interact_pointer_pos() {
                let ratio = 1.0 - ((p.y - track.top()) / track.height()).clamp(0.0, 1.0);
                self.cam_zoom = SLIDER_ZOOM_MIN + ratio * (SLIDER_ZOOM_MAX - SLIDER_ZOOM_MIN);
            }
        }
        let pct = ((self.cam_zoom - SLIDER_ZOOM_MIN) / (SLIDER_ZOOM_MAX - SLIDER_ZOOM_MIN)).clamp(0.0, 1.0);
        painter.rect_filled(track.expand(1.0), 5.0, rgb(0x8e2159));
        painter.rect_filled(track, 4.0, white_a(230));
        let fill_h = track.height() * pct;
        if fill_h > 0.5 {
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(track.left(), track.bottom() - fill_h), track.right_bottom()),
                4.0,
                rgb(0xff3d9e),
            );
        }
        let thumb_c = Pos2::new(cx, track.bottom() - fill_h);
        painter.circle_filled(thumb_c, 8.0, Color32::WHITE);
        painter.circle_filled(thumb_c, 6.0, rgb(0xff3d9e));
        y += track_h + 4.0;

        if zoom_btn(ui, &painter, "zoom_minus", Pos2::new(cx, y + small / 2.0), "−") && !modal {
            self.adjust_zoom(1.0 / 1.15);
        }
        y += small + 4.0;

        // Default button (green pill)
        let def_rect = Rect::from_center_size(Pos2::new(cx, y + 11.0), Vec2::new(56.0, 22.0));
        let def_resp = ui.interact(def_rect, Id::new("zoom_default"), Sense::click());
        painter.rect_filled(def_rect.expand(1.5), 11.0, Color32::WHITE);
        let (g1, g2) = if def_resp.hovered() { (rgb(0x80e854), rgb(0x4cae26)) } else { (rgb(0x6fd943), rgb(0x419e1e)) };
        paint_gradient_rounded(&painter, def_rect, 11.0, g1, g2);
        text_bold(&painter, def_rect.center(), Align2::CENTER_CENTER, "Default", FontId::proportional(10.0), Color32::WHITE);
        if def_resp.clicked() && !modal {
            self.reset_camera();
            self.show_toast("Camera reset to Default");
            self.audio.emit(UiEvent::CameraReset);
        }
        y += 22.0;

        // ---- level buttons (LV5 at top, LV1 at bottom), centred in the remaining space ----
        let levels: Vec<usize> = match entry {
            Some(e) if !e.art_info.levels.is_empty() => {
                let mut l: Vec<usize> = e.art_info.levels.iter().map(|l| l.level).collect();
                l.sort_unstable_by(|a, b| b.cmp(a));
                l
            }
            _ => vec![5, 4, 3, 2, 1],
        };
        let has_art = entry.map_or(false, |e| e.art_folder.is_some());
        let gap = 6.0;
        let avail = (bottom - y - 8.0).max(60.0);
        let want = levels.len() as f32 * LV_BTN_SIZE + (levels.len() as f32 - 1.0) * gap;
        let scale = (avail / want).min(1.0);
        let btn = LV_BTN_SIZE * scale;
        let total = levels.len() as f32 * btn + (levels.len() as f32 - 1.0) * gap * scale;
        let mut ly = y + 8.0 + ((avail - total) / 2.0).max(0.0);
        let mut clicked_level = None;
        for lv in levels {
            let center = Pos2::new(cx, ly + btn / 2.0);
            let active = self.mode == Mode::Art && self.art_level == lv;
            if self.sprite_button(
                ui,
                ctx,
                &format!("lv_btn_{}", lv),
                center,
                btn,
                active,
                has_art,
                &format!("btn_lv_norm_{}.png", lv),
                &format!("btn_lv_act_{}.png", lv),
            ) {
                clicked_level = Some(lv);
            }
            ly += btn + gap * scale;
        }
        if let Some(lv) = clicked_level {
            self.set_art_level(lv);
        }
    }

    // -----------------------------------------------------------------------
    // Bottom HUD (heart / CP / name / climax / intimacy) — static, only the name changes
    // -----------------------------------------------------------------------

    fn draw_hud(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        stage: Rect,
        entry: Option<&CharacterEntry>,
    ) {
        let w = (stage.width() - 24.0).min(HUD_MAX_WIDTH);
        let hud = Rect::from_min_size(
            Pos2::new(stage.center().x - w / 2.0, stage.bottom() - 8.0 - HUD_HEIGHT),
            Vec2::new(w, HUD_HEIGHT),
        );
        let painter = ui.painter().clone();

        // ---- panel: bottom_panel_bg.png (9-slice) ----
        match self.ui_tex(ctx, "bottom_panel_bg.png") {
            Some(t) => paint_nine_slice(&painter, &t, hud, PANEL_SLICE, Color32::WHITE),
            None => paint_missing(&painter, hud, "bottom_panel_bg.png"),
        }

        // ---- left column: heart + CP pill (untouched) ----
        let col_center_x = hud.left() + 8.0 + (112.0 - 8.0) / 2.0;
        let pill = Rect::from_center_size(
            Pos2::new(col_center_x, hud.bottom() - 6.0 - 10.0),
            Vec2::new(96.0, 20.0),
        );
        let heart = Rect::from_min_size(
            Pos2::new(col_center_x - CP_HEART_W / 2.0, pill.top() - 2.0 - CP_HEART_H),
            Vec2::new(CP_HEART_W, CP_HEART_H),
        );
        match self.ui_tex(ctx, "cp_bar.png") {
            Some(t) => paint_image(&painter, &t, contain_rect(heart, t.size), Color32::WHITE),
            None => paint_missing(&painter, heart, "cp_bar.png"),
        }
        match self.ui_tex(ctx, "cp_value_bg.png") {
            Some(t) => paint_hslice(&painter, &t, [0.0, 0.0, t.size.x, t.size.y], 8.0, pill, Color32::WHITE),
            None => paint_missing(&painter, pill, "cp_value_bg.png"),
        }
        text_outlined(
            &painter,
            pill.center(),
            Align2::CENTER_CENTER,
            HUD_CP_TEXT,
            FontId::proportional(11.0),
            Color32::WHITE,
            rgb(0x5f0030),
            0.6,
        );

        // ---- right column: three capsule rows (bar_bg.png narrowed in Y only) ----
        let left = hud.left() + 112.0 + 4.0;
        let right = hud.right() - 10.0;
        let row = |y0: f32, h: f32| {
            Rect::from_min_max(Pos2::new(left, hud.top() + y0), Pos2::new(right, hud.top() + y0 + h))
        };

        // Row 1: name capsule
        let name_rect = row(6.0, 28.0);
        let name_bg = name_rect.shrink2(Vec2::new(0.0, 3.0));
        match self.ui_tex(ctx, "bar_bg.png") {
            Some(t) => paint_hslice(&painter, &t, BAR_BG_NAME, 12.0, name_bg, Color32::WHITE),
            None => paint_missing(&painter, name_bg, "bar_bg.png"),
        }
        let name = entry.map(|e| e.name.as_str()).unwrap_or("");
        text_bold(
            &painter.with_clip_rect(name_rect.shrink2(Vec2::new(10.0, 0.0))),
            Pos2::new(name_rect.left() + 14.0, name_rect.center().y),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(15.0),
            rgb(0x1f0d16),
        );

        // Row 2: climax bar
        let climax = row(39.0, 18.0);
        let climax_bg = climax.shrink2(Vec2::new(0.0, 2.5));
        match self.ui_tex(ctx, "bar_bg.png") {
            Some(t) => paint_hslice(&painter, &t, BAR_BG_CLIMAX, 6.0, climax_bg, Color32::WHITE),
            None => paint_missing(&painter, climax_bg, "bar_bg.png"),
        }
        let climax_fill = climax.shrink2(Vec2::splat(2.0));
        match self.ui_tex(ctx, "climax_bar.png") {
            Some(t) => paint_hslice(&painter, &t, [0.0, 0.0, t.size.x, t.size.y], 5.0, climax_fill, Color32::WHITE),
            None => paint_missing(&painter, climax_fill, "climax_bar.png"),
        }
        text_outlined(
            &painter,
            climax.center(),
            Align2::CENTER_CENTER,
            "Climax",
            FontId::proportional(11.0),
            Color32::WHITE,
            rgb(0x3a0922),
            1.0,
        );

        // Row 3: intimacy exp bar + MAX stamp
        let exp = row(62.0, 20.0);
        let exp_bg = exp.shrink2(Vec2::new(0.0, 3.0));
        match self.ui_tex(ctx, "bar_bg.png") {
            Some(t) => paint_hslice(&painter, &t, BAR_BG_EXP, 9.0, exp_bg, Color32::WHITE),
            None => paint_missing(&painter, exp_bg, "bar_bg.png"),
        }
        let exp_fill = exp.shrink2(Vec2::splat(1.5));
        match self.ui_tex(ctx, "cp_value_bg.png") {
            Some(t) => paint_hslice(&painter, &t, [0.0, 0.0, t.size.x, t.size.y], 6.0, exp_fill, Color32::WHITE),
            None => paint_missing(&painter, exp_fill, "cp_value_bg.png"),
        }
        text_outlined(
            &painter,
            exp.center(),
            Align2::CENTER_CENTER,
            HUD_EXP_TEXT,
            FontId::proportional(11.0),
            Color32::WHITE,
            rgb(0x3a0922),
            1.0,
        );

        let stamp_h = 28.0;
        match self.ui_tex(ctx, "IntimacyExp_bar_max.png") {
            Some(t) => {
                let sw = stamp_h * t.size.x / t.size.y.max(1.0);
                let r = Rect::from_min_size(
                    Pos2::new(exp.right() + 4.0 - sw, exp.bottom() + 6.0 - stamp_h),
                    Vec2::new(sw, stamp_h),
                );
                paint_image(&painter, &t, r, Color32::WHITE);
            }
            None => {
                let r = Rect::from_min_size(
                    Pos2::new(exp.right() + 4.0 - 70.0, exp.bottom() + 6.0 - stamp_h),
                    Vec2::new(70.0, stamp_h),
                );
                paint_missing(&painter, r, "IntimacyExp_bar_max.png");
            }
        }
    }

    // -----------------------------------------------------------------------
    // Top buttons: Profile (top-left) and Music (top-right)
    // -----------------------------------------------------------------------

    fn toggle_music(&mut self) {
        let muted = self.audio.toggle_muted();
        self.show_toast(if muted { "Music off" } else { "Music on" });
    }

    /// A sprite button that grows slightly on hover and shrinks when pressed.
    /// Returns (clicked, rect_drawn).
    fn top_icon_button(
        &mut self,
        ui: &mut egui::Ui,
        ctx: &egui::Context,
        id: &str,
        center: Pos2,
        height: f32,
        file: &str,
    ) -> (bool, Rect) {
        let tex = self.ui_tex(ctx, file);
        let aspect = tex.as_ref().map_or(1.0, |t| t.size.x / t.size.y.max(1.0));
        let hit = Rect::from_center_size(center, Vec2::new(height * aspect, height));
        let enabled = self.profile_popup_opened.is_none();
        let resp = ui.interact(hit, Id::new(id), if enabled { Sense::click() } else { Sense::hover() });
        let scale = if resp.is_pointer_button_down_on() && enabled {
            0.95
        } else if resp.hovered() && enabled {
            1.07
        } else {
            1.0
        };
        let rect = Rect::from_center_size(center, hit.size() * scale);
        let painter = ui.painter().clone();
        match tex {
            Some(t) => paint_image(&painter, &t, rect, Color32::WHITE),
            None => paint_missing(&painter, rect, file),
        }
        (enabled && resp.clicked(), rect)
    }

    fn draw_top_buttons(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, stage: Rect) {
        let top_y = stage.top() + 44.0;

        // PROFILE (top-left of the stage)
        let center = Pos2::new(stage.left() + 66.0, top_y);
        let (clicked, _) = self.top_icon_button(ui, ctx, "btn_profile", center, PROFILE_BTN_HEIGHT, "btn_profile_2.png");
        if clicked {
            self.profile_popup_opened = Some(ctx.input(|i| i.time));
        }

        // MUSIC (top-right of the stage): normal icon, red cross when muted
        let center = Pos2::new(stage.right() - 40.0, top_y);
        let (clicked, rect) = self.top_icon_button(ui, ctx, "btn_music", center, MUSIC_BTN_HEIGHT, "icon-menu-music.png");
        if self.audio.is_muted() {
            let painter = ui.painter().clone();
            let a = Pos2::new(rect.left() + 2.0, rect.top() + 4.0);
            let b = Pos2::new(rect.right() - 2.0, rect.bottom() - 4.0);
            painter.line_segment([a, b], egui::Stroke::new(8.0_f32, Color32::from_black_alpha(150)));
            painter.line_segment([a, b], egui::Stroke::new(5.0_f32, rgb(0xff2a2a)));
        }
        if clicked {
            self.toggle_music();
        }
    }

    /// "Coming soon" pop-up for the Profile button. Drawn on the foreground layer; closes with
    /// the OK button, a click outside the box, or Esc.
    fn draw_profile_popup(&mut self, ctx: &egui::Context) {
        let opened = match self.profile_popup_opened {
            Some(t) => t,
            None => return,
        };
        let screen = ctx.screen_rect();
        let layer = egui::LayerId::new(egui::Order::Foreground, Id::new("profile_popup_layer"));
        let painter = ctx.layer_painter(layer);

        painter.rect_filled(screen, 0.0, Color32::from_black_alpha(140));

        let panel = Rect::from_center_size(screen.center(), Vec2::new(360.0, 190.0));
        match self.ui_tex(ctx, "bottom_panel_bg.png") {
            Some(t) => paint_nine_slice(&painter, &t, panel, PANEL_SLICE, Color32::WHITE),
            None => paint_missing(&painter, panel, "bottom_panel_bg.png"),
        }

        text_outlined(
            &painter,
            Pos2::new(panel.center().x, panel.top() + 38.0),
            Align2::CENTER_CENTER,
            PROFILE_POPUP_TITLE,
            FontId::proportional(24.0),
            Color32::WHITE,
            rgb(0x7c1147),
            1.5,
        );
        painter.text(
            Pos2::new(panel.center().x, panel.center().y + 2.0),
            Align2::CENTER_CENTER,
            PROFILE_POPUP_TEXT,
            FontId::proportional(15.0),
            rgb(0x4a1030),
        );

        let ok_rect = Rect::from_center_size(Pos2::new(panel.center().x, panel.bottom() - 36.0), Vec2::new(120.0, 40.0));
        let (pointer, clicked, esc, now) = ctx.input(|i| {
            (i.pointer.interact_pos(), i.pointer.primary_clicked(), i.key_pressed(egui::Key::Escape), i.time)
        });
        let hover = pointer.map_or(false, |p| ok_rect.contains(p));
        let tint = if hover { Color32::WHITE } else { Color32::from_gray(225) };
        match self.ui_tex_any(ctx, &["btn_MoetanGroup_2.png", "btn_MoetanGroup.png"]) {
            Some(t) => paint_image(&painter, &t, ok_rect, tint),
            None => paint_missing(&painter, ok_rect, "btn_MoetanGroup.png"),
        }
        text_outlined(
            &painter,
            ok_rect.center(),
            Align2::CENTER_CENTER,
            PROFILE_POPUP_OK,
            FontId::proportional(17.0),
            Color32::WHITE,
            rgb(0x5f0030),
            1.2,
        );
        ctx.request_repaint();

        // ignore the very click that opened it
        if now - opened > 0.15 {
            let outside = pointer.map_or(false, |p| !panel.contains(p));
            if esc || (clicked && (hover || outside)) {
                self.profile_popup_opened = None;
            }
        }
    }

    /// Big error box when gallery_index.json is missing or invalid (nothing else can be shown).
    fn draw_index_error(&self, ui: &mut egui::Ui, stage: Rect) {
        let msg = match self.index_error {
            Some(ref m) => m.clone(),
            None => return,
        };
        let painter = ui.painter().clone();
        let w = (stage.width() - 80.0).clamp(300.0, 720.0);
        let galley = painter.layout(msg, FontId::proportional(14.0), Color32::WHITE, w - 40.0);
        let size = Vec2::new(w, galley.size().y + 72.0);
        let rect = Rect::from_center_size(stage.center(), size);
        painter.rect_filled(rect.expand(2.0), 8.0, Color32::from_rgb(0xff, 0x5a, 0x5a));
        painter.rect_filled(rect, 8.0, Color32::from_rgb(0x7a, 0x0b, 0x16));
        text_bold(
            &painter,
            Pos2::new(rect.center().x, rect.top() + 26.0),
            Align2::CENTER_CENTER,
            "CANNOT LOAD gallery_index.json",
            FontId::proportional(16.0),
            Color32::WHITE,
        );
        painter.galley(rect.min + Vec2::new(20.0, 52.0), galley, Color32::WHITE);
    }

    /// Small note at the top of the stage while UI sprites are missing (so it is obvious why the
    /// fallback shapes are shown, and exactly which files and folder to fix).
    fn draw_asset_warning(&self, ui: &mut egui::Ui, stage: Rect) {
        if self.missing_assets.is_empty() {
            return;
        }
        let shown: Vec<&str> = self.missing_assets.iter().take(6).map(|s| s.as_str()).collect();
        let more = self.missing_assets.len().saturating_sub(shown.len());
        let text = format!(
            "{} UI sprite(s) not found in {}/ui_assets : {}{}",
            self.missing_assets.len(),
            self.base_dir.display(),
            shown.join(", "),
            if more > 0 { format!(" (+{} more)", more) } else { String::new() }
        );
        let painter = ui.painter().clone();
        let galley = painter.layout(text, FontId::proportional(11.0), Color32::WHITE, (stage.width() - 40.0).max(100.0));
        let size = galley.size() + Vec2::new(20.0, 10.0);
        let rect = Rect::from_min_size(Pos2::new(stage.left() + 12.0, stage.top() + 8.0), size);
        painter.rect_filled(rect, 8.0, Color32::from_rgba_premultiplied(120, 10, 20, 230));
        painter.galley(rect.min + Vec2::new(10.0, 5.0), galley, Color32::WHITE);
    }

    fn draw_toast(&mut self, ui: &mut egui::Ui, stage: Rect) {
        let (msg, started) = match self.toast {
            Some((ref m, t)) => (m.clone(), t),
            None => return,
        };
        let age = started.elapsed().as_secs_f32();
        if age > 2.4 {
            self.toast = None;
            return;
        }
        let alpha = if age > 2.2 { ((2.4 - age) / 0.2).clamp(0.0, 1.0) } else { 1.0 };
        let painter = ui.painter().clone();
        let galley = painter.layout_no_wrap(msg.clone(), FontId::proportional(12.0), Color32::WHITE);
        let size = galley.size() + Vec2::new(32.0, 12.0);
        let rect = Rect::from_center_size(Pos2::new(stage.center().x, stage.top() + 56.0 + size.y / 2.0), size);
        painter.rect_filled(rect.expand(1.0), size.y / 2.0, Color32::from_rgba_unmultiplied(0xf4, 0x72, 0xb6, (230.0 * alpha) as u8));
        painter.rect_filled(rect, size.y / 2.0, Color32::from_rgba_unmultiplied(0x3b, 0x09, 0x22, (230.0 * alpha) as u8));
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            msg,
            FontId::proportional(12.0),
            white_a((255.0 * alpha) as u8),
        );
        ctx_repaint(ui);
    }

    // -----------------------------------------------------------------------
    // Keyboard shortcuts (same as the prototype)
    // -----------------------------------------------------------------------

    fn handle_keys(&mut self, ctx: &egui::Context) {
        use egui::Key;
        if self.profile_popup_opened.is_some() {
            return; // the pop-up handles Esc itself
        }
        let (levels, anims, reset, log) = ctx.input(|i| {
            let mut lv = None;
            for (k, n) in [(Key::Num1, 1), (Key::Num2, 2), (Key::Num3, 3), (Key::Num4, 4), (Key::Num5, 5)] {
                if i.key_pressed(k) {
                    lv = Some(n);
                }
            }
            let mut an = None;
            for (k, n) in [(Key::Q, 1), (Key::W, 2), (Key::E, 3)] {
                if i.key_pressed(k) {
                    an = Some(n);
                }
            }
            (lv, an, i.key_pressed(Key::R), i.key_pressed(Key::F12))
        });
        if ctx.input(|i| i.key_pressed(Key::M)) {
            self.toggle_music();
        }
        if let Some(lv) = levels {
            let ok = self
                .selected_entry()
                .map_or(false, |e| e.art_folder.is_some() && (e.art_info.level(lv).is_some()));
            if ok {
                self.set_art_level(lv);
            }
        }
        if let Some(slot) = anims {
            self.play_animation_slot(slot, ctx);
        }
        if reset {
            self.reset_camera();
            self.show_toast("Camera reset to Default");
            self.audio.emit(UiEvent::CameraReset);
        }
        if log {
            self.copy_log_to_clipboard();
        }
    }
}

fn ctx_repaint(ui: &egui::Ui) {
    ui.ctx().request_repaint();
}

// ---------------------------------------------------------------------------
// eframe::App
// ---------------------------------------------------------------------------

impl eframe::App for MoeGalleryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.thumb_loads_this_frame = 0;
        self.audio.tick();

        // --- Advance Spine animation ---
        let now = Instant::now();
        let delta = (now - self.last_frame_time).as_secs_f32().min(0.1);
        self.last_frame_time = now;

        if self.mode == Mode::Spine {
            if let Some(ref mut inst) = self.spine_instance {
                inst.update(delta);
                ctx.request_repaint();
            }
        }

        self.handle_keys(ctx);
        self.paint_background(ctx);

        // ===================================================================
        // Left Sidebar — thumbnails
        // ===================================================================
        let sidebar_w = (ctx.screen_rect().width() * SIDEBAR_WIDTH_FRAC).clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(sidebar_w)
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                self.draw_sidebar(ui, ctx);
            });

        // ===================================================================
        // Central Panel — stage
        // ===================================================================
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                self.draw_stage(ui, ctx);
            });

        self.draw_profile_popup(ctx);
    }
}
