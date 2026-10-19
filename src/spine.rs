#![allow(dead_code)]

use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, Vec2};
use serde_json::Value;
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct AtlasRegion {
    pub name: String,
    pub page_name: String,
    pub rotate: bool,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub orig_width: f32,
    pub orig_height: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub u: f32,
    pub v: f32,
    pub u2: f32,
    pub v2: f32,
}

#[derive(Debug, Clone)]
pub struct AtlasPage {
    pub name: String,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone)]
pub struct SpineAtlas {
    pub pages: Vec<AtlasPage>,
    pub regions: HashMap<String, AtlasRegion>,
}

fn parse_pair(s: Option<&String>) -> (f32, f32) {
    if let Some(s) = s {
        let parts: Vec<&str> = s.split(',').map(|p| p.trim()).collect();
        if parts.len() == 2 {
            let x = parts[0].parse::<f32>().unwrap_or(0.0);
            let y = parts[1].parse::<f32>().unwrap_or(0.0);
            return (x, y);
        }
    }
    (0.0, 0.0)
}

impl SpineAtlas {
    pub fn parse(content: &str) -> Self {
        let mut pages = Vec::new();
        let mut regions = HashMap::new();
        let mut current_page: Option<AtlasPage> = None;
        let mut current_region_name: Option<String> = None;
        let mut current_region_props: HashMap<String, String> = HashMap::new();

        let flush_region = |page: &Option<AtlasPage>,
                            name: &Option<String>,
                            props: &HashMap<String, String>,
                            regions: &mut HashMap<String, AtlasRegion>| {
            if let (Some(page), Some(name)) = (page, name) {
                let rotate = props.get("rotate").map(|v| v == "true").unwrap_or(false);
                let (x, y) = parse_pair(props.get("xy"));
                let (w, h) = parse_pair(props.get("size"));
                let (ow, oh) = parse_pair(props.get("orig"));
                let (ox, oy) = parse_pair(props.get("offset"));

                let u = x / page.width;
                let v = y / page.height;
                let (u2, v2) = if rotate {
                    ((x + h) / page.width, (y + w) / page.height)
                } else {
                    ((x + w) / page.width, (y + h) / page.height)
                };

                regions.insert(
                    name.clone(),
                    AtlasRegion {
                        name: name.clone(),
                        page_name: page.name.clone(),
                        rotate,
                        x,
                        y,
                        width: w,
                        height: h,
                        orig_width: ow,
                        orig_height: oh,
                        offset_x: ox,
                        offset_y: oy,
                        u,
                        v,
                        u2,
                        v2,
                    },
                );
            }
        };

        for raw_line in content.lines() {
            let line = raw_line.trim();
            if line.is_empty() {
                flush_region(&current_page, &current_region_name, &current_region_props, &mut regions);
                current_region_name = None;
                current_region_props.clear();
            } else if line.ends_with(".png") {
                flush_region(&current_page, &current_region_name, &current_region_props, &mut regions);
                current_region_name = None;
                current_region_props.clear();
                let page = AtlasPage {
                    name: line.to_string(),
                    width: 1024.0,
                    height: 1024.0,
                };
                current_page = Some(page.clone());
                pages.push(page);
            } else if line.starts_with("size:") {
                let size_str = line["size:".len()..].trim().to_string();
                let (w, h) = parse_pair(Some(&size_str));
                if let Some(ref mut page) = current_page {
                    page.width = if w > 0.0 { w } else { 1024.0 };
                    page.height = if h > 0.0 { h } else { 1024.0 };
                    if let Some(last) = pages.last_mut() {
                        last.width = page.width;
                        last.height = page.height;
                    }
                }
            } else if line.contains(':') {
                if let Some((k, v)) = line.split_once(':') {
                    current_region_props.insert(k.trim().to_string(), v.trim().to_string());
                }
            } else {
                flush_region(&current_page, &current_region_name, &current_region_props, &mut regions);
                current_region_name = Some(line.to_string());
                current_region_props.clear();
            }
        }
        flush_region(&current_page, &current_region_name, &current_region_props, &mut regions);

        SpineAtlas { pages, regions }
    }
}

#[derive(Debug, Clone)]
pub struct BoneData {
    pub index: usize,
    pub name: String,
    pub parent: Option<usize>,
    pub x: f32,
    pub y: f32,
    pub rotation: f32,
    pub scale_x: f32,
    pub scale_y: f32,
}

#[derive(Debug, Clone)]
pub struct SlotData {
    pub index: usize,
    pub name: String,
    pub bone_index: usize,
    pub default_attachment: Option<String>,
}

#[derive(Debug, Clone)]
pub enum AttachmentData {
    Region {
        name: String,
        path: String,
        x: f32,
        y: f32,
        rotation: f32,
        scale_x: f32,
        scale_y: f32,
        width: f32,
        height: f32,
    },
    Mesh {
        name: String,
        path: String,
        uvs: Vec<f32>,
        triangles: Vec<u16>,
        vertices: Vec<f32>,
        width: f32,
        height: f32,
    },
}

#[derive(Debug, Clone)]
pub struct RotateKeyframe {
    pub time: f32,
    pub angle: f32,
}

#[derive(Debug, Clone)]
pub struct TranslateKeyframe {
    pub time: f32,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone)]
pub struct ScaleKeyframe {
    pub time: f32,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, Default)]
pub struct BoneTimeline {
    pub rotate: Vec<RotateKeyframe>,
    pub translate: Vec<TranslateKeyframe>,
    pub scale: Vec<ScaleKeyframe>,
}

#[derive(Debug, Clone)]
pub struct SlotAttachmentKeyframe {
    pub time: f32,
    pub name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct AnimationData {
    pub name: String,
    pub duration: f32,
    pub bones: HashMap<usize, BoneTimeline>,
    pub slots: HashMap<usize, Vec<SlotAttachmentKeyframe>>,
}

#[derive(Debug, Clone, Copy)]
pub struct WorldMatrix {
    pub wa: f32,
    pub wb: f32,
    pub wx: f32,
    pub wc: f32,
    pub wd: f32,
    pub wy: f32,
}

impl Default for WorldMatrix {
    fn default() -> Self {
        Self {
            wa: 1.0,
            wb: 0.0,
            wx: 0.0,
            wc: 0.0,
            wd: 1.0,
            wy: 0.0,
        }
    }
}

pub struct SpineSkeleton {
    pub width: f32,
    pub height: f32,
    pub bones: Vec<BoneData>,
    pub slots: Vec<SlotData>,
    pub attachments: HashMap<String, HashMap<String, AttachmentData>>, // slot_name -> (att_name -> Attachment)
    pub animations: HashMap<String, AnimationData>,
    pub animation_names: Vec<String>,
}

impl SpineSkeleton {
    pub fn parse(json_str: &str) -> Option<Self> {
        let clean = json_str.trim_start_matches('\u{feff}');
        let val: Value = serde_json::from_str(clean).ok()?;

        let skel_obj = val.get("skeleton");
        let width = skel_obj
            .and_then(|s| s.get("width"))
            .and_then(|v| v.as_f64())
            .unwrap_or(800.0) as f32;
        let height = skel_obj
            .and_then(|s| s.get("height"))
            .and_then(|v| v.as_f64())
            .unwrap_or(800.0) as f32;

        let raw_bones = val.get("bones")?.as_array()?;
        let mut bones = Vec::new();
        let mut bone_name_map = HashMap::new();

        for (i, b) in raw_bones.iter().enumerate() {
            let name = b.get("name")?.as_str()?.to_string();
            bone_name_map.insert(name.clone(), i);
            let x = b.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let y = b.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let rotation = b.get("rotation").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let scale_x = b.get("scaleX").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
            let scale_y = b.get("scaleY").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;

            bones.push(BoneData {
                index: i,
                name,
                parent: None,
                x,
                y,
                rotation,
                scale_x,
                scale_y,
            });
        }

        // Link parent indices
        for (i, b) in raw_bones.iter().enumerate() {
            if let Some(p_name) = b.get("parent").and_then(|v| v.as_str()) {
                if let Some(&p_idx) = bone_name_map.get(p_name) {
                    bones[i].parent = Some(p_idx);
                }
            }
        }

        let raw_slots = val.get("slots")?.as_array()?;
        let mut slots = Vec::new();
        let mut slot_name_map = HashMap::new();

        for (i, s) in raw_slots.iter().enumerate() {
            let name = s.get("name")?.as_str()?.to_string();
            let bone_name = s.get("bone")?.as_str()?;
            let bone_index = *bone_name_map.get(bone_name).unwrap_or(&0);
            let default_attachment = s
                .get("attachment")
                .and_then(|v| v.as_str())
                .map(|v| v.to_string());

            slot_name_map.insert(name.clone(), i);
            slots.push(SlotData {
                index: i,
                name,
                bone_index,
                default_attachment,
            });
        }

        // Parse skins
        let mut attachments: HashMap<String, HashMap<String, AttachmentData>> = HashMap::new();
        if let Some(skins) = val.get("skins") {
            let parse_skin_map = |skin_obj: &serde_json::Map<String, Value>,
                                  atts: &mut HashMap<String, HashMap<String, AttachmentData>>| {
                for (slot_name, att_map_val) in skin_obj {
                    if let Some(att_map) = att_map_val.as_object() {
                        let slot_entry = atts.entry(slot_name.clone()).or_default();
                        for (att_name, att_val) in att_map {
                            let att_type = att_val
                                .get("type")
                                .and_then(|v| v.as_str())
                                .unwrap_or("region");
                            let path = att_val
                                .get("path")
                                .and_then(|v| v.as_str())
                                .unwrap_or(att_name)
                                .to_string();

                            if att_type == "mesh" || att_type == "linkedmesh" {
                                let uvs = att_val
                                    .get("uvs")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| arr.iter().filter_map(|x| x.as_f64().map(|n| n as f32)).collect())
                                    .unwrap_or_default();

                                let triangles = att_val
                                    .get("triangles")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| arr.iter().filter_map(|x| x.as_u64().map(|n| n as u16)).collect())
                                    .unwrap_or_default();

                                let vertices = att_val
                                    .get("vertices")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| arr.iter().filter_map(|x| x.as_f64().map(|n| n as f32)).collect())
                                    .unwrap_or_default();

                                let width = att_val.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                let height = att_val.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;

                                slot_entry.insert(
                                    att_name.clone(),
                                    AttachmentData::Mesh {
                                        name: att_name.clone(),
                                        path,
                                        uvs,
                                        triangles,
                                        vertices,
                                        width,
                                        height,
                                    },
                                );
                            } else if att_type == "region" {
                                let x = att_val.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                let y = att_val.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                let rotation = att_val.get("rotation").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                let scale_x = att_val.get("scaleX").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                                let scale_y = att_val.get("scaleY").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                                let width = att_val.get("width").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                let height = att_val.get("height").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;

                                slot_entry.insert(
                                    att_name.clone(),
                                    AttachmentData::Region {
                                        name: att_name.clone(),
                                        path,
                                        x,
                                        y,
                                        rotation,
                                        scale_x,
                                        scale_y,
                                        width,
                                        height,
                                    },
                                );
                            }
                        }
                    }
                }
            };

            if let Some(skin_list) = skins.as_array() {
                for s in skin_list {
                    if let Some(att_obj) = s.get("attachments").and_then(|v| v.as_object()) {
                        parse_skin_map(att_obj, &mut attachments);
                    }
                }
            } else if let Some(skin_dict) = skins.as_object() {
                for (_name, s) in skin_dict {
                    if let Some(att_obj) = s.as_object() {
                        parse_skin_map(att_obj, &mut attachments);
                    }
                }
            }
        }

        // Parse animations
        let mut animations = HashMap::new();
        let mut animation_names = Vec::new();

        if let Some(anim_map) = val.get("animations").and_then(|v| v.as_object()) {
            for (anim_name, anim_val) in anim_map {
                let mut duration: f32 = 0.0;
                let mut bone_timelines = HashMap::new();
                let mut slot_timelines = HashMap::new();

                if let Some(b_map) = anim_val.get("bones").and_then(|v| v.as_object()) {
                    for (b_name, b_data) in b_map {
                        if let Some(&b_idx) = bone_name_map.get(b_name) {
                            let mut timeline = BoneTimeline::default();

                            if let Some(rot_arr) = b_data.get("rotate").and_then(|v| v.as_array()) {
                                for r in rot_arr {
                                    let time = r.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    let angle = r.get("angle").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    if time > duration {
                                        duration = time;
                                    }
                                    timeline.rotate.push(RotateKeyframe { time, angle });
                                }
                            }

                            if let Some(tr_arr) = b_data.get("translate").and_then(|v| v.as_array()) {
                                for tr in tr_arr {
                                    let time = tr.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    let x = tr.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    let y = tr.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    if time > duration {
                                        duration = time;
                                    }
                                    timeline.translate.push(TranslateKeyframe { time, x, y });
                                }
                            }

                            if let Some(sc_arr) = b_data.get("scale").and_then(|v| v.as_array()) {
                                for sc in sc_arr {
                                    let time = sc.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    let x = sc.get("x").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                                    let y = sc.get("y").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                                    if time > duration {
                                        duration = time;
                                    }
                                    timeline.scale.push(ScaleKeyframe { time, x, y });
                                }
                            }

                            bone_timelines.insert(b_idx, timeline);
                        }
                    }
                }

                if let Some(s_map) = anim_val.get("slots").and_then(|v| v.as_object()) {
                    for (s_name, s_data) in s_map {
                        if let Some(&s_idx) = slot_name_map.get(s_name) {
                            if let Some(att_arr) = s_data.get("attachment").and_then(|v| v.as_array()) {
                                let mut list = Vec::new();
                                for a in att_arr {
                                    let time = a.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    let name = a
                                        .get("name")
                                        .and_then(|v| v.as_str())
                                        .map(|v| v.to_string());
                                    if time > duration {
                                        duration = time;
                                    }
                                    list.push(SlotAttachmentKeyframe { time, name });
                                }
                                slot_timelines.insert(s_idx, list);
                            }
                        }
                    }
                }

                if duration <= 0.0 {
                    duration = 1.0;
                }

                animation_names.push(anim_name.clone());
                animations.insert(
                    anim_name.clone(),
                    AnimationData {
                        name: anim_name.clone(),
                        duration,
                        bones: bone_timelines,
                        slots: slot_timelines,
                    },
                );
            }
        }

        animation_names.sort();

        Some(SpineSkeleton {
            width,
            height,
            bones,
            slots,
            attachments,
            animations,
            animation_names,
        })
    }
}

pub struct SpineInstance {
    pub skeleton: SpineSkeleton,
    pub atlas: SpineAtlas,
    pub textures: HashMap<String, TextureHandle>,
    pub active_anim: Option<String>,
    pub anim_time: f32,
    pub bounds_cache: Option<(Pos2, Vec2)>, // (center, size)
}

impl SpineInstance {
    pub fn new(
        skeleton: SpineSkeleton,
        atlas: SpineAtlas,
        textures: HashMap<String, TextureHandle>,
    ) -> Self {
        let first_anim = skeleton.animation_names.first().cloned();
        let mut inst = Self {
            skeleton,
            atlas,
            textures,
            active_anim: first_anim,
            anim_time: 0.0,
            bounds_cache: None,
        };
        inst.compute_bounds();
        inst
    }

    pub fn set_animation(&mut self, anim_name: &str) {
        if self.skeleton.animations.contains_key(anim_name) {
            self.active_anim = Some(anim_name.to_string());
            self.anim_time = 0.0;
        }
    }

    pub fn update(&mut self, delta_seconds: f32) {
        if let Some(ref name) = self.active_anim {
            if let Some(anim) = self.skeleton.animations.get(name) {
                self.anim_time += delta_seconds;
                if self.anim_time > anim.duration {
                    self.anim_time = self.anim_time % anim.duration;
                }
            }
        }
    }

    fn compute_bounds(&mut self) {
        let world_mats = self.evaluate_bones(0.0);
        let mut min_x = f32::MAX;
        let mut min_y = f32::MAX;
        let mut max_x = f32::MIN;
        let mut max_y = f32::MIN;

        for slot in &self.skeleton.slots {
            let att_name = slot.default_attachment.as_ref();
            if let Some(att_name) = att_name {
                if let Some(slot_atts) = self.skeleton.attachments.get(&slot.name) {
                    if let Some(att) = slot_atts.get(att_name) {
                        let bone_mat = world_mats[slot.bone_index];
                        match att {
                            AttachmentData::Region {
                                x,
                                y,
                                rotation,
                                scale_x,
                                scale_y,
                                width,
                                height,
                                path,
                                ..
                            } => {
                                if let Some(reg) = self.atlas.regions.get(path) {
                                    let corners = self.compute_region_corners(
                                        bone_mat,
                                        *x,
                                        *y,
                                        *rotation,
                                        *scale_x,
                                        *scale_y,
                                        *width,
                                        *height,
                                        reg,
                                    );
                                    for p in corners {
                                        min_x = min_x.min(p.x);
                                        min_y = min_y.min(p.y);
                                        max_x = max_x.max(p.x);
                                        max_y = max_y.max(p.y);
                                    }
                                }
                            }
                            AttachmentData::Mesh {
                                vertices,
                                uvs,
                                ..
                            } => {
                                let num_verts = uvs.len() / 2;
                                if vertices.len() == uvs.len() {
                                    for i in 0..num_verts {
                                        let vx = vertices[i * 2];
                                        let vy = vertices[i * 2 + 1];
                                        let px = vx * bone_mat.wa + vy * bone_mat.wb + bone_mat.wx;
                                        let py = vx * bone_mat.wc + vy * bone_mat.wd + bone_mat.wy;
                                        min_x = min_x.min(px);
                                        min_y = min_y.min(py);
                                        max_x = max_x.max(px);
                                        max_y = max_y.max(py);
                                    }
                                } else {
                                    let mut v_idx = 0;
                                    for _ in 0..num_verts {
                                        let count = vertices[v_idx] as usize;
                                        v_idx += 1;
                                        let mut px = 0.0;
                                        let mut py = 0.0;
                                        for _ in 0..count {
                                            let b_idx = vertices[v_idx] as usize;
                                            let bx = vertices[v_idx + 1];
                                            let by = vertices[v_idx + 2];
                                            let weight = vertices[v_idx + 3];
                                            v_idx += 4;
                                            if let Some(b_mat) = world_mats.get(b_idx) {
                                                px += weight * (bx * b_mat.wa + by * b_mat.wb + b_mat.wx);
                                                py += weight * (bx * b_mat.wc + by * b_mat.wd + b_mat.wy);
                                            }
                                        }
                                        min_x = min_x.min(px);
                                        min_y = min_y.min(py);
                                        max_x = max_x.max(px);
                                        max_y = max_y.max(py);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if min_x < max_x && min_y < max_y {
            let cx = (min_x + max_x) * 0.5;
            let cy = (min_y + max_y) * 0.5;
            let w = (max_x - min_x) * 1.25;
            let h = (max_y - min_y) * 1.25;
            self.bounds_cache = Some((Pos2::new(cx, cy), Vec2::new(w.max(50.0), h.max(50.0))));
        } else {
            self.bounds_cache = Some((
                Pos2::new(0.0, 0.0),
                Vec2::new(self.skeleton.width * 1.25, self.skeleton.height * 1.25),
            ));
        }
    }

    fn evaluate_bones(&self, time: f32) -> Vec<WorldMatrix> {
        let anim = self
            .active_anim
            .as_ref()
            .and_then(|name| self.skeleton.animations.get(name));

        let num_bones = self.skeleton.bones.len();
        let mut world_mats = vec![WorldMatrix::default(); num_bones];

        for i in 0..num_bones {
            let b = &self.skeleton.bones[i];
            let mut anim_rot = 0.0;
            let mut anim_x = 0.0;
            let mut anim_y = 0.0;
            let mut anim_sx = 1.0;
            let mut anim_sy = 1.0;

            if let Some(anim) = anim {
                if let Some(timeline) = anim.bones.get(&i) {
                    // Rotate
                    if !timeline.rotate.is_empty() {
                        anim_rot = interpolate_rotation(&timeline.rotate, time);
                    }
                    // Translate
                    if !timeline.translate.is_empty() {
                        let (tx, ty) = interpolate_translation(&timeline.translate, time);
                        anim_x = tx;
                        anim_y = ty;
                    }
                    // Scale
                    if !timeline.scale.is_empty() {
                        let (sx, sy) = interpolate_scale(&timeline.scale, time);
                        anim_sx = sx;
                        anim_sy = sy;
                    }
                }
            }

            let rad = (b.rotation + anim_rot).to_radians();
            let cos = rad.cos();
            let sin = rad.sin();
            let sx = b.scale_x * anim_sx;
            let sy = b.scale_y * anim_sy;

            let la = cos * sx;
            let lb = -sin * sy;
            let lc = sin * sx;
            let ld = cos * sy;
            let lx = b.x + anim_x;
            let ly = b.y + anim_y;

            if let Some(p_idx) = b.parent {
                let p = world_mats[p_idx];
                world_mats[i] = WorldMatrix {
                    wa: p.wa * la + p.wb * lc,
                    wb: p.wa * lb + p.wb * ld,
                    wx: p.wa * lx + p.wb * ly + p.wx,
                    wc: p.wc * la + p.wd * lc,
                    wd: p.wc * lb + p.wd * ld,
                    wy: p.wc * lx + p.wd * ly + p.wy,
                };
            } else {
                world_mats[i] = WorldMatrix {
                    wa: la,
                    wb: lb,
                    wx: lx,
                    wc: lc,
                    wd: ld,
                    wy: ly,
                };
            }
        }

        world_mats
    }

    fn compute_region_corners(
        &self,
        b: WorldMatrix,
        att_x: f32,
        att_y: f32,
        att_rot: f32,
        scale_x: f32,
        scale_y: f32,
        width: f32,
        height: f32,
        region: &AtlasRegion,
    ) -> [Pos2; 4] {
        let region_scale_x = (width / region.orig_width.max(1.0)) * scale_x;
        let region_scale_y = (height / region.orig_height.max(1.0)) * scale_y;
        let local_x = -width / 2.0 * scale_x + region.offset_x * region_scale_x;
        let local_y = -height / 2.0 * scale_y + region.offset_y * region_scale_y;
        let local_x2 = local_x + region.width * region_scale_x;
        let local_y2 = local_y + region.height * region_scale_y;

        let rad = att_rot.to_radians();
        let cos = rad.cos();
        let sin = rad.sin();

        let lx_cos = local_x * cos + att_x;
        let lx_sin = local_x * sin;
        let ly_cos = local_y * cos + att_y;
        let ly_sin = local_y * sin;
        let lx2_cos = local_x2 * cos + att_x;
        let lx2_sin = local_x2 * sin;
        let ly2_cos = local_y2 * cos + att_y;
        let ly2_sin = local_y2 * sin;

        let ox1 = lx_cos - ly_sin;
        let oy1 = ly_cos + lx_sin;
        let ox2 = lx_cos - ly2_sin;
        let oy2 = ly2_cos + lx_sin;
        let ox3 = lx2_cos - ly2_sin;
        let oy3 = ly2_cos + lx2_sin;
        let ox4 = lx2_cos - ly_sin;
        let oy4 = ly_cos + lx2_sin;

        [
            Pos2::new(ox1 * b.wa + oy1 * b.wb + b.wx, ox1 * b.wc + oy1 * b.wd + b.wy),
            Pos2::new(ox2 * b.wa + oy2 * b.wb + b.wx, ox2 * b.wc + oy2 * b.wd + b.wy),
            Pos2::new(ox3 * b.wa + oy3 * b.wb + b.wx, ox3 * b.wc + oy3 * b.wd + b.wy),
            Pos2::new(ox4 * b.wa + oy4 * b.wb + b.wx, ox4 * b.wc + oy4 * b.wd + b.wy),
        ]
    }

    pub fn render(&self, ui: &mut egui::Ui, viewport_rect: Rect) {
        let (bounds_center, bounds_size) = self.bounds_cache.unwrap_or((
            Pos2::new(0.0, 0.0),
            Vec2::new(self.skeleton.width * 1.25, self.skeleton.height * 1.25),
        ));

        let ca = viewport_rect.width() / viewport_rect.height().max(1.0);
        let mut ww = bounds_size.x;
        let mut wh = bounds_size.y;
        if ww / wh > ca {
            wh = ww / ca;
        } else {
            ww = wh * ca;
        }

        let scale = (viewport_rect.width() / ww).min(viewport_rect.height() / wh);

        let to_screen = |p: Pos2| -> Pos2 {
            let sx = viewport_rect.center().x + (p.x - bounds_center.x) * scale;
            let sy = viewport_rect.center().y - (p.y - bounds_center.y) * scale;
            Pos2::new(sx, sy)
        };

        let world_mats = self.evaluate_bones(self.anim_time);
        let anim = self
            .active_anim
            .as_ref()
            .and_then(|name| self.skeleton.animations.get(name));

        // Group into meshes by texture to avoid constant mesh recreation
        let mut current_mesh: Option<(String, egui::Mesh)> = None;

        let flush_mesh = |current: &mut Option<(String, egui::Mesh)>,
                          _textures: &HashMap<String, TextureHandle>,
                          painter: &egui::Painter| {
            if let Some((_page_name, mesh)) = current.take() {
                if !mesh.is_empty() {
                    painter.add(egui::Shape::mesh(mesh));
                }
            }
        };

        for slot in &self.skeleton.slots {
            // Determine active attachment for this slot at current anim_time
            let mut active_att_name = slot.default_attachment.clone();

            if let Some(anim) = anim {
                if let Some(slot_kf) = anim.slots.get(&slot.index) {
                    for kf in slot_kf {
                        if kf.time <= self.anim_time {
                            active_att_name = kf.name.clone();
                        } else {
                            break;
                        }
                    }
                }
            }

            let att_name = match active_att_name {
                Some(name) => name,
                None => continue,
            };

            let slot_atts = match self.skeleton.attachments.get(&slot.name) {
                Some(atts) => atts,
                None => continue,
            };

            let att = match slot_atts.get(&att_name) {
                Some(a) => a,
                None => continue,
            };

            let bone_mat = world_mats[slot.bone_index];

            match att {
                AttachmentData::Region {
                    x,
                    y,
                    rotation,
                    scale_x,
                    scale_y,
                    width,
                    height,
                    path,
                    ..
                } => {
                    let region = match self.atlas.regions.get(path) {
                        Some(r) => r,
                        None => continue,
                    };

                    let tex_handle = match self.textures.get(&region.page_name) {
                        Some(t) => t,
                        None => continue,
                    };

                    // Switch mesh if texture page changed
                    if let Some((ref cur_page, _)) = current_mesh {
                        if cur_page != &region.page_name {
                            flush_mesh(&mut current_mesh, &self.textures, ui.painter());
                        }
                    }

                    if current_mesh.is_none() {
                        current_mesh = Some((
                            region.page_name.clone(),
                            egui::Mesh::with_texture(tex_handle.id()),
                        ));
                    }

                    let corners = self.compute_region_corners(
                        bone_mat,
                        *x,
                        *y,
                        *rotation,
                        *scale_x,
                        *scale_y,
                        *width,
                        *height,
                        region,
                    );

                    let p1 = to_screen(corners[0]);
                    let p2 = to_screen(corners[1]);
                    let p3 = to_screen(corners[2]);
                    let p4 = to_screen(corners[3]);

                    let (uv1, uv2, uv3, uv4) = if region.rotate {
                        (
                            Pos2::new(region.u, region.v2),
                            Pos2::new(region.u, region.v),
                            Pos2::new(region.u2, region.v),
                            Pos2::new(region.u2, region.v2),
                        )
                    } else {
                        (
                            Pos2::new(region.u, region.v2),
                            Pos2::new(region.u, region.v),
                            Pos2::new(region.u2, region.v),
                            Pos2::new(region.u2, region.v2),
                        )
                    };

                    if let Some((_, ref mut mesh)) = current_mesh {
                        let base_idx = mesh.vertices.len() as u32;
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p1,
                            uv: uv1,
                            color: Color32::WHITE,
                        });
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p2,
                            uv: uv2,
                            color: Color32::WHITE,
                        });
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p3,
                            uv: uv3,
                            color: Color32::WHITE,
                        });
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p4,
                            uv: uv4,
                            color: Color32::WHITE,
                        });

                        mesh.add_triangle(base_idx, base_idx + 1, base_idx + 2);
                        mesh.add_triangle(base_idx + 2, base_idx + 3, base_idx);
                    }
                }
                AttachmentData::Mesh {
                    path,
                    uvs,
                    triangles,
                    vertices,
                    ..
                } => {
                    let region = match self.atlas.regions.get(path) {
                        Some(r) => r,
                        None => continue,
                    };

                    let tex_handle = match self.textures.get(&region.page_name) {
                        Some(t) => t,
                        None => continue,
                    };

                    if let Some((ref cur_page, _)) = current_mesh {
                        if cur_page != &region.page_name {
                            flush_mesh(&mut current_mesh, &self.textures, ui.painter());
                        }
                    }

                    if current_mesh.is_none() {
                        current_mesh = Some((
                            region.page_name.clone(),
                            egui::Mesh::with_texture(tex_handle.id()),
                        ));
                    }

                    let num_verts = uvs.len() / 2;
                    let tex_size = tex_handle.size_vec2();

                    if let Some((_, ref mut mesh)) = current_mesh {
                        let base_idx = mesh.vertices.len() as u32;

                        if vertices.len() == uvs.len() {
                            // Non-weighted mesh
                            for i in 0..num_verts {
                                let vx = vertices[i * 2];
                                let vy = vertices[i * 2 + 1];
                                let px = vx * bone_mat.wa + vy * bone_mat.wb + bone_mat.wx;
                                let py = vx * bone_mat.wc + vy * bone_mat.wd + bone_mat.wy;
                                let screen_pos = to_screen(Pos2::new(px, py));

                                let mu = uvs[i * 2];
                                let mv = uvs[i * 2 + 1];
                                let (u, v) = compute_mesh_uv(region, mu, mv, tex_size);

                                mesh.vertices.push(egui::epaint::Vertex {
                                    pos: screen_pos,
                                    uv: Pos2::new(u, v),
                                    color: Color32::WHITE,
                                });
                            }
                        } else {
                            // Weighted mesh
                            let mut v_idx = 0;
                            for i in 0..num_verts {
                                let count = vertices[v_idx] as usize;
                                v_idx += 1;
                                let mut px = 0.0;
                                let mut py = 0.0;
                                for _ in 0..count {
                                    let b_idx = vertices[v_idx] as usize;
                                    let bx = vertices[v_idx + 1];
                                    let by = vertices[v_idx + 2];
                                    let weight = vertices[v_idx + 3];
                                    v_idx += 4;
                                    if let Some(b_mat) = world_mats.get(b_idx) {
                                        px += weight * (bx * b_mat.wa + by * b_mat.wb + b_mat.wx);
                                        py += weight * (bx * b_mat.wc + by * b_mat.wd + b_mat.wy);
                                    }
                                }
                                let screen_pos = to_screen(Pos2::new(px, py));

                                let mu = uvs[i * 2];
                                let mv = uvs[i * 2 + 1];
                                let (u, v) = compute_mesh_uv(region, mu, mv, tex_size);

                                mesh.vertices.push(egui::epaint::Vertex {
                                    pos: screen_pos,
                                    uv: Pos2::new(u, v),
                                    color: Color32::WHITE,
                                });
                            }
                        }

                        for chunk in triangles.chunks(3) {
                            if chunk.len() == 3 {
                                mesh.add_triangle(
                                    base_idx + chunk[0] as u32,
                                    base_idx + chunk[1] as u32,
                                    base_idx + chunk[2] as u32,
                                );
                            }
                        }
                    }
                }
            }
        }

        flush_mesh(&mut current_mesh, &self.textures, ui.painter());
    }
}

fn compute_mesh_uv(region: &AtlasRegion, mu: f32, mv: f32, tex_size: Vec2) -> (f32, f32) {
    if region.rotate {
        let width = region.orig_height / tex_size.x;
        let height = region.orig_width / tex_size.y;
        (region.u + mv * width, region.v + (1.0 - mu) * height)
    } else {
        let u0 = region.u - region.offset_x / tex_size.x;
        let v0 = region.v - (region.orig_height - region.offset_y - region.height) / tex_size.y;
        let width = region.orig_width / tex_size.x;
        let height = region.orig_height / tex_size.y;
        (u0 + mu * width, v0 + mv * height)
    }
}

fn interpolate_rotation(keyframes: &[RotateKeyframe], time: f32) -> f32 {
    if keyframes.is_empty() {
        return 0.0;
    }
    if keyframes.len() == 1 || time <= keyframes[0].time {
        return keyframes[0].angle;
    }
    if time >= keyframes.last().unwrap().time {
        return keyframes.last().unwrap().angle;
    }

    for i in 0..keyframes.len() - 1 {
        let k0 = &keyframes[i];
        let k1 = &keyframes[i + 1];
        if time >= k0.time && time < k1.time {
            let frac = (time - k0.time) / (k1.time - k0.time);
            return k0.angle + (k1.angle - k0.angle) * frac;
        }
    }
    keyframes.last().unwrap().angle
}

fn interpolate_translation(keyframes: &[TranslateKeyframe], time: f32) -> (f32, f32) {
    if keyframes.is_empty() {
        return (0.0, 0.0);
    }
    if keyframes.len() == 1 || time <= keyframes[0].time {
        return (keyframes[0].x, keyframes[0].y);
    }
    if time >= keyframes.last().unwrap().time {
        let last = keyframes.last().unwrap();
        return (last.x, last.y);
    }

    for i in 0..keyframes.len() - 1 {
        let k0 = &keyframes[i];
        let k1 = &keyframes[i + 1];
        if time >= k0.time && time < k1.time {
            let frac = (time - k0.time) / (k1.time - k0.time);
            let x = k0.x + (k1.x - k0.x) * frac;
            let y = k0.y + (k1.y - k0.y) * frac;
            return (x, y);
        }
    }
    let last = keyframes.last().unwrap();
    (last.x, last.y)
}

fn interpolate_scale(keyframes: &[ScaleKeyframe], time: f32) -> (f32, f32) {
    if keyframes.is_empty() {
        return (1.0, 1.0);
    }
    if keyframes.len() == 1 || time <= keyframes[0].time {
        return (keyframes[0].x, keyframes[0].y);
    }
    if time >= keyframes.last().unwrap().time {
        let last = keyframes.last().unwrap();
        return (last.x, last.y);
    }

    for i in 0..keyframes.len() - 1 {
        let k0 = &keyframes[i];
        let k1 = &keyframes[i + 1];
        if time >= k0.time && time < k1.time {
            let frac = (time - k0.time) / (k1.time - k0.time);
            let x = k0.x + (k1.x - k0.x) * frac;
            let y = k0.y + (k1.y - k0.y) * frac;
            return (x, y);
        }
    }
    let last = keyframes.last().unwrap();
    (last.x, last.y)
}
