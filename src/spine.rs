#![allow(dead_code)]

use eframe::egui::{self, Color32, Pos2, Rect, TextureHandle, Vec2};
use serde_json::Value;
use std::collections::HashMap;

// ============================================================================
// Atlas Data Structures
// ============================================================================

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
                let rotate = props.get("rotate").map(|v| v == "true" || v == "90").unwrap_or(false);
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
            } else if line.ends_with(".png") || line.ends_with(".jpg") || line.ends_with(".jpeg") {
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
            } else if line.starts_with("size:") && current_region_name.is_none() {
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

// ============================================================================
// Skeleton Data Structures
// ============================================================================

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
    pub length: f32,
}

#[derive(Debug, Clone)]
pub struct IkConstraintData {
    pub name: String,
    pub order: i32,
    pub bones: Vec<usize>,
    pub target: usize,
    pub bend_direction: f32,
    pub mix: f32,
    pub stretch: bool,
    pub uniform: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateItem {
    Bone(usize),
    IkConstraint(usize),
}

#[derive(Debug, Clone)]
pub struct SlotData {
    pub index: usize,
    pub name: String,
    pub bone_index: usize,
    pub default_attachment: Option<String>,
    pub color: Color32,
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    Linear,
    Stepped,
    Bezier(f32, f32, f32, f32),
}

fn parse_curve(kf: &Value) -> Curve {
    match kf.get("curve") {
        Some(Value::String(s)) if s == "stepped" => Curve::Stepped,
        Some(v) if v.is_number() => {
            let g = |k: &str, d: f32| kf.get(k).and_then(|x| x.as_f64()).map(|x| x as f32).unwrap_or(d);
            Curve::Bezier(v.as_f64().unwrap_or(0.0) as f32, g("c2", 0.0), g("c3", 1.0), g("c4", 1.0))
        }
        _ => Curve::Linear,
    }
}

/// Maps linear progress (0..1) through the keyframe's easing curve.
fn curve_percent(c: Curve, f: f32) -> f32 {
    match c {
        Curve::Linear => f,
        Curve::Stepped => 0.0,
        Curve::Bezier(x1, y1, x2, y2) => {
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..24 {
                let t = (lo + hi) * 0.5;
                let it = 1.0 - t;
                let x = 3.0 * it * it * t * x1 + 3.0 * it * t * t * x2 + t * t * t;
                if x < f { lo = t } else { hi = t }
            }
            let t = (lo + hi) * 0.5;
            let it = 1.0 - t;
            3.0 * it * it * t * y1 + 3.0 * it * t * t * y2 + t * t * t
        }
    }
}

#[derive(Debug, Clone)]
pub struct RotateKeyframe {
    pub curve: Curve,
    pub time: f32,
    pub angle: f32,
}

#[derive(Debug, Clone)]
pub struct TranslateKeyframe {
    pub curve: Curve,
    pub time: f32,
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone)]
pub struct ScaleKeyframe {
    pub curve: Curve,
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
pub struct SlotColorKeyframe {
    pub curve: Curve,
    pub time: f32,
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

#[derive(Debug, Clone)]
pub struct DeformKeyframe {
    pub curve: Curve,
    pub time: f32,
    pub vertices: Vec<f32>,
}

#[derive(Debug, Clone)]
pub struct DrawOrderKeyframe {
    pub time: f32,
    pub slots: Vec<usize>,
}

#[derive(Debug, Clone)]
pub struct AnimationData {
    pub name: String,
    pub duration: f32,
    pub bones: HashMap<usize, BoneTimeline>,
    pub slot_attachments: HashMap<usize, Vec<SlotAttachmentKeyframe>>,
    pub slot_colors: HashMap<usize, Vec<SlotColorKeyframe>>,
    pub deforms: HashMap<(usize, String), Vec<DeformKeyframe>>, // (slot_index, att_name)
    pub draw_orders: Vec<DrawOrderKeyframe>,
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

#[derive(Clone, Copy)]
struct AppliedTransform {
    x: f32,
    y: f32,
    rotation: f32,
    scale_x: f32,
    scale_y: f32,
}

fn update_world_transform_with(
    parent: Option<&WorldMatrix>,
    x: f32,
    y: f32,
    rotation: f32,
    scale_x: f32,
    scale_y: f32,
) -> WorldMatrix {
    let rad = rotation.to_radians();
    let cos = rad.cos();
    let sin = rad.sin();
    let la = cos * scale_x;
    let lb = -sin * scale_y;
    let lc = sin * scale_x;
    let ld = cos * scale_y;

    if let Some(p) = parent {
        WorldMatrix {
            wa: p.wa * la + p.wb * lc,
            wb: p.wa * lb + p.wb * ld,
            wx: p.wa * x + p.wb * y + p.wx,
            wc: p.wc * la + p.wd * lc,
            wd: p.wc * lb + p.wd * ld,
            wy: p.wc * x + p.wd * y + p.wy,
        }
    } else {
        WorldMatrix {
            wa: la,
            wb: lb,
            wx: x,
            wc: lc,
            wd: ld,
            wy: y,
        }
    }
}

pub struct SpineSkeleton {
    pub width: f32,
    pub height: f32,
    pub bones: Vec<BoneData>,
    pub slots: Vec<SlotData>,
    pub ik_constraints: Vec<IkConstraintData>,
    pub update_cache: Vec<UpdateItem>,
    pub attachments: HashMap<String, HashMap<String, AttachmentData>>, // slot_name -> (att_name -> Attachment)
    pub animations: HashMap<String, AnimationData>,
    pub animation_names: Vec<String>,
}

fn sort_bone(
    bone_idx: usize,
    bones: &[BoneData],
    sorted: &mut [bool],
    update_cache: &mut Vec<UpdateItem>,
) {
    if sorted[bone_idx] {
        return;
    }
    if let Some(parent_idx) = bones[bone_idx].parent {
        sort_bone(parent_idx, bones, sorted, update_cache);
    }
    sorted[bone_idx] = true;
    update_cache.push(UpdateItem::Bone(bone_idx));
}

fn sort_reset(
    children: &[usize],
    children_map: &[Vec<usize>],
    sorted: &mut [bool],
) {
    for &c in children {
        if sorted[c] {
            sort_reset(&children_map[c], children_map, sorted);
        }
        sorted[c] = false;
    }
}

fn parse_hex_color(hex: &str) -> (f32, f32, f32, f32) {
    let clean = hex.trim();
    if clean.len() >= 8 {
        let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(255) as f32 / 255.0;
        let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(255) as f32 / 255.0;
        let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(255) as f32 / 255.0;
        let a = u8::from_str_radix(&clean[6..8], 16).unwrap_or(255) as f32 / 255.0;
        (r, g, b, a)
    } else if clean.len() >= 6 {
        let r = u8::from_str_radix(&clean[0..2], 16).unwrap_or(255) as f32 / 255.0;
        let g = u8::from_str_radix(&clean[2..4], 16).unwrap_or(255) as f32 / 255.0;
        let b = u8::from_str_radix(&clean[4..6], 16).unwrap_or(255) as f32 / 255.0;
        (r, g, b, 1.0)
    } else {
        (1.0, 1.0, 1.0, 1.0)
    }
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
            let length = b.get("length").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;

            bones.push(BoneData {
                index: i,
                name,
                parent: None,
                x,
                y,
                rotation,
                scale_x,
                scale_y,
                length,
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

            let (cr, cg, cb, ca) = parse_hex_color(s.get("color").and_then(|v| v.as_str()).unwrap_or("ffffffff"));
            let color = Color32::from_rgba_unmultiplied(
                (cr * 255.0).round() as u8,
                (cg * 255.0).round() as u8,
                (cb * 255.0).round() as u8,
                (ca * 255.0).round() as u8,
            );
            slot_name_map.insert(name.clone(), i);
            slots.push(SlotData {
                color,
                index: i,
                name,
                bone_index,
                default_attachment,
            });
        }

        // Parse skins
        let mut attachments: HashMap<String, HashMap<String, AttachmentData>> = HashMap::new();
        let mut linked_meshes: Vec<(String, String, String, bool)> = Vec::new(); // (slot_name, att_name, parent_name, inherit_deform)

        if let Some(skins) = val.get("skins") {
            let parse_skin_map = |skin_obj: &serde_json::Map<String, Value>,
                                  atts: &mut HashMap<String, HashMap<String, AttachmentData>>,
                                  lm: &mut Vec<(String, String, String, bool)>| {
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
                                if att_type == "linkedmesh" {
                                    if let Some(p) = att_val.get("parent").and_then(|v| v.as_str()) {
                                        let inherit = att_val.get("deform").and_then(|v| v.as_bool()).unwrap_or(true);
                                        lm.push((slot_name.clone(), att_name.clone(), p.to_string(), inherit));
                                    }
                                }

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
                        parse_skin_map(att_obj, &mut attachments, &mut linked_meshes);
                    }
                }
            } else if let Some(skin_dict) = skins.as_object() {
                for (_name, s) in skin_dict {
                    if let Some(att_obj) = s.as_object() {
                        parse_skin_map(att_obj, &mut attachments, &mut linked_meshes);
                    }
                }
            }

            // Resolve linked meshes from their parent meshes (parent lives in the same slot)
            for _pass in 0..2 {
                for (s_name, a_name, p_name, _) in &linked_meshes {
                    let mut parent_info = None;
                    if let Some(AttachmentData::Mesh { uvs, triangles, vertices, width, height, .. }) =
                        attachments.get(s_name).and_then(|m| m.get(p_name))
                    {
                        parent_info = Some((uvs.clone(), triangles.clone(), vertices.clone(), *width, *height));
                    }
                    if parent_info.is_none() {
                        for s_atts in attachments.values() {
                            if let Some(AttachmentData::Mesh { uvs, triangles, vertices, width, height, .. }) = s_atts.get(p_name) {
                                parent_info = Some((uvs.clone(), triangles.clone(), vertices.clone(), *width, *height));
                                break;
                            }
                        }
                    }
                    if let Some((p_uvs, p_tri, p_vert, p_w, p_h)) = parent_info {
                        if let Some(slot_map) = attachments.get_mut(s_name) {
                            if let Some(AttachmentData::Mesh { uvs, triangles, vertices, width, height, .. }) = slot_map.get_mut(a_name) {
                                if uvs.is_empty() { *uvs = p_uvs; }
                                if triangles.is_empty() { *triangles = p_tri; }
                                if vertices.is_empty() { *vertices = p_vert; }
                                if *width == 0.0 { *width = p_w; }
                                if *height == 0.0 { *height = p_h; }
                            }
                        }
                    }
                }
            }
        }

        // Parse IK constraints
        let mut ik_constraints = Vec::new();
        if let Some(raw_iks) = val.get("ik").and_then(|v| v.as_array()) {
            for ik_val in raw_iks {
                let name = ik_val.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let order = ik_val.get("order").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let target_name = ik_val.get("target").and_then(|v| v.as_str()).unwrap_or("");
                let target = match bone_name_map.get(target_name) {
                    Some(&t) => t,
                    None => continue,
                };
                let mut ik_bones = Vec::new();
                if let Some(b_arr) = ik_val.get("bones").and_then(|v| v.as_array()) {
                    for b in b_arr {
                        if let Some(bn) = b.as_str() {
                            if let Some(&b_idx) = bone_name_map.get(bn) {
                                ik_bones.push(b_idx);
                            }
                        }
                    }
                }
                if ik_bones.is_empty() {
                    continue;
                }
                let bend_positive = ik_val.get("bendPositive").and_then(|v| v.as_bool()).unwrap_or(true);
                let bend_direction = if bend_positive { 1.0 } else { -1.0 };
                let mix = ik_val.get("mix").and_then(|v| v.as_f64()).unwrap_or(1.0) as f32;
                let stretch = ik_val.get("stretch").and_then(|v| v.as_bool()).unwrap_or(false);
                let uniform = ik_val.get("uniform").and_then(|v| v.as_bool()).unwrap_or(false);

                ik_constraints.push(IkConstraintData {
                    name,
                    order,
                    bones: ik_bones,
                    target,
                    bend_direction,
                    mix,
                    stretch,
                    uniform,
                });
            }
        }
        ik_constraints.sort_by_key(|c| c.order);

        // Build topological UpdateCache matching Spine 3.8 specification
        let num_bones = bones.len();
        let mut children_map = vec![Vec::new(); num_bones];
        for (i, b) in bones.iter().enumerate() {
            if let Some(p) = b.parent {
                children_map[p].push(i);
            }
        }

        let mut sorted = vec![false; num_bones];
        let mut update_cache = Vec::new();

        for (ik_idx, ik) in ik_constraints.iter().enumerate() {
            sort_bone(ik.target, &bones, &mut sorted, &mut update_cache);
            let parent = ik.bones[0];
            sort_bone(parent, &bones, &mut sorted, &mut update_cache);
            update_cache.push(UpdateItem::IkConstraint(ik_idx));
            sort_reset(&children_map[parent], &children_map, &mut sorted);
            if let Some(&child) = ik.bones.last() {
                sorted[child] = true;
            }
        }

        for i in 0..num_bones {
            sort_bone(i, &bones, &mut sorted, &mut update_cache);
        }

        // Parse animations
        let mut animations = HashMap::new();
        let mut animation_names = Vec::new();

        if let Some(anim_map) = val.get("animations").and_then(|v| v.as_object()) {
            for (anim_name, anim_val) in anim_map {
                let mut duration: f32 = 0.0;
                let mut bone_timelines = HashMap::new();
                let mut slot_attachments = HashMap::new();
                let mut slot_colors = HashMap::new();
                let mut deforms: HashMap<(usize, String), Vec<DeformKeyframe>> = HashMap::new();
                let mut draw_orders = Vec::new();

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
                                    timeline.rotate.push(RotateKeyframe { curve: parse_curve(r), time, angle });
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
                                    timeline.translate.push(TranslateKeyframe { curve: parse_curve(tr), time, x, y });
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
                                    timeline.scale.push(ScaleKeyframe { curve: parse_curve(sc), time, x, y });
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
                                slot_attachments.insert(s_idx, list);
                            }

                            if let Some(col_arr) = s_data.get("color").and_then(|v| v.as_array()) {
                                let mut list = Vec::new();
                                for c in col_arr {
                                    let time = c.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    let hex = c.get("color").and_then(|v| v.as_str()).unwrap_or("ffffffff");
                                    let (r, g, b, a) = parse_hex_color(hex);
                                    if time > duration {
                                        duration = time;
                                    }
                                    list.push(SlotColorKeyframe { curve: parse_curve(c), time, r, g, b, a });
                                }
                                slot_colors.insert(s_idx, list);
                            }
                        }
                    }
                }

                // Parse deform timelines
                if let Some(def_skins) = anim_val.get("deform").and_then(|v| v.as_object()) {
                    for (_skin_name, def_slots) in def_skins {
                        if let Some(def_slot_map) = def_slots.as_object() {
                            for (slot_name, att_defs_val) in def_slot_map {
                                let s_idx = match slot_name_map.get(slot_name) {
                                    Some(&idx) => idx,
                                    None => continue,
                                };
                                let slot_attachments_map = match attachments.get(slot_name) {
                                    Some(m) => m,
                                    None => continue,
                                };

                                if let Some(att_defs) = att_defs_val.as_object() {
                                    for (att_name, kf_arr_val) in att_defs {
                                        let att = match slot_attachments_map.get(att_name) {
                                            Some(a) => a,
                                            None => continue,
                                        };

                                        let (deform_len, is_weighted, setup_verts) = match att {
                                            AttachmentData::Mesh { vertices, uvs, .. } => {
                                                if vertices.len() == uvs.len() {
                                                    (vertices.len(), false, vertices.as_slice())
                                                } else {
                                                    let num_verts = uvs.len() / 2;
                                                    let mut total_influences = 0;
                                                    let mut v_idx = 0;
                                                    for _ in 0..num_verts {
                                                        if v_idx < vertices.len() {
                                                            let count = vertices[v_idx] as usize;
                                                            v_idx += 1 + count * 4;
                                                            total_influences += count;
                                                        }
                                                    }
                                                    (total_influences * 2, true, vertices.as_slice())
                                                }
                                            }
                                            AttachmentData::Region { .. } => continue,
                                        };

                                        if let Some(kf_arr) = kf_arr_val.as_array() {
                                            let mut kf_list = Vec::new();
                                            for kf in kf_arr {
                                                let time = kf.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                                let offset = kf.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                                                if time > duration {
                                                    duration = time;
                                                }

                                                let mut expanded = vec![0.0f32; deform_len];
                                                if let Some(v_arr) = kf.get("vertices").and_then(|v| v.as_array()) {
                                                    for (idx, v_val) in v_arr.iter().enumerate() {
                                                        let pos = offset + idx;
                                                        if pos < deform_len {
                                                            expanded[pos] = v_val.as_f64().unwrap_or(0.0) as f32;
                                                        }
                                                    }
                                                    if !is_weighted {
                                                        for idx in 0..deform_len.min(setup_verts.len()) {
                                                            expanded[idx] += setup_verts[idx];
                                                        }
                                                    }
                                                } else if !is_weighted {
                                                    expanded.copy_from_slice(&setup_verts[..deform_len.min(setup_verts.len())]);
                                                }

                                                kf_list.push(DeformKeyframe {
                                                    curve: parse_curve(kf),
                                                    time,
                                                    vertices: expanded,
                                                });
                                            }

                                            if !kf_list.is_empty() {
                                                deforms.insert((s_idx, att_name.clone()), kf_list);
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                // Linked meshes share their parent's deform timeline
                for (s_name, a_name, p_name, inherit) in &linked_meshes {
                    if !*inherit {
                        continue;
                    }
                    if let Some(&s_idx) = slot_name_map.get(s_name) {
                        if !deforms.contains_key(&(s_idx, a_name.clone())) {
                            if let Some(kf) = deforms.get(&(s_idx, p_name.clone())).cloned() {
                                deforms.insert((s_idx, a_name.clone()), kf);
                            }
                        }
                    }
                }

                // Parse drawOrder timelines
                let raw_draw_orders = anim_val
                    .get("drawOrder")
                    .or_else(|| anim_val.get("draworder"))
                    .and_then(|v| v.as_array());

                if let Some(do_arr) = raw_draw_orders {
                    let slot_count = slots.len();
                    for kf in do_arr {
                        let time = kf.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                        if time > duration {
                            duration = time;
                        }

                        let mut order = (0..slot_count).collect::<Vec<usize>>();
                        if let Some(offsets) = kf.get("offsets").and_then(|v| v.as_array()) {
                            let mut draw_order = vec![usize::MAX; slot_count];
                            let mut unchanged = Vec::with_capacity(slot_count);
                            let mut original_index = 0;

                            for off in offsets {
                                let slot_name = off.get("slot").and_then(|v| v.as_str()).unwrap_or("");
                                let offset_val = off.get("offset").and_then(|v| v.as_i64()).unwrap_or(0) as isize;
                                if let Some(&slot_idx) = slot_name_map.get(slot_name) {
                                    while original_index != slot_idx {
                                        unchanged.push(original_index);
                                        original_index += 1;
                                    }
                                    let target_pos = (original_index as isize + offset_val).clamp(0, (slot_count - 1) as isize) as usize;
                                    draw_order[target_pos] = original_index;
                                    original_index += 1;
                                }
                            }
                            while original_index < slot_count {
                                unchanged.push(original_index);
                                original_index += 1;
                            }
                            let mut unchanged_iter = unchanged.into_iter().rev();
                            for i in (0..slot_count).rev() {
                                if draw_order[i] == usize::MAX {
                                    if let Some(orig) = unchanged_iter.next() {
                                        draw_order[i] = orig;
                                    }
                                }
                            }
                            order = draw_order;
                        }
                        draw_orders.push(DrawOrderKeyframe { time, slots: order });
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
                        slot_attachments,
                        slot_colors,
                        deforms,
                        draw_orders,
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
            ik_constraints,
            update_cache,
            attachments,
            animations,
            animation_names,
        })
    }
}

// ============================================================================
// Spine Instance (Playback & Rendering)
// ============================================================================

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
        let world_mats = self.evaluate_setup_bones();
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

    fn evaluate_setup_bones(&self) -> Vec<WorldMatrix> {
        self.evaluate_bones_internal(None, 0.0)
    }

    fn evaluate_bones(&self, time: f32) -> Vec<WorldMatrix> {
        self.evaluate_bones_internal(self.active_anim.as_deref(), time)
    }

    fn evaluate_bones_internal(&self, anim_name: Option<&str>, time: f32) -> Vec<WorldMatrix> {
        let anim = anim_name.and_then(|name| self.skeleton.animations.get(name));
        let num_bones = self.skeleton.bones.len();
        let mut applied = vec![
            AppliedTransform {
                x: 0.0,
                y: 0.0,
                rotation: 0.0,
                scale_x: 1.0,
                scale_y: 1.0,
            };
            num_bones
        ];
        let mut world_mats = vec![WorldMatrix::default(); num_bones];

        // 1. Compute applied animation/setup transforms for all bones
        for i in 0..num_bones {
            let b = &self.skeleton.bones[i];
            let mut anim_rot = 0.0;
            let mut anim_x = 0.0;
            let mut anim_y = 0.0;
            let mut anim_sx = 1.0;
            let mut anim_sy = 1.0;

            if let Some(anim) = anim {
                if let Some(timeline) = anim.bones.get(&i) {
                    if !timeline.rotate.is_empty() {
                        anim_rot = interpolate_rotation(&timeline.rotate, time);
                    }
                    if !timeline.translate.is_empty() {
                        let (tx, ty) = interpolate_translation(&timeline.translate, time);
                        anim_x = tx;
                        anim_y = ty;
                    }
                    if !timeline.scale.is_empty() {
                        let (sx, sy) = interpolate_scale(&timeline.scale, time);
                        anim_sx = sx;
                        anim_sy = sy;
                    }
                }
            }

            applied[i] = AppliedTransform {
                x: b.x + anim_x,
                y: b.y + anim_y,
                rotation: b.rotation + anim_rot,
                scale_x: b.scale_x * anim_sx,
                scale_y: b.scale_y * anim_sy,
            };
        }

        // 2. Process items strictly in topological UpdateCache order
        for item in &self.skeleton.update_cache {
            match *item {
                UpdateItem::Bone(b_idx) => {
                    let b = &self.skeleton.bones[b_idx];
                    let p_mat = b.parent.map(|p| &world_mats[p]);
                    world_mats[b_idx] = update_world_transform_with(
                        p_mat,
                        applied[b_idx].x,
                        applied[b_idx].y,
                        applied[b_idx].rotation,
                        applied[b_idx].scale_x,
                        applied[b_idx].scale_y,
                    );
                }
                UpdateItem::IkConstraint(ik_idx) => {
                    let ik = &self.skeleton.ik_constraints[ik_idx];
                    let target_x = world_mats[ik.target].wx;
                    let target_y = world_mats[ik.target].wy;

                    if ik.bones.len() == 1 {
                        let b_idx = ik.bones[0];
                        let b_bone = &self.skeleton.bones[b_idx];
                        let p_idx = b_bone.parent;
                        let p_mat = p_idx.map(|p| world_mats[p]).unwrap_or_default();
                        let (pa, pb, pc, pd) = (p_mat.wa, p_mat.wb, p_mat.wc, p_mat.wd);
                        let (x, y) = (target_x - p_mat.wx, target_y - p_mat.wy);
                        let det = pa * pd - pb * pc;
                        let (tx, ty) = if det.abs() > 1e-6 {
                            (
                                (x * pd - y * pb) / det - applied[b_idx].x,
                                (y * pa - x * pc) / det - applied[b_idx].y,
                            )
                        } else {
                            (target_x - world_mats[b_idx].wx, target_y - world_mats[b_idx].wy)
                        };

                        let mut rotation_ik = ty.atan2(tx).to_degrees() - applied[b_idx].rotation;
                        if applied[b_idx].scale_x < 0.0 {
                            rotation_ik += 180.0;
                        }
                        while rotation_ik > 180.0 {
                            rotation_ik -= 360.0;
                        }
                        while rotation_ik < -180.0 {
                            rotation_ik += 360.0;
                        }

                        let final_rot = applied[b_idx].rotation + rotation_ik * ik.mix;
                        applied[b_idx].rotation = final_rot;

                        let p_ref = p_idx.map(|p| &world_mats[p]);
                        world_mats[b_idx] = update_world_transform_with(
                            p_ref,
                            applied[b_idx].x,
                            applied[b_idx].y,
                            final_rot,
                            applied[b_idx].scale_x,
                            applied[b_idx].scale_y,
                        );
                    } else if ik.bones.len() == 2 {
                        let parent_idx = ik.bones[0];
                        let child_idx = ik.bones[1];
                        let parent_bone = &self.skeleton.bones[parent_idx];
                        let child_bone = &self.skeleton.bones[child_idx];

                        let px = applied[parent_idx].x;
                        let py = applied[parent_idx].y;
                        let mut psx = applied[parent_idx].scale_x;
                        let mut sx = psx;
                        let mut psy = applied[parent_idx].scale_y;
                        let mut csx = applied[child_idx].scale_x;

                        let mut os1 = 0.0f32;
                        let mut os2 = 0.0f32;
                        let mut s2 = 1.0f32;

                        if psx < 0.0 {
                            psx = -psx;
                            os1 = 180.0;
                            s2 = -1.0;
                        }
                        if psy < 0.0 {
                            psy = -psy;
                            s2 = -s2;
                        }
                        if csx < 0.0 {
                            csx = -csx;
                            os2 = 180.0;
                        }

                        let cx = applied[child_idx].x;
                        let cy;
                        let cwx;
                        let cwy;
                        let p_mat = world_mats[parent_idx];
                        let u = (psx - psy).abs() <= 1e-4;

                        if !u {
                            cy = 0.0;
                            cwx = p_mat.wa * cx + p_mat.wx;
                            cwy = p_mat.wc * cx + p_mat.wy;
                        } else {
                            cy = applied[child_idx].y;
                            cwx = p_mat.wa * cx + p_mat.wb * cy + p_mat.wx;
                            cwy = p_mat.wc * cx + p_mat.wd * cy + p_mat.wy;
                        }

                        let pp_idx = parent_bone.parent;
                        let pp_mat = pp_idx.map(|p| world_mats[p]).unwrap_or_default();
                        let pa = pp_mat.wa;
                        let pb = pp_mat.wb;
                        let pc = pp_mat.wc;
                        let pd = pp_mat.wd;
                        let det = pa * pd - pb * pc;
                        let id = if det.abs() > 1e-6 { 1.0 / det } else { 1.0 };

                        let x = cwx - pp_mat.wx;
                        let y = cwy - pp_mat.wy;
                        let dx = (x * pd - y * pb) * id - px;
                        let dy = (y * pa - x * pc) * id - py;
                        let l1 = (dx * dx + dy * dy).sqrt();
                        let mut l2 = child_bone.length * csx;

                        if l1 < 1e-4 {
                            // Fallback to 1-bone IK on parent
                            let target_rot = (target_y - world_mats[parent_idx].wy)
                                .atan2(target_x - world_mats[parent_idx].wx)
                                .to_degrees()
                                - applied[parent_idx].rotation;
                            let final_rot = applied[parent_idx].rotation + target_rot * ik.mix;
                            applied[parent_idx].rotation = final_rot;

                            let p_ref = pp_idx.map(|p| &world_mats[p]);
                            world_mats[parent_idx] = update_world_transform_with(
                                p_ref,
                                px,
                                py,
                                final_rot,
                                applied[parent_idx].scale_x,
                                applied[parent_idx].scale_y,
                            );
                            world_mats[child_idx] = update_world_transform_with(
                                Some(&world_mats[parent_idx]),
                                cx,
                                cy,
                                0.0,
                                applied[child_idx].scale_x,
                                applied[child_idx].scale_y,
                            );
                            continue;
                        }

                        let x = target_x - pp_mat.wx;
                        let y = target_y - pp_mat.wy;
                        let tx = (x * pd - y * pb) * id - px;
                        let ty = (y * pa - x * pc) * id - py;
                        let dd = tx * tx + ty * ty;

                        let a1;
                        let a2;

                        if u {
                            l2 *= psx;
                            let denom = (2.0 * l1 * l2).max(1e-4);
                            let mut cos = (dd - l1 * l1 - l2 * l2) / denom;
                            if cos < -1.0 {
                                cos = -1.0;
                            } else if cos > 1.0 {
                                cos = 1.0;
                                if ik.stretch && (l1 + l2) > 1e-4 {
                                    sx *= (dd.sqrt() / (l1 + l2) - 1.0) * ik.mix + 1.0;
                                }
                            }
                            a2 = cos.acos() * ik.bend_direction;
                            let a = l1 + l2 * cos;
                            let b = l2 * a2.sin();
                            a1 = (ty * a - tx * b).atan2(tx * a + ty * b);
                        } else {
                            let a = psx * l2;
                            let b = psy * l2;
                            let aa = a * a;
                            let bb = b * b;
                            let ta = ty.atan2(tx);
                            let c = bb * l1 * l1 + aa * dd - aa * bb;
                            let c1 = -2.0 * bb * l1;
                            let c2 = bb - aa;
                            let d = c1 * c1 - 4.0 * c2 * c;
                            let mut solved = false;
                            let mut sol_a1 = 0.0;
                            let mut sol_a2 = 0.0;

                            if d >= 0.0 {
                                let mut q = d.sqrt();
                                if c1 < 0.0 {
                                    q = -q;
                                }
                                q = -(c1 + q) / 2.0;
                                let r0 = q / c2;
                                let r1 = c / q;
                                let r = if r0.abs() < r1.abs() { r0 } else { r1 };
                                if r * r <= dd {
                                    let y = (dd - r * r).sqrt() * ik.bend_direction;
                                    sol_a1 = ta - y.atan2(r);
                                    sol_a2 = (y / psy).atan2((r - l1) / psx);
                                    solved = true;
                                }
                            }

                            if !solved {
                                let min_angle = std::f32::consts::PI;
                                let min_x = l1 - a;
                                let min_dist = min_x * min_x;
                                let min_y = 0.0;
                                let max_angle = 0.0;
                                let max_x = l1 + a;
                                let max_dist = max_x * max_x;
                                let max_y = 0.0;
                                let mut c_val = -a * l1 / (aa - bb).max(1e-4);
                                if (-1.0..=1.0).contains(&c_val) {
                                    c_val = c_val.acos();
                                    let x = a * c_val.cos() + l1;
                                    let y = b * c_val.sin();
                                    let d_val = x * x + y * y;
                                    let mut cur_min_d = min_dist;
                                    let mut cur_min_a = min_angle;
                                    let mut cur_min_x = min_x;
                                    let mut cur_min_y = min_y;
                                    let mut cur_max_d = max_dist;
                                    let mut cur_max_a = max_angle;
                                    let mut cur_max_x = max_x;
                                    let mut cur_max_y = max_y;

                                    if d_val < cur_min_d {
                                        cur_min_a = c_val;
                                        cur_min_d = d_val;
                                        cur_min_x = x;
                                        cur_min_y = y;
                                    }
                                    if d_val > cur_max_d {
                                        cur_max_a = c_val;
                                        cur_max_d = d_val;
                                        cur_max_x = x;
                                        cur_max_y = y;
                                    }
                                    if dd <= (cur_min_d + cur_max_d) / 2.0 {
                                        sol_a1 = ta - (cur_min_y * ik.bend_direction).atan2(cur_min_x);
                                        sol_a2 = cur_min_a * ik.bend_direction;
                                    } else {
                                        sol_a1 = ta - (cur_max_y * ik.bend_direction).atan2(cur_max_x);
                                        sol_a2 = cur_max_a * ik.bend_direction;
                                    }
                                } else {
                                    sol_a1 = ta;
                                    sol_a2 = 0.0;
                                }
                            }
                            a1 = sol_a1;
                            a2 = sol_a2;
                        }

                        let os = cy.atan2(cx) * s2;
                        let parent_rot = applied[parent_idx].rotation;
                        let mut delta_a1 = (a1 - os).to_degrees() + os1 - parent_rot;
                        while delta_a1 > 180.0 {
                            delta_a1 -= 360.0;
                        }
                        while delta_a1 < -180.0 {
                            delta_a1 += 360.0;
                        }
                        let final_parent_rot = parent_rot + delta_a1 * ik.mix;
                        applied[parent_idx].rotation = final_parent_rot;

                        let p_parent_ref = pp_idx.map(|p| &world_mats[p]);
                        world_mats[parent_idx] = update_world_transform_with(
                            p_parent_ref,
                            px,
                            py,
                            final_parent_rot,
                            sx,
                            applied[parent_idx].scale_y,
                        );

                        let child_rot = applied[child_idx].rotation;
                        let mut delta_a2 = (a2 + os).to_degrees() * s2 + os2 - child_rot;
                        while delta_a2 > 180.0 {
                            delta_a2 -= 360.0;
                        }
                        while delta_a2 < -180.0 {
                            delta_a2 += 360.0;
                        }
                        let final_child_rot = child_rot + delta_a2 * ik.mix;
                        applied[child_idx].rotation = final_child_rot;

                        world_mats[child_idx] = update_world_transform_with(
                            Some(&world_mats[parent_idx]),
                            cx,
                            cy,
                            final_child_rot,
                            applied[child_idx].scale_x,
                            applied[child_idx].scale_y,
                        );
                    }
                }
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

    pub fn render(&self, ui: &mut egui::Ui, viewport_rect: Rect, cam_zoom: f32, cam_offset: Vec2) {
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
            let sx = viewport_rect.center().x
                + (p.x - bounds_center.x) * scale * cam_zoom
                + cam_offset.x;
            let sy = viewport_rect.center().y
                - (p.y - bounds_center.y) * scale * cam_zoom
                + cam_offset.y;
            Pos2::new(sx, sy)
        };

        let world_mats = self.evaluate_bones(self.anim_time);
        let anim = self
            .active_anim
            .as_ref()
            .and_then(|name| self.skeleton.animations.get(name));

        let painter = ui.painter().with_clip_rect(viewport_rect);

        // Group into meshes by texture to avoid constant mesh recreation
        let mut current_mesh: Option<(String, egui::Mesh)> = None;

        let flush_mesh = |current: &mut Option<(String, egui::Mesh)>,
                          p: &egui::Painter| {
            if let Some((_page_name, mesh)) = current.take() {
                if !mesh.is_empty() {
                    p.add(egui::Shape::mesh(mesh));
                }
            }
        };

        // Determine render order of slots (handling drawOrder timelines)
        let slot_order: Vec<usize> = if let Some(anim) = anim {
            if !anim.draw_orders.is_empty() {
                let mut active_order = None;
                for kf in &anim.draw_orders {
                    if kf.time <= self.anim_time {
                        active_order = Some(&kf.slots);
                    } else {
                        break;
                    }
                }
                active_order.cloned().unwrap_or_else(|| (0..self.skeleton.slots.len()).collect())
            } else {
                (0..self.skeleton.slots.len()).collect()
            }
        } else {
            (0..self.skeleton.slots.len()).collect()
        };

        // Temporary buffer for interpolated deform vertices
        let mut cur_deform = Vec::new();

        for slot_idx in slot_order {
            let slot = match self.skeleton.slots.get(slot_idx) {
                Some(s) => s,
                None => continue,
            };

            // Determine active attachment for this slot at current anim_time
            let mut active_att_name = slot.default_attachment.clone();
            let mut slot_color = slot.color;

            if let Some(anim) = anim {
                if let Some(slot_kf) = anim.slot_attachments.get(&slot.index) {
                    for kf in slot_kf {
                        if kf.time <= self.anim_time {
                            active_att_name = kf.name.clone();
                        } else {
                            break;
                        }
                    }
                }

                if let Some(color_kfs) = anim.slot_colors.get(&slot.index) {
                    slot_color = interpolate_color(color_kfs, self.anim_time);
                }
            }

            // If slot is completely transparent, skip rendering
            if slot_color.a() == 0 {
                continue;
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
                            flush_mesh(&mut current_mesh, &painter);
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

                    // Spine 3.8 region UV orientation, accounting for
                    // our Y-flipping renderer (Spine Y-up → screen Y-down):
                    //   corner[0]=BL(screen-TL), corner[1]=UL(screen-BL),
                    //   corner[2]=UR(screen-BR), corner[3]=BR(screen-TR)
                    let (uv1, uv2, uv3, uv4) = if region.rotate {
                        (
                            Pos2::new(region.u, region.v2),
                            Pos2::new(region.u2, region.v2),
                            Pos2::new(region.u2, region.v),
                            Pos2::new(region.u, region.v),
                        )
                    } else {
                        (
                            Pos2::new(region.u, region.v),
                            Pos2::new(region.u, region.v2),
                            Pos2::new(region.u2, region.v2),
                            Pos2::new(region.u2, region.v),
                        )
                    };

                    if let Some((_, ref mut mesh)) = current_mesh {
                        let base_idx = mesh.vertices.len() as u32;
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p1,
                            uv: uv1,
                            color: slot_color,
                        });
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p2,
                            uv: uv2,
                            color: slot_color,
                        });
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p3,
                            uv: uv3,
                            color: slot_color,
                        });
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: p4,
                            uv: uv4,
                            color: slot_color,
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
                            flush_mesh(&mut current_mesh, &painter);
                        }
                    }

                    if current_mesh.is_none() {
                        current_mesh = Some((
                            region.page_name.clone(),
                            egui::Mesh::with_texture(tex_handle.id()),
                        ));
                    }

                    // Evaluate deform timeline if present for this slot & attachment
                    cur_deform.clear();
                    if let Some(anim) = anim {
                        if let Some(def_kfs) = anim.deforms.get(&(slot.index, att_name.clone())) {
                            interpolate_deform(def_kfs, self.anim_time, &mut cur_deform);
                        }
                    }

                    let num_verts = uvs.len() / 2;
                    let tex_size = tex_handle.size_vec2();

                    if let Some((_, ref mut mesh)) = current_mesh {
                        let base_idx = mesh.vertices.len() as u32;

                        if vertices.len() == uvs.len() {
                            // Non-weighted mesh
                            let has_deform = !cur_deform.is_empty() && cur_deform.len() == vertices.len();
                            for i in 0..num_verts {
                                let (vx, vy) = if has_deform {
                                    (cur_deform[i * 2], cur_deform[i * 2 + 1])
                                } else {
                                    (vertices[i * 2], vertices[i * 2 + 1])
                                };
                                let px = vx * bone_mat.wa + vy * bone_mat.wb + bone_mat.wx;
                                let py = vx * bone_mat.wc + vy * bone_mat.wd + bone_mat.wy;
                                let screen_pos = to_screen(Pos2::new(px, py));

                                let mu = uvs[i * 2];
                                let mv = uvs[i * 2 + 1];
                                let (u, v) = compute_mesh_uv(region, mu, mv, tex_size);

                                mesh.vertices.push(egui::epaint::Vertex {
                                    pos: screen_pos,
                                    uv: Pos2::new(u, v),
                                    color: slot_color,
                                });
                            }
                        } else {
                            // Weighted mesh with bone weights and optional deforms
                            let mut v_idx = 0;
                            let mut def_idx = 0;
                            let has_deform = !cur_deform.is_empty();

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

                                    let (dx, dy) = if has_deform && def_idx + 1 < cur_deform.len() {
                                        (cur_deform[def_idx], cur_deform[def_idx + 1])
                                    } else {
                                        (0.0, 0.0)
                                    };
                                    def_idx += 2;

                                    let vx = bx + dx;
                                    let vy = by + dy;

                                    if let Some(b_mat) = world_mats.get(b_idx) {
                                        px += weight * (vx * b_mat.wa + vy * b_mat.wb + b_mat.wx);
                                        py += weight * (vx * b_mat.wc + vy * b_mat.wd + b_mat.wy);
                                    }
                                }
                                let screen_pos = to_screen(Pos2::new(px, py));

                                let mu = uvs[i * 2];
                                let mv = uvs[i * 2 + 1];
                                let (u, v) = compute_mesh_uv(region, mu, mv, tex_size);

                                mesh.vertices.push(egui::epaint::Vertex {
                                    pos: screen_pos,
                                    uv: Pos2::new(u, v),
                                    color: slot_color,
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

        flush_mesh(&mut current_mesh, &painter);
    }
}

// ============================================================================
// Math & Timeline Helpers
// ============================================================================

fn compute_mesh_uv(region: &AtlasRegion, mu: f32, mv: f32, tex_size: Vec2) -> (f32, f32) {
    if region.rotate {
        let u0 = region.u - (region.orig_height - region.offset_y - region.height) / tex_size.x;
        let v0 = region.v - (region.orig_width - region.offset_x - region.width) / tex_size.y;
        let width = region.orig_height / tex_size.x;
        let height = region.orig_width / tex_size.y;
        (u0 + mv * width, v0 + (1.0 - mu) * height)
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
            let frac = curve_percent(k0.curve, (time - k0.time) / (k1.time - k0.time));
            let mut diff = k1.angle - k0.angle;
            while diff > 180.0 {
                diff -= 360.0;
            }
            while diff < -180.0 {
                diff += 360.0;
            }
            return k0.angle + diff * frac;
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
            let frac = curve_percent(k0.curve, (time - k0.time) / (k1.time - k0.time));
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
            let frac = curve_percent(k0.curve, (time - k0.time) / (k1.time - k0.time));
            let x = k0.x + (k1.x - k0.x) * frac;
            let y = k0.y + (k1.y - k0.y) * frac;
            return (x, y);
        }
    }
    let last = keyframes.last().unwrap();
    (last.x, last.y)
}

fn interpolate_color(keyframes: &[SlotColorKeyframe], time: f32) -> Color32 {
    if keyframes.is_empty() {
        return Color32::WHITE;
    }
    if keyframes.len() == 1 || time <= keyframes[0].time {
        let k = &keyframes[0];
        return Color32::from_rgba_unmultiplied(
            (k.r * 255.0).round().clamp(0.0, 255.0) as u8,
            (k.g * 255.0).round().clamp(0.0, 255.0) as u8,
            (k.b * 255.0).round().clamp(0.0, 255.0) as u8,
            (k.a * 255.0).round().clamp(0.0, 255.0) as u8,
        );
    }
    if time >= keyframes.last().unwrap().time {
        let k = keyframes.last().unwrap();
        return Color32::from_rgba_unmultiplied(
            (k.r * 255.0).round().clamp(0.0, 255.0) as u8,
            (k.g * 255.0).round().clamp(0.0, 255.0) as u8,
            (k.b * 255.0).round().clamp(0.0, 255.0) as u8,
            (k.a * 255.0).round().clamp(0.0, 255.0) as u8,
        );
    }
    for i in 0..keyframes.len() - 1 {
        let k0 = &keyframes[i];
        let k1 = &keyframes[i + 1];
        if time >= k0.time && time < k1.time {
            let frac = curve_percent(k0.curve, (time - k0.time) / (k1.time - k0.time));
            let r = k0.r + (k1.r - k0.r) * frac;
            let g = k0.g + (k1.g - k0.g) * frac;
            let b = k0.b + (k1.b - k0.b) * frac;
            let a = k0.a + (k1.a - k0.a) * frac;
            return Color32::from_rgba_unmultiplied(
                (r * 255.0).round().clamp(0.0, 255.0) as u8,
                (g * 255.0).round().clamp(0.0, 255.0) as u8,
                (b * 255.0).round().clamp(0.0, 255.0) as u8,
                (a * 255.0).round().clamp(0.0, 255.0) as u8,
            );
        }
    }
    Color32::WHITE
}

fn interpolate_deform(keyframes: &[DeformKeyframe], time: f32, out: &mut Vec<f32>) {
    if keyframes.is_empty() {
        return;
    }
    if keyframes.len() == 1 || time <= keyframes[0].time {
        out.clone_from(&keyframes[0].vertices);
        return;
    }
    if time >= keyframes.last().unwrap().time {
        out.clone_from(&keyframes.last().unwrap().vertices);
        return;
    }
    for i in 0..keyframes.len() - 1 {
        let k0 = &keyframes[i];
        let k1 = &keyframes[i + 1];
        if time >= k0.time && time < k1.time {
            let frac = curve_percent(k0.curve, (time - k0.time) / (k1.time - k0.time));
            let len = k0.vertices.len().min(k1.vertices.len());
            out.resize(len, 0.0);
            for j in 0..len {
                out[j] = k0.vertices[j] + (k1.vertices[j] - k0.vertices[j]) * frac;
            }
            return;
        }
    }
    out.clone_from(&keyframes.last().unwrap().vertices);
}
