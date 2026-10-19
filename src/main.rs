mod spine;

use arboard::Clipboard;
use eframe::egui::{self, Color32, FontId, Pos2, RichText, TextureOptions, Vec2};
use regex::Regex;
use serde::{Deserialize, Serialize};
use spine::{SpineAtlas, SpineInstance, SpineSkeleton};
use std::collections::{BTreeMap, HashMap};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

const SPINE_DIR: &str = "./spine_web";
const ART_DIR: &str = "./moe_art2";
const GAMEDATA_PATH: &str = "./gamedata.json";

// ---------------------------------------------------------------------------
// Embedded Zero-Configuration Local Loopback Server
// ---------------------------------------------------------------------------

fn url_decode(s: &str) -> String {
    let mut result = Vec::new();
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(val) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                result.push(val);
                i += 3;
                continue;
            }
        } else if bytes[i] == b'+' {
            result.push(b' ');
            i += 1;
            continue;
        }
        result.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&result).into_owned()
}

fn get_content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|ext| ext.to_str()).unwrap_or("") {
        "html" | "htm" => "text/html; charset=utf-8",
        "js" => "application/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "json" => "application/json; charset=utf-8",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "svg" => "image/svg+xml",
        "atlas" | "txt" => "text/plain; charset=utf-8",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

fn handle_http_client(mut stream: TcpStream, root: &Path) {
    let mut reader = BufReader::new(&stream);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).is_err() || request_line.is_empty() {
        return;
    }

    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 || parts[0] != "GET" {
        let response = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\n\r\n";
        let _ = stream.write_all(response.as_bytes());
        return;
    }

    let uri_path = parts[1];
    let clean_path = uri_path.split('?').next().unwrap_or("").split('#').next().unwrap_or("");
    let decoded_path = url_decode(clean_path);

    let relative_path = if decoded_path == "/" || decoded_path.is_empty() {
        "gallery2.html"
    } else {
        decoded_path.trim_start_matches('/')
    };

    if relative_path.contains("..") {
        let response = "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n";
        let _ = stream.write_all(response.as_bytes());
        return;
    }

    let file_path = root.join(relative_path);
    if !file_path.exists() || !file_path.is_file() {
        let response = "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n";
        let _ = stream.write_all(response.as_bytes());
        return;
    }

    let content_type = get_content_type(&file_path);
    let mut file = match File::open(&file_path) {
        Ok(f) => f,
        Err(_) => {
            let response = "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\n\r\n";
            let _ = stream.write_all(response.as_bytes());
            return;
        }
    };

    // Auto-repair for JSON index files: ensure trailing closing brace if truncated
    if relative_path.ends_with(".json") {
        let mut content = Vec::new();
        if file.read_to_end(&mut content).is_ok() {
            let s = String::from_utf8_lossy(&content);
            let trimmed = s.trim();
            let final_bytes = if (trimmed.starts_with('{') && !trimmed.ends_with('}'))
                || (trimmed.starts_with('[') && !trimmed.ends_with(']'))
            {
                let mut fixed = trimmed.to_string();
                if trimmed.starts_with('{') {
                    fixed.push_str("\n}\n");
                } else {
                    fixed.push_str("\n]\n");
                }
                fixed.into_bytes()
            } else {
                content
            };

            let header = format!(
                "HTTP/1.1 200 OK\r\n\
                Content-Type: {}\r\n\
                Content-Length: {}\r\n\
                Access-Control-Allow-Origin: *\r\n\
                Cache-Control: no-cache\r\n\
                Connection: close\r\n\r\n",
                content_type,
                final_bytes.len()
            );
            let _ = stream.write_all(header.as_bytes());
            let _ = stream.write_all(&final_bytes);
            return;
        }
    }

    let file_size = file.metadata().map(|m| m.len()).unwrap_or(0);
    let header = format!(
        "HTTP/1.1 200 OK\r\n\
        Content-Type: {}\r\n\
        Content-Length: {}\r\n\
        Access-Control-Allow-Origin: *\r\n\
        Cache-Control: no-cache\r\n\
        Connection: close\r\n\r\n",
        content_type, file_size
    );

    if stream.write_all(header.as_bytes()).is_ok() {
        let mut buffer = [0u8; 64 * 1024];
        loop {
            match file.read(&mut buffer) {
                Ok(0) => break,
                Ok(n) => {
                    if stream.write_all(&buffer[..n]).is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    }
}

fn start_loopback_server(root: PathBuf, running: Arc<AtomicBool>) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("Failed to bind to 127.0.0.1:0");
    let port = listener.local_addr().expect("Failed to get local addr").port();
    listener.set_nonblocking(true).expect("Cannot set non-blocking");

    let server_root = root.clone();
    let is_running = running.clone();

    thread::spawn(move || {
        while is_running.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((stream, _)) => {
                    let r = server_root.clone();
                    thread::spawn(move || {
                        handle_http_client(stream, &r);
                    });
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(_) => {
                    break;
                }
            }
        }
    });

    port
}

fn launch_app_window(url: &str) -> Option<Child> {
    // 1. Try Chromium App Mode (standalone native window without browser UI)
    if let Ok(child) = Command::new("chromium")
        .arg(format!("--app={}", url))
        .arg("--window-size=1200,800")
        .spawn()
    {
        return Some(child);
    }

    // 2. Try Google Chrome App Mode
    if let Ok(child) = Command::new("google-chrome")
        .arg(format!("--app={}", url))
        .arg("--window-size=1200,800")
        .spawn()
    {
        return Some(child);
    }

    // 3. Fallback to default desktop browser via xdg-open
    if let Ok(child) = Command::new("xdg-open").arg(url).spawn() {
        return Some(child);
    }

    // 4. Fallback to Firefox
    if let Ok(child) = Command::new("firefox").arg(url).spawn() {
        return Some(child);
    }

    None
}

// ---------------------------------------------------------------------------
// Native egui Client Mode (Optional with --egui)
// ---------------------------------------------------------------------------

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
    active_spine_id: Option<u64>,
    spine_instance: Option<SpineInstance>,
    last_frame_time: Instant,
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
            active_spine_id: None,
            spine_instance: None,
            last_frame_time: Instant::now(),
        };

        app.setup_theme(&cc.egui_ctx);
        app.log("Moe Gallery Native Client initialized.");
        app.load_data();

        if let Some(first) = app.characters.first().map(|c| c.id) {
            app.select_character(first, &cc.egui_ctx);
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
        }

        let mut spine_map: HashMap<u64, SpineMeta> = HashMap::new();
        if let Ok(content) = fs::read_to_string(&spine_index_file) {
            let clean = content.trim_start_matches('\u{feff}').trim();
            let repaired = if !clean.ends_with('}') {
                format!("{}\n}}", clean)
            } else {
                clean.to_string()
            };
            if let Ok(raw_map) = serde_json::from_str::<BTreeMap<String, SpineMeta>>(&repaired) {
                for (k, v) in raw_map {
                    if let Ok(id) = k.parse::<u64>() {
                        spine_map.insert(id, v);
                    }
                }
                self.log(format!("Spine index loaded: {} items", spine_map.len()));
            }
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
            }
        }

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

            let mut anims = Vec::new();
            if let Some(ref sm) = s_meta {
                let skel_path = self
                    .base_dir
                    .join(SPINE_DIR)
                    .join(&sm.folder)
                    .join(&sm.skeleton);
                if let Ok(skel_str) = fs::read_to_string(&skel_path) {
                    let clean = skel_str.trim_start_matches('\u{feff}');
                    if let Ok(val) = serde_json::from_str::<serde_json::Value>(clean) {
                        if let Some(anims_obj) = val.get("animations").and_then(|v| v.as_object()) {
                            for k in anims_obj.keys() {
                                anims.push(k.clone());
                            }
                        }
                    }
                }
            }
            anims.sort();

            entries.push(CharacterEntry {
                id,
                name,
                tier_text,
                spine_meta: s_meta,
                art_folder: a_folder,
                animations: anims,
            });
        }

        self.log(format!("Total registered characters: {}", entries.len()));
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

    fn select_character(&mut self, id: u64, ctx: &egui::Context) {
        self.selected_id = Some(id);
        self.cur_level = 1;
        if let Some(entry) = self.characters.iter().find(|c| c.id == id).cloned() {
            self.log(format!("Selected character: {} (ID: {})", entry.name, id));
            self.load_spine_character(&entry, ctx);
        }
    }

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
        let skel_path = folder_path.join(&sm.skeleton);
        let atlas_path = folder_path.join(&sm.atlas);

        let skel_str = match fs::read_to_string(&skel_path) {
            Ok(s) => s,
            Err(e) => {
                self.log(format!("Failed to read skeleton {:?}: {}", skel_path, e));
                self.spine_instance = None;
                self.active_spine_id = None;
                return;
            }
        };

        let atlas_str = match fs::read_to_string(&atlas_path) {
            Ok(s) => s,
            Err(e) => {
                self.log(format!("Failed to read atlas {:?}: {}", atlas_path, e));
                self.spine_instance = None;
                self.active_spine_id = None;
                return;
            }
        };

        let atlas = SpineAtlas::parse(&atlas_str);
        let skeleton = match SpineSkeleton::parse(&skel_str) {
            Some(skel) => skel,
            None => {
                self.log("Failed to parse Spine skeleton JSON.");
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
                let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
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

            let want = anim_names
                .iter()
                .find(|nm| {
                    if let Some(ref r) = re {
                        r.is_match(nm)
                    } else {
                        nm.to_lowercase().contains(&format!("lv{}", target_lv))
                    }
                })
                .or_else(|| {
                    if target_lv == 1 {
                        let re_idle = Regex::new(r"(?i)lv1|idle|loop|stand").ok();
                        anim_names.iter().find(|nm| {
                            if let Some(ref r) = re_idle {
                                r.is_match(nm)
                            } else {
                                false
                            }
                        })
                    } else {
                        None
                    }
                })
                .or_else(|| anim_names.first());

            want.cloned()
        } else {
            None
        };

        if let Some(ref name) = want_anim {
            if let Some(ref mut inst) = self.spine_instance {
                inst.set_animation(name);
            }
            self.log(format!("Playing spine animation: {}", name));
        }
    }

    fn set_level(&mut self, lv: usize) {
        self.cur_level = lv;
        if self.mode == Mode::Spine {
            self.play_spine_level();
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
            self.texture_cache.insert(key, None);
            return None;
        }

        match image::open(&img_path) {
            Ok(img) => {
                let size = [img.width() as usize, img.height() as usize];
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
}

impl eframe::App for MoeGalleryApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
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

        // Left Sidebar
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

                                let bg_color = if is_selected {
                                    Color32::from_rgb(0x8a, 0x5c, 0xff)
                                } else if response.hovered() {
                                    Color32::from_rgb(0x2c, 0x21, 0x41)
                                } else {
                                    Color32::TRANSPARENT
                                };

                                let painter = ui.painter_at(rect);
                                painter.rect_filled(rect, 6.0, bg_color);

                                let text_color = if is_selected {
                                    Color32::WHITE
                                } else {
                                    Color32::from_rgb(0xec, 0xe6, 0xf5)
                                };

                                let name_pos = Pos2::new(rect.min.x + 8.0, rect.center().y);
                                painter.text(
                                    name_pos,
                                    egui::Align2::LEFT_CENTER,
                                    &entry.name,
                                    FontId::proportional(14.0),
                                    text_color,
                                );

                                if !entry.tier_text.is_empty() {
                                    let tier_pos = Pos2::new(rect.max.x - 8.0, rect.center().y);
                                    painter.text(
                                        tier_pos,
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

        // Main Central Panel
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
                    if let Some(ref char_entry) = selected_char {
                        self.load_spine_character(char_entry, ctx);
                    }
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

                egui::Frame::none()
                    .fill(Color32::from_rgb(0x14, 0x10, 0x1c))
                    .rounding(10.0)
                    .show(ui, |ui| {
                        ui.set_min_height(available_height.max(200.0));
                        let viewport_rect = ui.available_rect_before_wrap();

                        match self.mode {
                            Mode::Spine => {
                                if let Some(ref inst) = self.spine_instance {
                                    inst.render(ui, viewport_rect);
                                } else {
                                    ui.centered_and_justified(|ui| {
                                        ui.label(
                                            RichText::new("No Spine animation data available")
                                                .color(Color32::from_rgb(0xa9, 0x9e, 0xc4)),
                                        );
                                    });
                                }
                            }
                            Mode::Art => {
                                if let Some(ref art_folder) = char_entry.art_folder {
                                    let level = self.cur_level;
                                    let art_tex = self.get_art_image(ctx, art_folder, level);

                                    if let Some(tex) = art_tex {
                                        ui.centered_and_justified(|ui| {
                                            let aspect = tex.size.x / tex.size.y.max(1.0);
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

// ---------------------------------------------------------------------------
// Main Program Entrypoint
// ---------------------------------------------------------------------------

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().collect();

    // Mode A: Native egui window (requested via --egui)
    if args.iter().any(|a| a == "--egui") {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default()
                .with_title("Attack on Moe H - Gallery (Native egui)")
                .with_inner_size([1100.0, 700.0])
                .with_min_inner_size([700.0, 500.0]),
            ..Default::default()
        };

        eframe::run_native(
            "Moe Gallery Rust",
            options,
            Box::new(|cc| Ok(Box::new(MoeGalleryApp::new(cc)))),
        )
        .map_err(|e| format!("{:?}", e))?;
        return Ok(());
    }

    // Mode B: Default Desktop Application (Runs gallery2.html in dedicated App Window with full Spine WebGL)
    println!("============================================================");
    println!("  Attack on Moe H - Gallery (Rust Standalone Application)   ");
    println!("  No external server required. Full Spine WebGL enabled.   ");
    println!("============================================================");

    let cur_dir = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let is_running = Arc::new(AtomicBool::new(true));

    let port = start_loopback_server(cur_dir, is_running.clone());
    let app_url = format!("http://127.0.0.1:{}/gallery2.html", port);

    println!("[INFO] Internal engine active on port {}", port);
    println!("[INFO] Launching application: {}", app_url);

    if args.iter().any(|a| a == "--server-only") {
        println!("[INFO] Running in server-only mode. Press Ctrl+C to terminate.");
        while is_running.load(Ordering::Relaxed) {
            thread::sleep(std::time::Duration::from_millis(500));
        }
        return Ok(());
    }

    // Launch desktop window
    if let Some(mut child) = launch_app_window(&app_url) {
        println!("[INFO] Application window opened. Close window to exit.");
        let _ = child.wait();
        println!("[INFO] Application window closed. Shutting down.");
    } else {
        println!("[WARN] Could not find chromium or browser launcher.");
        println!("[INFO] Please open this address in your browser: {}", app_url);
        println!("[INFO] Press Ctrl+C to exit.");
        while is_running.load(Ordering::Relaxed) {
            thread::sleep(std::time::Duration::from_millis(500));
        }
    }

    is_running.store(false, Ordering::Relaxed);
    Ok(())
}
