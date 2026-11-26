//! Main application UI — MoeGalleryApp struct, egui/eframe logic.

use arboard::Clipboard;
use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, TextureOptions, Vec2};
use regex::Regex;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Instant;

use crate::data::{load_characters, CharacterEntry, Mode, ART_DIR, SPINE_DIR};
use crate::spine::{SpineAtlas, SpineInstance, SpineSkeleton};

// ---------------------------------------------------------------------------
// Loaded Texture Helper
// ---------------------------------------------------------------------------

struct LoadedTexture {
    handle: egui::TextureHandle,
    size: Vec2,
}

// ---------------------------------------------------------------------------
// App State
// ---------------------------------------------------------------------------

pub struct MoeGalleryApp {
    // Data
    characters: Vec<CharacterEntry>,
    search_query: String,
    selected_id: Option<u64>,
    mode: Mode,
    cur_level: usize,
    log_messages: Vec<String>,
    base_dir: PathBuf,

    // Art viewer
    texture_cache: HashMap<String, Option<LoadedTexture>>,

    // Spine runtime
    active_spine_id: Option<u64>,
    spine_instance: Option<SpineInstance>,
    last_frame_time: Instant,

    // Camera (zoom + pan) — shared for both Art and Spine modes
    cam_zoom: f32,
    cam_offset: Vec2,
}

impl MoeGalleryApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let base_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        let (characters, load_log) = load_characters(&base_dir);

        let mut app = Self {
            characters,
            search_query: String::new(),
            selected_id: None,
            mode: Mode::Art,
            cur_level: 1,
            log_messages: load_log,
            base_dir,
            texture_cache: HashMap::new(),
            active_spine_id: None,
            spine_instance: None,
            last_frame_time: Instant::now(),
            cam_zoom: 1.0,
            cam_offset: Vec2::ZERO,
        };

        app.setup_theme(&cc.egui_ctx);
        app.log("Moe Gallery Native Client initialized.");

        // Select the first character (shows Art L1 by default)
        if let Some(first_id) = app.characters.first().map(|c| c.id) {
            app.select_character(first_id, &cc.egui_ctx);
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
                Ok(_) => self.log("Copied log to clipboard!"),
                Err(e) => self.log(format!("Failed to copy: {}", e)),
            },
            Err(e) => self.log(format!("Clipboard unavailable: {}", e)),
        }
    }

    // -----------------------------------------------------------------------
    // Theme
    // -----------------------------------------------------------------------

    fn setup_theme(&self, ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(0x21, 0x19, 0x30);
        visuals.window_fill = Color32::from_rgb(0x15, 0x11, 0x1f);
        visuals.faint_bg_color = Color32::from_rgb(0x2c, 0x21, 0x41);
        visuals.extreme_bg_color = Color32::from_rgb(0x15, 0x11, 0x1f);
        visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(0x21, 0x19, 0x30);
        visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(0xec, 0xe6, 0xf5);
        visuals.widgets.inactive.bg_fill = Color32::from_rgb(0x2c, 0x21, 0x41);
        visuals.widgets.inactive.fg_stroke.color = Color32::from_rgb(0xa9, 0x9e, 0xc4);
        visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x8a, 0x5c, 0xff);
        visuals.widgets.hovered.fg_stroke.color = Color32::WHITE;
        visuals.widgets.active.bg_fill = Color32::from_rgb(0xff, 0x5c, 0x8a);
        visuals.widgets.active.fg_stroke.color = Color32::WHITE;
        ctx.set_visuals(visuals);
    }

    // -----------------------------------------------------------------------
    // Character Selection
    // -----------------------------------------------------------------------

    fn select_character(&mut self, id: u64, ctx: &egui::Context) {
        self.selected_id = Some(id);
        // Always start on Art Level 1 when selecting a new character
        self.mode = Mode::Art;
        self.cur_level = 1;
        self.reset_camera();

        if let Some(entry) = self.characters.iter().find(|c| c.id == id).cloned() {
            self.log(format!("Selected: {} (ID: {})", entry.name, id));
            // Load spine in background so it's ready when user switches to Animation tab
            self.load_spine_character(&entry, ctx);
        }
    }

    // -----------------------------------------------------------------------
    // Camera Controls
    // -----------------------------------------------------------------------

    fn reset_camera(&mut self) {
        self.cam_zoom = 1.0;
        self.cam_offset = Vec2::ZERO;
    }

    // -----------------------------------------------------------------------
    // Spine Runtime
    // -----------------------------------------------------------------------

    fn load_spine_character(&mut self, entry: &CharacterEntry, ctx: &egui::Context) {
        if self.active_spine_id == Some(entry.id) && self.spine_instance.is_some() {
            self.play_spine_level();
            return;
        }

        let sm = match entry.spine_meta {
            Some(ref s) => s,
            None => {
                self.spine_instance = None;
                self.active_spine_id = None;
                return;
            }
        };

        let folder_path = self.base_dir.join(SPINE_DIR).join(&sm.folder);

        let skel_str = match std::fs::read_to_string(folder_path.join(&sm.skeleton)) {
            Ok(s) => s,
            Err(e) => {
                self.log(format!("Cannot read skeleton: {}", e));
                self.spine_instance = None;
                self.active_spine_id = None;
                return;
            }
        };

        let atlas_str = match std::fs::read_to_string(folder_path.join(&sm.atlas)) {
            Ok(s) => s,
            Err(e) => {
                self.log(format!("Cannot read atlas: {}", e));
                self.spine_instance = None;
                self.active_spine_id = None;
                return;
            }
        };

        let atlas = SpineAtlas::parse(&atlas_str);
        let skeleton = match SpineSkeleton::parse(&skel_str) {
            Some(s) => s,
            None => {
                self.log("Failed to parse Spine skeleton.");
                self.spine_instance = None;
                self.active_spine_id = None;
                return;
            }
        };

        let mut textures = HashMap::new();
        for page in &atlas.pages {
            let tex_path = folder_path.join(&page.name);
            if let Ok(img) = image::open(&tex_path) {
                let size = [img.width() as usize, img.height() as usize];
                let rgba = img.to_rgba8();
                let pixels = rgba.into_raw();
                // Spine atlases are often exported with premultiplied alpha; uploading those
                // through from_rgba_unmultiplied premultiplies twice (gray/dark edges).
                let color_image = crate::spine::atlas_page_color_image(
                    size,
                    &pixels,
                    crate::spine::atlas_text_has_pma(&atlas_str),
                );
                let handle = ctx.load_texture(
                    format!("{}_{}", sm.folder, page.name),
                    color_image,
                    TextureOptions::LINEAR,
                );
                textures.insert(page.name.clone(), handle);
            }
        }

        let instance = SpineInstance::new(skeleton, atlas, textures);
        self.active_spine_id = Some(entry.id);
        self.spine_instance = Some(instance);
        self.play_spine_level();
    }

    fn play_spine_level(&mut self) {
        let target_lv = self.cur_level;
        let want_anim = if let Some(ref inst) = self.spine_instance {
            let anim_names = &inst.skeleton.animation_names;
            let re_pattern = format!(r"(?i)lv{}", target_lv);
            let re = Regex::new(&re_pattern).ok();

            anim_names
                .iter()
                .find(|nm| re.as_ref().map_or(false, |r| r.is_match(nm)))
                .or_else(|| {
                    if target_lv == 1 {
                        let re_fallback = Regex::new(r"(?i)lv1|idle|loop|stand").ok();
                        anim_names
                            .iter()
                            .find(|nm| re_fallback.as_ref().map_or(false, |r| r.is_match(nm)))
                    } else {
                        None
                    }
                })
                .or_else(|| anim_names.first())
                .cloned()
        } else {
            None
        };

        if let Some(name) = want_anim {
            if let Some(ref mut inst) = self.spine_instance {
                inst.set_animation(&name);
            }
            self.log(format!("Playing animation: {}", name));
        }
    }

    fn set_level(&mut self, lv: usize) {
        self.cur_level = lv;
        if self.mode == Mode::Spine {
            self.play_spine_level();
        }
    }

    // -----------------------------------------------------------------------
    // Art Image Loader (with caching)
    // -----------------------------------------------------------------------

    fn get_art_image(
        &mut self,
        ctx: &egui::Context,
        folder: &str,
        level: usize,
    ) -> Option<LoadedTexture> {
        let key = format!("art_{}_L{}", folder, level);

        if let Some(cached) = self.texture_cache.get(&key) {
            return cached.as_ref().map(|t| LoadedTexture {
                handle: t.handle.clone(),
                size: t.size,
            });
        }

        let img_path = self
            .base_dir
            .join(ART_DIR)
            .join(folder)
            .join(format!("L{}.png", level));

        if !img_path.exists() {
            self.texture_cache.insert(key, None);
            return None;
        }

        match image::open(&img_path) {
            Ok(img) => {
                let w = img.width() as f32;
                let h = img.height() as f32;
                let size = [img.width() as usize, img.height() as usize];
                let rgba = img.to_rgba8().into_raw();
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &rgba);
                let handle = ctx.load_texture(
                    format!("art_{}_L{}", folder, level),
                    color_image,
                    TextureOptions::LINEAR,
                );
                let loaded = LoadedTexture {
                    handle,
                    size: Vec2::new(w, h),
                };
                self.texture_cache.insert(
                    key,
                    Some(LoadedTexture {
                        handle: loaded.handle.clone(),
                        size: loaded.size,
                    }),
                );
                Some(loaded)
            }
            Err(e) => {
                self.log(format!("Failed to load image {:?}: {}", img_path, e));
                self.texture_cache.insert(key, None);
                None
            }
        }
    }

    // -----------------------------------------------------------------------
    // Render: Art viewport (with zoom + pan)
    // -----------------------------------------------------------------------

    fn render_art(&mut self, ui: &mut egui::Ui, viewport_rect: Rect, char_entry: &CharacterEntry) {
        let level = self.cur_level;

        let art_tex = if let Some(ref folder) = char_entry.art_folder.clone() {
            self.get_art_image(ui.ctx(), folder, level)
        } else {
            None
        };

        let painter = ui.painter().with_clip_rect(viewport_rect);

        if let Some(tex) = art_tex {
            let aspect = tex.size.x / tex.size.y.max(1.0);
            let avail = viewport_rect.size();

            // Fit image to viewport (no zoom yet)
            let mut base_size = avail;
            if base_size.x / base_size.y > aspect {
                base_size.x = base_size.y * aspect;
            } else {
                base_size.y = base_size.x / aspect;
            }

            // Apply zoom and pan
            let draw_size = base_size * self.cam_zoom;
            let center = viewport_rect.center() + self.cam_offset;
            let img_rect = Rect::from_center_size(center, draw_size);

            painter.image(
                tex.handle.id(),
                img_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else if char_entry.art_folder.is_none() {
            painter.text(
                viewport_rect.center(),
                egui::Align2::CENTER_CENTER,
                "No art folder indexed for this character",
                FontId::proportional(16.0),
                Color32::from_rgb(0xa9, 0x9e, 0xc4),
            );
        } else {
            painter.text(
                viewport_rect.center(),
                egui::Align2::CENTER_CENTER,
                format!("Art missing for Level {}", level),
                FontId::proportional(16.0),
                Color32::from_rgb(0xff, 0x5c, 0x8a),
            );
        }
    }
}

// ---------------------------------------------------------------------------
// eframe::App
// ---------------------------------------------------------------------------

impl eframe::App for MoeGalleryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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

        let selected_char = self
            .selected_id
            .and_then(|id| self.characters.iter().find(|c| c.id == id).cloned());

        // ===================================================================
        // Left Sidebar — Character List
        // ===================================================================
        egui::SidePanel::left("sidebar")
            .resizable(false)
            .exact_width(280.0)
            .show(ctx, |ui| {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.heading(
                        RichText::new("MOE GALLERY")
                            .strong()
                            .size(16.0)
                            .color(Color32::from_rgb(0xec, 0xe6, 0xf5)),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("copy log").clicked() {
                            self.copy_log_to_clipboard();
                        }
                    });
                });

                ui.add_space(8.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.search_query)
                        .hint_text("Search moes...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(8.0);

                let query = self.search_query.to_lowercase();
                let filtered: Vec<CharacterEntry> = self
                    .characters
                    .iter()
                    .filter(|c| query.is_empty() || c.name.to_lowercase().contains(&query))
                    .cloned()
                    .collect();

                let filtered_count = filtered.len();
                let row_height = 34.0;

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, row_height, filtered_count, |ui, row_range| {
                        for index in row_range {
                            if let Some(entry) = filtered.get(index) {
                                let is_selected = self.selected_id == Some(entry.id);

                                let (rect, response) = ui.allocate_exact_size(
                                    egui::vec2(ui.available_width(), row_height - 4.0),
                                    egui::Sense::click(),
                                );

                                if response.clicked() {
                                    self.select_character(entry.id, ctx);
                                }

                                let bg = if is_selected {
                                    Color32::from_rgb(0x8a, 0x5c, 0xff)
                                } else if response.hovered() {
                                    Color32::from_rgb(0x2c, 0x21, 0x41)
                                } else {
                                    Color32::TRANSPARENT
                                };

                                let painter = ui.painter_at(rect);
                                painter.rect_filled(rect, 6.0, bg);

                                let text_col = if is_selected {
                                    Color32::WHITE
                                } else {
                                    Color32::from_rgb(0xec, 0xe6, 0xf5)
                                };

                                painter.text(
                                    Pos2::new(rect.min.x + 8.0, rect.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    &entry.name,
                                    FontId::proportional(14.0),
                                    text_col,
                                );

                                if !entry.tier_text.is_empty() {
                                    painter.text(
                                        Pos2::new(rect.max.x - 8.0, rect.center().y),
                                        egui::Align2::RIGHT_CENTER,
                                        &entry.tier_text,
                                        FontId::proportional(11.0),
                                        if is_selected {
                                            Color32::from_rgb(0xee, 0xee, 0xee)
                                        } else {
                                            Color32::from_rgb(0xa9, 0x9e, 0xc4)
                                        },
                                    );
                                }

                                ui.add_space(4.0);
                            }
                        }
                    });

                ui.add_space(8.0);
                ui.separator();
                ui.label(
                    RichText::new(format!("{} moes", self.characters.len()))
                        .size(12.0)
                        .color(Color32::from_rgb(0xa9, 0x9e, 0xc4)),
                );
            });

        // ===================================================================
        // Central Panel — Viewer
        // ===================================================================
        egui::CentralPanel::default().show(ctx, |ui| {
            // --- Top Controls Bar ---
            ui.horizontal(|ui| {
                let anim_on = self.mode == Mode::Spine;
                let art_on = self.mode == Mode::Art;

                if ui
                    .selectable_label(
                        anim_on,
                        RichText::new("Animation").strong().color(if anim_on {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(0xa9, 0x9e, 0xc4)
                        }),
                    )
                    .clicked()
                {
                    self.mode = Mode::Spine;
                    self.cur_level = 1;
                    self.reset_camera();
                    if let Some(ref entry) = selected_char.clone() {
                        self.load_spine_character(entry, ctx);
                    }
                }

                if ui
                    .selectable_label(
                        art_on,
                        RichText::new("Art (Levels)").strong().color(if art_on {
                            Color32::WHITE
                        } else {
                            Color32::from_rgb(0xa9, 0x9e, 0xc4)
                        }),
                    )
                    .clicked()
                {
                    self.mode = Mode::Art;
                    self.cur_level = 1;
                    self.reset_camera();
                }

                ui.separator();

                // Reset Camera button
                if ui
                    .button(
                        RichText::new("⟳ Reset Camera")
                            .color(Color32::from_rgb(0xa9, 0x9e, 0xc4)),
                    )
                    .on_hover_text("Reset zoom and camera position")
                    .clicked()
                {
                    self.reset_camera();
                    ctx.request_repaint();
                }

                // Zoom Out button [-]
                if ui
                    .button(RichText::new(" − ").size(14.0).strong().color(Color32::WHITE))
                    .on_hover_text("Zoom Out (or scroll wheel down)")
                    .clicked()
                {
                    self.cam_zoom = (self.cam_zoom * 0.8).clamp(0.15, 8.0);
                    ctx.request_repaint();
                }

                // Show current zoom level
                ui.label(
                    RichText::new(format!("{:.0}%", self.cam_zoom * 100.0))
                        .size(13.0)
                        .strong()
                        .color(Color32::from_rgb(0xff, 0xd3, 0x5a)),
                );

                // Zoom In button [+]
                if ui
                    .button(RichText::new(" + ").size(14.0).strong().color(Color32::WHITE))
                    .on_hover_text("Zoom In (or scroll wheel up)")
                    .clicked()
                {
                    self.cam_zoom = (self.cam_zoom * 1.25).clamp(0.15, 8.0);
                    ctx.request_repaint();
                }
            });

            ui.add_space(6.0);

            if let Some(ref char_entry) = selected_char {
                // Character name + tier
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(&char_entry.name)
                            .size(22.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    if !char_entry.tier_text.is_empty() {
                        ui.label(
                            RichText::new(&char_entry.tier_text)
                                .size(13.0)
                                .color(Color32::from_rgb(0xa9, 0x9e, 0xc4)),
                        );
                    }
                });

                ui.add_space(8.0);

                // --- Viewport Frame ---
                let available_height = (ui.available_height() - 52.0).max(200.0);
                let viewport_size = egui::vec2(ui.available_width(), available_height);

                egui::Frame::none()
                    .fill(Color32::from_rgb(0x14, 0x10, 0x1c))
                    .rounding(10.0)
                    .show(ui, |ui| {
                        // Allocate exact viewport interaction rect
                        let (viewport_rect, response) = ui.allocate_exact_size(
                            viewport_size,
                            egui::Sense::click_and_drag(),
                        );

                        // Background
                        ui.painter().rect_filled(
                            viewport_rect,
                            10.0,
                            Color32::from_rgb(0x14, 0x10, 0x1c),
                        );

                        // --- 1. Zoom via mouse scroll wheel or touchpad pinch ---
                        if response.hovered() {
                            let (smooth_scroll, raw_scroll, zoom_delta) = ui.input(|i| {
                                (i.smooth_scroll_delta.y, i.raw_scroll_delta.y, i.zoom_delta())
                            });

                            let scroll = if smooth_scroll.abs() > 0.001 {
                                smooth_scroll
                            } else if raw_scroll.abs() > 0.001 {
                                raw_scroll
                            } else {
                                0.0
                            };

                            if scroll.abs() > 0.001 {
                                let factor = (scroll * 0.004).exp();
                                self.cam_zoom = (self.cam_zoom * factor).clamp(0.15, 8.0);
                                ui.ctx().request_repaint();
                            } else if (zoom_delta - 1.0).abs() > 0.001 {
                                self.cam_zoom = (self.cam_zoom * zoom_delta).clamp(0.15, 8.0);
                                ui.ctx().request_repaint();
                            }
                        }

                        // --- 2. Move camera (pan) via mouse drag (Left, Middle, or Right) ---
                        if response.dragged() {
                            self.cam_offset += response.drag_delta();
                            ui.ctx().request_repaint();
                        }
                        if response.hovered() {
                            let (mid, sec, delta) = ui.input(|i| {
                                (
                                    i.pointer.button_down(egui::PointerButton::Middle),
                                    i.pointer.button_down(egui::PointerButton::Secondary),
                                    i.pointer.delta(),
                                )
                            });
                            if (mid || sec) && delta != Vec2::ZERO {
                                self.cam_offset += delta;
                                ui.ctx().request_repaint();
                            }
                        }

                        // --- 3. Render content clipped to viewport ---
                        match self.mode {
                            Mode::Spine => {
                                if self.spine_instance.is_some() {
                                    let zoom = self.cam_zoom;
                                    let offset = self.cam_offset;
                                    if let Some(ref inst) = self.spine_instance {
                                        inst.render(ui, viewport_rect, zoom, offset);
                                    }
                                } else {
                                    ui.painter().text(
                                        viewport_rect.center(),
                                        egui::Align2::CENTER_CENTER,
                                        "No Spine animation data available",
                                        FontId::proportional(16.0),
                                        Color32::from_rgb(0xa9, 0x9e, 0xc4),
                                    );
                                }
                            }
                            Mode::Art => {
                                let entry_clone = char_entry.clone();
                                self.render_art(ui, viewport_rect, &entry_clone);
                            }
                        }
                    });

                ui.add_space(8.0);

                // --- Level Buttons ---
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    let is_spine = self.mode == Mode::Spine;
                    let anim_list = &char_entry.animations;
                    let max_levels = if is_spine { 3 } else { 5 };

                    for lv in 1..=max_levels {
                        let is_current = self.cur_level == lv;

                        let enabled = if is_spine {
                            let re = Regex::new(&format!(r"(?i)lv{}", lv)).ok();
                            anim_list
                                .iter()
                                .any(|nm| re.as_ref().map_or(false, |r| r.is_match(nm)))
                                || (lv == 1 && !anim_list.is_empty())
                        } else {
                            true
                        };

                        let button = egui::Button::new(
                            RichText::new(format!("Level {}", lv))
                                .strong()
                                .color(if is_current {
                                    Color32::WHITE
                                } else {
                                    Color32::from_rgb(0xec, 0xe6, 0xf5)
                                }),
                        )
                        .fill(if is_current {
                            Color32::from_rgb(0x8a, 0x5c, 0xff)
                        } else {
                            Color32::from_rgb(0x2c, 0x21, 0x41)
                        });

                        if ui.add_enabled(enabled, button).clicked() {
                            self.set_level(lv);
                        }
                    }
                });
            } else {
                ui.centered_and_justified(|ui| {
                    ui.label(
                        RichText::new("Pick a character from the list")
                            .size(16.0)
                            .color(Color32::from_rgb(0xa9, 0x9e, 0xc4)),
                    );
                });
            }
        });
    }
}
