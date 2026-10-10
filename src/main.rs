use arboard::Clipboard;
use eframe::egui::{self, Color32, RichText, TextureOptions, Vec2};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;

const SPINE_DIR: &str = "./spine_web";
const ART_DIR: &str = "./moe_art2";
const GAMEDATA_PATH: &str = "./gamedata.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
struct GameCharInfo {
    id: u64,
    name: String,
    tier: Option<u64>,
    rarity: Option<u64>,
    #[serde(rename = "baseDamage")]
    base_damage: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SpineMeta {
    id: u64,
    atlas: String,
    folder: String,
    skeleton: String,
    #[serde(default)]
    textures: Vec<String>,
}

#[derive(Debug, Clone)]
struct CharacterEntry {
    id: u64,
    name: String,
    tier_text: String,
    spine_meta: Option<SpineMeta>,
    art_folder: Option<String>,
    animations: Vec<String>,
}

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
enum Mode {
    Spine,
    Art,
}

struct LoadedTexture {
    handle: egui::TextureHandle,
    size: Vec2,
}

pub struct MoeGalleryApp {
    characters: Vec<CharacterEntry>,
    search_query: String,
    selected_id: Option<u64>,
    mode: Mode,
    cur_level: usize,
    log_messages: Vec<String>,
    texture_cache: HashMap<String, Option<LoadedTexture>>,
    base_dir: PathBuf,
}

impl MoeGalleryApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let mut app = Self {
            characters: Vec::new(),
            search_query: String::new(),
            selected_id: None,
            mode: Mode::Spine,
            cur_level: 1,
            log_messages: Vec::new(),
            texture_cache: HashMap::new(),
            base_dir: std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        };

        app.setup_theme(&cc.egui_ctx);
        app.log("Moe Gallery Rust Native Client starting...");
        app.load_data();

        if let Some(first) = app.characters.first().map(|c| c.id) {
            app.select_character(first);
        }

        app
    }

    fn log(&mut self, msg: impl Into<String>) {
        let text = msg.into();
        println!("[LOG] {}", text);
        self.log_messages.push(text);
    }

    fn setup_theme(&self, ctx: &egui::Context) {
        let mut visuals = egui::Visuals::dark();

        // Custom palette matching gallery2.html CSS
        // --bg:#15111f; --panel:#211930; --panel2:#2c2141; --gold:#ffd35a;
        // --pink:#ff5c8a; --text:#ece6f5; --dim:#a99ec4; --accent:#8a5cff;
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

    fn load_data(&mut self) {
        let gamedata_file = self.base_dir.join(GAMEDATA_PATH);
        let spine_index_file = self.base_dir.join(SPINE_DIR).join("index.json");
        let art_index_file = self.base_dir.join(ART_DIR).join("art_index.json");

        let mut gamedata_map: HashMap<u64, GameCharInfo> = HashMap::new();
        if let Ok(content) = fs::read_to_string(&gamedata_file) {
            let clean = content.trim_start_matches('\u{feff}');
            if let Ok(items) = serde_json::from_str::<Vec<GameCharInfo>>(clean) {
                for item in items {
                    gamedata_map.insert(item.id, item);
                }
                self.log(format!("Loaded gamedata.json: {} items", gamedata_map.len()));
            } else {
                self.log("gamedata.json found but failed to parse JSON.");
            }
        } else {
            self.log("gamedata.json not found (proceeding without metadata).");
        }

        let mut spine_map: HashMap<u64, SpineMeta> = HashMap::new();
        if let Ok(content) = fs::read_to_string(&spine_index_file) {
            let clean = content.trim_start_matches('\u{feff}');
            if let Ok(raw_map) = serde_json::from_str::<BTreeMap<String, SpineMeta>>(clean) {
                for (k, v) in raw_map {
                    if let Ok(id) = k.parse::<u64>() {
                        spine_map.insert(id, v);
                    }
                }
                self.log(format!("Spine index loaded: {} items", spine_map.len()));
            } else {
                self.log("spine_web/index.json found but failed to parse JSON.");
            }
        } else {
            self.log("spine_web/index.json not found.");
        }

        let mut art_map: HashMap<u64, String> = HashMap::new();
        if let Ok(content) = fs::read_to_string(&art_index_file) {
            let clean = content.trim_start_matches('\u{feff}');
            if let Ok(raw_map) = serde_json::from_str::<BTreeMap<String, String>>(clean) {
                for (k, v) in raw_map {
                    if let Ok(id) = k.parse::<u64>() {
                        art_map.insert(id, v);
                    }
                }
                self.log(format!("Art index loaded: {} items", art_map.len()));
            } else {
                self.log("moe_art2/art_index.json found but failed to parse JSON.");
            }
        } else {
            self.log("moe_art2/art_index.json not found.");
        }

        // Collect union of IDs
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

            let tier_text = if let Some(gi) = ginfo {
                gi.tier.map(|t| format!("Tier {}", t)).unwrap_or_default()
            } else {
                String::new()
            };

            // Inspect Spine animations if skeleton exists
            let mut anims = Vec::new();
            if let Some(ref sm) = s_meta {
                let skel_path = self
                    .base_dir
                    .join(SPINE_DIR)
                    .join(&sm.folder)
                    .join(&sm.skeleton);
                if let Ok(skel_str) = fs::read_to_string(&skel_path) {
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(&skel_str) {
                        if let Some(anims_obj) = val.get("animations").and_then(|v| v.as_object()) {
                            for k in anims_obj.keys() {
                                anims.push(k.clone());
                            }
                        }
                    }
                }
            }

            entries.push(CharacterEntry {
                id,
                name,
                tier_text,
                spine_meta: s_meta,
                art_folder: a_folder,
                animations: anims,
            });
        }

        self.log(format!("Total unique characters registered: {}", entries.len()));
        self.characters = entries;
    }

    fn copy_log_to_clipboard(&mut self) {
        let text = self.log_messages.join("\n");
        match Clipboard::new() {
            Ok(mut cb) => match cb.set_text(text) {
                Ok(_) => self.log("Copied log to clipboard!"),
                Err(e) => self.log(format!("Failed to copy to clipboard: {}", e)),
            },
            Err(e) => self.log(format!("Clipboard unavailable: {}", e)),
        }
    }

    fn select_character(&mut self, id: u64) {
        self.selected_id = Some(id);
        self.cur_level = 1;
        if let Some(entry) = self.characters.iter().find(|c| c.id == id) {
            self.log(format!("Selected character: {} (ID: {})", entry.name, id));
        }
    }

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
            self.log(format!("Art file missing: {:?}", img_path));
            self.texture_cache.insert(key, None);
            return None;
        }

        match image::open(&img_path) {
            Ok(img) => {
                let size = [img.width() as _, img.height() as _];
                let rgba = img.to_rgba8();
                let pixels = rgba.into_raw();
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);

                let handle = ctx.load_texture(
                    format!("art_{}_L{}", folder, level),
                    color_image,
                    TextureOptions::LINEAR,
                );

                let loaded = LoadedTexture {
                    handle,
                    size: Vec2::new(img.width() as f32, img.height() as f32),
                };

                self.texture_cache
                    .insert(key, Some(LoadedTexture {
                        handle: loaded.handle.clone(),
                        size: loaded.size,
                    }));
                Some(loaded)
            }
            Err(e) => {
                self.log(format!("Failed to load image {:?}: {}", img_path, e));
                self.texture_cache.insert(key, None);
                None
            }
        }
    }

    fn get_spine_texture(
        &mut self,
        ctx: &egui::Context,
        folder: &str,
        tex_name: &str,
    ) -> Option<LoadedTexture> {
        let key = format!("spine_{}_{}", folder, tex_name);
        if let Some(cached) = self.texture_cache.get(&key) {
            return cached.as_ref().map(|t| LoadedTexture {
                handle: t.handle.clone(),
                size: t.size,
            });
        }

        let tex_path = self.base_dir.join(SPINE_DIR).join(folder).join(tex_name);
        if !tex_path.exists() {
            self.texture_cache.insert(key, None);
            return None;
        }

        match image::open(&tex_path) {
            Ok(img) => {
                let size = [img.width() as _, img.height() as _];
                let rgba = img.to_rgba8();
                let pixels = rgba.into_raw();
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);

                let handle = ctx.load_texture(
                    format!("spine_{}_{}", folder, tex_name),
                    color_image,
                    TextureOptions::LINEAR,
                );

                let loaded = LoadedTexture {
                    handle,
                    size: Vec2::new(img.width() as f32, img.height() as f32),
                };

                self.texture_cache
                    .insert(key, Some(LoadedTexture {
                        handle: loaded.handle.clone(),
                        size: loaded.size,
                    }));
                Some(loaded)
            }
            Err(_) => {
                self.texture_cache.insert(key, None);
                None
            }
        }
    }
}

impl eframe::App for MoeGalleryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let selected_char = self
            .selected_id
            .and_then(|id| self.characters.iter().find(|c| c.id == id).cloned());

        // Left Panel (Sidebar)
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

                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, 32.0, filtered_count, |ui, row_range| {
                        for index in row_range {
                            if let Some(entry) = filtered.get(index) {
                                let is_selected = self.selected_id == Some(entry.id);
                                let bg_color = if is_selected {
                                    Color32::from_rgb(0x8a, 0x5c, 0xff)
                                } else {
                                    Color32::from_rgb(0x21, 0x19, 0x30)
                                };

                                let text_color = if is_selected {
                                    Color32::WHITE
                                } else {
                                    Color32::from_rgb(0xec, 0xe6, 0xf5)
                                };

                                egui::Frame::none()
                                    .fill(bg_color)
                                    .rounding(6.0)
                                    .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(
                                                RichText::new(&entry.name)
                                                    .color(text_color)
                                                    .strong(),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    ui.label(
                                                        RichText::new(&entry.tier_text)
                                                            .size(11.0)
                                                            .color(if is_selected {
                                                                Color32::from_rgb(0xdd, 0xdd, 0xdd)
                                                            } else {
                                                                Color32::from_rgb(0xa9, 0x9e, 0xc4)
                                                            }),
                                                    );
                                                },
                                            );
                                        });
                                    });

                                let response = ui.interact(
                                    ui.min_rect(),
                                    ui.id().with(entry.id),
                                    egui::Sense::click(),
                                );
                                if response.clicked() {
                                    let id = entry.id;
                                    self.select_character(id);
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

        // Central Panel (Main Area)
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                let anim_on = self.mode == Mode::Spine;
                let art_on = self.mode == Mode::Art;

                if ui
                    .selectable_label(
                        anim_on,
                        RichText::new("Animation")
                            .strong()
                            .color(if anim_on { Color32::WHITE } else { Color32::from_rgb(0xa9, 0x9e, 0xc4) }),
                    )
                    .clicked()
                {
                    self.mode = Mode::Spine;
                    self.cur_level = 1;
                }

                if ui
                    .selectable_label(
                        art_on,
                        RichText::new("Art (Levels)")
                            .strong()
                            .color(if art_on { Color32::WHITE } else { Color32::from_rgb(0xa9, 0x9e, 0xc4) }),
                    )
                    .clicked()
                {
                    self.mode = Mode::Art;
                    self.cur_level = 1;
                }
            });

            ui.add_space(10.0);

            if let Some(ref char_entry) = selected_char {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(&char_entry.name)
                            .size(24.0)
                            .strong()
                            .color(Color32::WHITE),
                    );
                    if !char_entry.tier_text.is_empty() {
                        ui.label(
                            RichText::new(&char_entry.tier_text)
                                .size(14.0)
                                .color(Color32::from_rgb(0xa9, 0x9e, 0xc4)),
                        );
                    }
                });

                ui.add_space(10.0);

                let available_height = ui.available_height() - 70.0;

                // Viewport display
                egui::Frame::none()
                    .fill(Color32::from_rgb(0x14, 0x10, 0x1c))
                    .rounding(10.0)
                    .show(ui, |ui| {
                        ui.set_min_height(available_height.max(200.0));

                        match self.mode {
                            Mode::Art => {
                                if let Some(ref art_folder) = char_entry.art_folder {
                                    let level = self.cur_level;
                                    let art_tex = self.get_art_image(ctx, art_folder, level);

                                    if let Some(tex) = art_tex {
                                        ui.centered_and_justified(|ui| {
                                            let aspect = tex.size.x / tex.size.y;
                                            let avail = ui.available_size();
                                            let mut draw_size = avail;
                                            if draw_size.x / draw_size.y > aspect {
                                                draw_size.x = draw_size.y * aspect;
                                            } else {
                                                draw_size.y = draw_size.x / aspect;
                                            }
                                            ui.image((tex.handle.id(), draw_size));
                                        });
                                    } else {
                                        ui.centered_and_justified(|ui| {
                                            ui.label(
                                                RichText::new(format!(
                                                    "Art missing for {} (Level {})",
                                                    char_entry.name, level
                                                ))
                                                .color(Color32::from_rgb(0xff, 0x5c, 0x8a))
                                                .size(16.0),
                                            );
                                        });
                                    }
                                } else {
                                    ui.centered_and_justified(|ui| {
                                        ui.label(
                                            RichText::new("No Art folder indexed for this character")
                                                .color(Color32::from_rgb(0xa9, 0x9e, 0xc4)),
                                        );
                                    });
                                }
                            }
                            Mode::Spine => {
                                if let Some(ref sm) = char_entry.spine_meta {
                                    // Render texture atlas image if available
                                    let mut loaded_any = false;
                                    if let Some(first_tex) = sm.textures.first() {
                                        let folder = sm.folder.clone();
                                        let tex_name = first_tex.clone();
                                        if let Some(tex) = self.get_spine_texture(ctx, &folder, &tex_name) {
                                            loaded_any = true;
                                            ui.centered_and_justified(|ui| {
                                                let aspect = tex.size.x / tex.size.y;
                                                let avail = ui.available_size();
                                                let mut draw_size = avail;
                                                if draw_size.x / draw_size.y > aspect {
                                                    draw_size.x = draw_size.y * aspect;
                                                } else {
                                                    draw_size.y = draw_size.x / aspect;
                                                }
                                                ui.image((tex.handle.id(), draw_size));
                                            });
                                        }
                                    }

                                    if !loaded_any {
                                        ui.centered_and_justified(|ui| {
                                            ui.vertical_centered(|ui| {
                                                ui.label(
                                                    RichText::new(format!("Spine Animation Data: {}", sm.folder))
                                                        .strong()
                                                        .size(16.0)
                                                        .color(Color32::from_rgb(0x8a, 0x5c, 0xff)),
                                                );
                                                ui.add_space(6.0);
                                                ui.label(format!("Skeleton: {}", sm.skeleton));
                                                ui.label(format!("Atlas: {}", sm.atlas));
                                                if !char_entry.animations.is_empty() {
                                                    ui.add_space(6.0);
                                                    ui.label(format!("Animations ({})", char_entry.animations.len()));
                                                    for anim in &char_entry.animations {
                                                        ui.label(RichText::new(format!("  • {}", anim)).size(12.0));
                                                    }
                                                }
                                            });
                                        });
                                    }
                                } else {
                                    ui.centered_and_justified(|ui| {
                                        ui.label(
                                            RichText::new("No Spine animation metadata indexed for this character")
                                                .color(Color32::from_rgb(0xa9, 0x9e, 0xc4)),
                                        );
                                    });
                                }
                            }
                        }
                    });

                ui.add_space(10.0);

                // Bottom Level Controls
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    let is_spine_mode = self.mode == Mode::Spine;
                    let anim_list = &char_entry.animations;

                    let max_levels = if is_spine_mode { 3 } else { 5 };

                    for lv in 1..=max_levels {
                        let is_current = self.cur_level == lv;

                        let enabled = if is_spine_mode {
                            let regex_pattern = format!(r"(?i)lv{}", lv);
                            let re = Regex::new(&regex_pattern).ok();
                            anim_list.iter().any(|nm| {
                                if let Some(ref r) = re {
                                    r.is_match(nm)
                                } else {
                                    nm.to_lowercase().contains(&format!("lv{}", lv))
                                }
                            }) || (lv == 1 && !anim_list.is_empty())
                        } else {
                            true
                        };

                        let btn_text = format!("Level {}", lv);
                        let button = egui::Button::new(
                            RichText::new(btn_text)
                                .strong()
                                .color(if is_current { Color32::WHITE } else { Color32::from_rgb(0xec, 0xe6, 0xf5) }),
                        )
                        .fill(if is_current {
                            Color32::from_rgb(0x8a, 0x5c, 0xff)
                        } else {
                            Color32::from_rgb(0x2c, 0x21, 0x41)
                        });

                        if ui.add_enabled(enabled, button).clicked() {
                            self.cur_level = lv;
                            self.log(format!("Switched to Level {}", lv));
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

fn main() -> Result<(), eframe::Error> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Attack on Moe H - Gallery (Rust Native Client)")
            .with_inner_size([1100.0, 700.0])
            .with_min_inner_size([700.0, 500.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Moe Gallery Rust",
        options,
        Box::new(|cc| Ok(Box::new(MoeGalleryApp::new(cc)))),
    )
}
