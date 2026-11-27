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
// Texture loading (premultiplied-alpha aware)
// ============================================================================

/// egui blends with PREMULTIPLIED alpha, so every texture must reach the GPU
/// premultiplied. Atlases come in two flavours:
///   * straight alpha      -> premultiply while loading (egui's `from_rgba_unmultiplied`)
///   * already premultiplied (Spine "Premultiply alpha" export, `pma: true`)
///     -> upload as-is. Premultiplying again darkens every semi-transparent
///     edge pixel, which shows up as the gray/dark outline.
/// Returns true if the pixel data looks premultiplied: no visible pixel has a
/// colour channel brighter than its alpha (impossible for straight-alpha art
/// that contains light colours on soft edges).
pub fn rgba_looks_premultiplied(rgba: &[u8]) -> bool {
    let mut semi = 0usize;
    for px in rgba.chunks_exact(4) {
        let a = px[3];
        if a == 0 || a == 255 {
            continue;
        }
        semi += 1;
        if px[0].max(px[1]).max(px[2]) > a.saturating_add(1) {
            return false;
        }
    }
    semi > 0
}

/// True if the .atlas text declares `pma: true` (Spine 3.8+/4.x header).
pub fn atlas_text_has_pma(atlas_text: &str) -> bool {
    atlas_text.lines().any(|l| l.trim().replace(' ', "") == "pma:true")
}

/// Build the ColorImage for an atlas page. `atlas_pma` is the `pma:` flag from
/// the .atlas file; if it is false the pixel data is still checked.
pub fn atlas_page_color_image(
    size: [usize; 2],
    rgba: &[u8],
    atlas_pma: bool,
) -> egui::ColorImage {
    if atlas_pma || rgba_looks_premultiplied(rgba) {
        egui::ColorImage::from_rgba_premultiplied(size, rgba)
    } else {
        egui::ColorImage::from_rgba_unmultiplied(size, rgba)
    }
}

/// Convenience: decode PNG/JPG bytes and upload as an egui texture.
/// (needs the `image` crate, which eframe already pulls in)
pub fn load_atlas_texture(
    ctx: &egui::Context,
    name: &str,
    image_bytes: &[u8],
    atlas_pma: bool,
) -> Option<TextureHandle> {
    let img = image::load_from_memory(image_bytes).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color_image = atlas_page_color_image(size, img.as_raw(), atlas_pma);
    Some(ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR))
}

// ============================================================================
// Skeleton Data Structures
// ============================================================================

/// Spine bone "transform" (inherit) mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BoneInherit {
    #[default]
    Normal,
    OnlyTranslation,
    NoRotationOrReflection,
    NoScale,
    NoScaleOrReflection,
}

impl BoneInherit {
    fn from_str(s: &str) -> Self {
        match s {
            "onlyTranslation" => BoneInherit::OnlyTranslation,
            "noRotationOrReflection" => BoneInherit::NoRotationOrReflection,
            "noScale" => BoneInherit::NoScale,
            "noScaleOrReflection" => BoneInherit::NoScaleOrReflection,
            _ => BoneInherit::Normal,
        }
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
    pub length: f32,
    pub shear_x: f32,
    pub shear_y: f32,
    pub inherit: BoneInherit,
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
    pub compress: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateItem {
    Bone(usize),
    IkConstraint(usize),
    PathConstraint(usize),
}

#[derive(Debug, Clone)]
pub struct SlotData {
    pub index: usize,
    pub name: String,
    /// setup colour as straight (non-premultiplied) RGBA 0..1
    pub color_rgba: [f32; 4],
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
/// Bezier curves use the same 10-segment lookup table as the reference runtime
/// (`CurveTimeline.setCurve` / `getCurvePercent`), so interpolation matches exactly.
fn curve_percent(c: Curve, f: f32) -> f32 {
    match c {
        Curve::Linear => f,
        Curve::Stepped => 0.0,
        Curve::Bezier(cx1, cy1, cx2, cy2) => {
            let percent = f.clamp(0.0, 1.0);
            let tmpx = (-cx1 * 2.0 + cx2) * 0.03;
            let tmpy = (-cy1 * 2.0 + cy2) * 0.03;
            let dddfx = ((cx1 - cx2) * 3.0 + 1.0) * 0.006;
            let dddfy = ((cy1 - cy2) * 3.0 + 1.0) * 0.006;
            let mut ddfx = tmpx * 2.0 + dddfx;
            let mut ddfy = tmpy * 2.0 + dddfy;
            let mut dfx = cx1 * 0.3 + tmpx + dddfx * 0.16666667;
            let mut dfy = cy1 * 0.3 + tmpy + dddfy * 0.16666667;
            let mut x = dfx;
            let mut y = dfy;
            let (mut prev_x, mut prev_y) = (0.0f32, 0.0f32);
            for _ in 0..9 {
                if x >= percent {
                    return prev_y + (y - prev_y) * (percent - prev_x) / (x - prev_x);
                }
                prev_x = x;
                prev_y = y;
                dfx += ddfx;
                dfy += ddfy;
                ddfx += dddfx;
                ddfy += dddfy;
                x += dfx;
                y += dfy;
            }
            // `prev_*` now holds the 9th table point
            prev_y + (1.0 - prev_y) * (percent - prev_x) / (1.0 - prev_x)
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

#[derive(Debug, Clone)]
pub struct ShearKeyframe {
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
    pub shear: Vec<ShearKeyframe>,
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
    /// path constraint timelines keyed by index into `SpineSkeleton::path_constraints`
    pub path_constraints: HashMap<usize, PathConstraintTimeline>,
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
    shear_x: f32,
    shear_y: f32,
}

/// Port of Spine 3.8 `Bone.updateWorldTransform(x, y, rotation, scaleX, scaleY, shearX, shearY)`
/// including shear and every transform-inherit mode.
fn update_world_transform_with(
    parent: Option<&WorldMatrix>,
    bone: &BoneData,
    x: f32,
    y: f32,
    rotation: f32,
    scale_x: f32,
    scale_y: f32,
    shear_x: f32,
    shear_y: f32,
) -> WorldMatrix {
    let local = |rot: f32, shx: f32, shy: f32| -> (f32, f32, f32, f32) {
        let ry = rot + 90.0 + shy;
        (
            (rot + shx).to_radians().cos() * scale_x,
            ry.to_radians().cos() * scale_y,
            (rot + shx).to_radians().sin() * scale_x,
            ry.to_radians().sin() * scale_y,
        )
    };

    let p = match parent {
        None => {
            let (la, lb, lc, ld) = local(rotation, shear_x, shear_y);
            return WorldMatrix { wa: la, wb: lb, wx: x, wc: lc, wd: ld, wy: y };
        }
        Some(p) => p,
    };

    let (mut pa, mut pb, mut pc, mut pd) = (p.wa, p.wb, p.wc, p.wd);
    let wx = pa * x + pb * y + p.wx;
    let wy = pc * x + pd * y + p.wy;

    match bone.inherit {
        BoneInherit::Normal => {
            let (la, lb, lc, ld) = local(rotation, shear_x, shear_y);
            WorldMatrix {
                wa: pa * la + pb * lc,
                wb: pa * lb + pb * ld,
                wx,
                wc: pc * la + pd * lc,
                wd: pc * lb + pd * ld,
                wy,
            }
        }
        BoneInherit::OnlyTranslation => {
            let (la, lb, lc, ld) = local(rotation, shear_x, shear_y);
            WorldMatrix { wa: la, wb: lb, wx, wc: lc, wd: ld, wy }
        }
        BoneInherit::NoRotationOrReflection => {
            let mut s = pa * pa + pc * pc;
            let prx;
            if s > 0.0001 {
                s = (pa * pd - pb * pc).abs() / s;
                pb = pc * s;
                pd = pa * s;
                prx = pc.atan2(pa).to_degrees();
            } else {
                pa = 0.0;
                pc = 0.0;
                prx = 90.0 - pd.atan2(pb).to_degrees();
            }
            let rx = rotation + shear_x - prx;
            let ry = rotation + shear_y - prx + 90.0;
            let la = rx.to_radians().cos() * scale_x;
            let lb = ry.to_radians().cos() * scale_y;
            let lc = rx.to_radians().sin() * scale_x;
            let ld = ry.to_radians().sin() * scale_y;
            // NOTE the minus signs on the first row: pb was rebuilt as `pc * s`
            // (a reflection-free parent), exactly like the reference runtime.
            WorldMatrix {
                wa: pa * la - pb * lc,
                wb: pa * lb - pb * ld,
                wx,
                wc: pc * la + pd * lc,
                wd: pc * lb + pd * ld,
                wy,
            }
        }
        BoneInherit::NoScale | BoneInherit::NoScaleOrReflection => {
            let rad = rotation.to_radians();
            let (cos, sin) = (rad.cos(), rad.sin());
            let mut za = pa * cos + pb * sin;
            let mut zc = pc * cos + pd * sin;
            let mut s = (za * za + zc * zc).sqrt();
            if s > 0.00001 {
                s = 1.0 / s;
            }
            za *= s;
            zc *= s;
            s = (za * za + zc * zc).sqrt();
            if bone.inherit == BoneInherit::NoScale && (pa * pd - pb * pc < 0.0) {
                s = -s;
            }
            let r = std::f32::consts::FRAC_PI_2 + zc.atan2(za);
            let zb = r.cos() * s;
            let zd = r.sin() * s;
            let la = shear_x.to_radians().cos() * scale_x;
            let lb = (90.0 + shear_y).to_radians().cos() * scale_y;
            let lc = shear_x.to_radians().sin() * scale_x;
            let ld = (90.0 + shear_y).to_radians().sin() * scale_y;
            WorldMatrix {
                wa: za * la + zb * lc,
                wb: za * lb + zb * ld,
                wx,
                wc: zc * la + zd * lc,
                wd: zc * lb + zd * ld,
                wy,
            }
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
    /// clipping attachments: slot_name -> (attachment_name -> polygon)
    pub clips: HashMap<String, HashMap<String, ClipData>>,
    /// per-attachment tint (RGBA 0..1) for region / mesh attachments
    pub attachment_colors: HashMap<String, HashMap<String, [f32; 4]>>,
    /// path attachments: slot_name -> (attachment_name -> path)
    pub paths: HashMap<String, HashMap<String, PathData>>,
    pub path_constraints: Vec<PathConstraintData>,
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
            let shear_x = b.get("shearX").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let shear_y = b.get("shearY").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
            let inherit = BoneInherit::from_str(b.get("transform").and_then(|v| v.as_str()).unwrap_or("normal"));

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
                shear_x,
                shear_y,
                inherit,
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
                color_rgba: [cr, cg, cb, ca],
                index: i,
                name,
                bone_index,
                default_attachment,
            });
        }

        // Parse skins
        let mut attachments: HashMap<String, HashMap<String, AttachmentData>> = HashMap::new();
        let mut linked_meshes: Vec<(String, String, String, bool)> = Vec::new(); // (slot_name, att_name, parent_name, inherit_deform)
        let mut clips: HashMap<String, HashMap<String, ClipData>> = HashMap::new();
        let mut attachment_colors: HashMap<String, HashMap<String, [f32; 4]>> = HashMap::new();
        let mut paths: HashMap<String, HashMap<String, PathData>> = HashMap::new();

        if let Some(skins) = val.get("skins") {
            let parse_skin_map = |skin_obj: &serde_json::Map<String, Value>,
                                  atts: &mut HashMap<String, HashMap<String, AttachmentData>>,
                                  lm: &mut Vec<(String, String, String, bool)>,
                                  clips_out: &mut HashMap<String, HashMap<String, ClipData>>,
                                  colors_out: &mut HashMap<String, HashMap<String, [f32; 4]>>,
                                  paths_out: &mut HashMap<String, HashMap<String, PathData>>| {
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

                            if att_type == "path" {
                                let verts: Vec<f32> = att_val
                                    .get("vertices")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| arr.iter().filter_map(|x| x.as_f64().map(|n| n as f32)).collect())
                                    .unwrap_or_default();
                                let vertex_count = att_val.get("vertexCount").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                                let lengths: Vec<f32> = att_val
                                    .get("lengths")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| arr.iter().filter_map(|x| x.as_f64().map(|n| n as f32)).collect())
                                    .unwrap_or_default();
                                let closed = att_val.get("closed").and_then(|v| v.as_bool()).unwrap_or(false);
                                let constant_speed = att_val.get("constantSpeed").and_then(|v| v.as_bool()).unwrap_or(true);
                                paths_out.entry(slot_name.clone()).or_default().insert(
                                    att_name.clone(),
                                    PathData { vertices: verts, vertex_count, lengths, closed, constant_speed },
                                );
                                continue;
                            }
                            if att_type == "clipping" {
                                let verts: Vec<f32> = att_val
                                    .get("vertices")
                                    .and_then(|v| v.as_array())
                                    .map(|arr| arr.iter().filter_map(|x| x.as_f64().map(|n| n as f32)).collect())
                                    .unwrap_or_default();
                                let vertex_count = att_val.get("vertexCount").and_then(|v| v.as_u64()).unwrap_or(0) as usize;
                                let end_slot = att_val.get("end").and_then(|v| v.as_str()).map(|s| s.to_string());
                                clips_out
                                    .entry(slot_name.clone())
                                    .or_default()
                                    .insert(att_name.clone(), ClipData { vertices: verts, vertex_count, end_slot });
                                continue;
                            }
                            if let Some(col) = att_val.get("color").and_then(|v| v.as_str()) {
                                let (r, g, b, a) = parse_hex_color(col);
                                colors_out
                                    .entry(slot_name.clone())
                                    .or_default()
                                    .insert(att_name.clone(), [r, g, b, a]);
                            }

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
                        parse_skin_map(att_obj, &mut attachments, &mut linked_meshes, &mut clips, &mut attachment_colors, &mut paths);
                    }
                }
            } else if let Some(skin_dict) = skins.as_object() {
                for (_name, s) in skin_dict {
                    if let Some(att_obj) = s.as_object() {
                        parse_skin_map(att_obj, &mut attachments, &mut linked_meshes, &mut clips, &mut attachment_colors, &mut paths);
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
                let compress = ik_val.get("compress").and_then(|v| v.as_bool()).unwrap_or(false);

                ik_constraints.push(IkConstraintData {
                    name,
                    order,
                    bones: ik_bones,
                    target,
                    bend_direction,
                    mix,
                    stretch,
                    uniform,
                    compress,
                });
            }
        }
        ik_constraints.sort_by_key(|c| c.order);

        // Path constraints
        let mut path_constraints: Vec<PathConstraintData> = Vec::new();
        if let Some(raw) = val.get("path").and_then(|v| v.as_array()) {
            for pv in raw {
                let name = pv.get("name").and_then(|v| v.as_str()).unwrap_or("").to_string();
                let order = pv.get("order").and_then(|v| v.as_i64()).unwrap_or(0) as i32;
                let target_slot = match pv.get("target").and_then(|v| v.as_str()).and_then(|n| slot_name_map.get(n)) {
                    Some(&s) => s,
                    None => continue,
                };
                let mut pbones = Vec::new();
                if let Some(arr) = pv.get("bones").and_then(|v| v.as_array()) {
                    for b in arr {
                        if let Some(&bi) = b.as_str().and_then(|n| bone_name_map.get(n)) {
                            pbones.push(bi);
                        }
                    }
                }
                if pbones.is_empty() {
                    continue;
                }
                let f = |k: &str, d: f32| pv.get(k).and_then(|v| v.as_f64()).map(|x| x as f32).unwrap_or(d);
                let position_mode = match pv.get("positionMode").and_then(|v| v.as_str()).unwrap_or("percent") {
                    "fixed" => PathPositionMode::Fixed,
                    _ => PathPositionMode::Percent,
                };
                let spacing_mode = match pv.get("spacingMode").and_then(|v| v.as_str()).unwrap_or("length") {
                    "fixed" => PathSpacingMode::Fixed,
                    "percent" => PathSpacingMode::Percent,
                    _ => PathSpacingMode::Length,
                };
                let rotate_mode = match pv.get("rotateMode").and_then(|v| v.as_str()).unwrap_or("tangent") {
                    "chain" => PathRotateMode::Chain,
                    "chainScale" => PathRotateMode::ChainScale,
                    _ => PathRotateMode::Tangent,
                };
                path_constraints.push(PathConstraintData {
                    name,
                    order,
                    bones: pbones,
                    target_slot,
                    position_mode,
                    spacing_mode,
                    rotate_mode,
                    offset_rotation: f("rotation", 0.0),
                    position: f("position", 0.0),
                    spacing: f("spacing", 0.0),
                    rotate_mix: f("rotateMix", 1.0),
                    translate_mix: f("translateMix", 1.0),
                });
            }
        }

        // Build topological UpdateCache matching Spine 3.8 specification
        // (IK and path constraints are interleaved by their `order`)
        let num_bones = bones.len();
        let mut children_map = vec![Vec::new(); num_bones];
        for (i, b) in bones.iter().enumerate() {
            if let Some(p) = b.parent {
                children_map[p].push(i);
            }
        }

        let mut sorted = vec![false; num_bones];
        let mut update_cache = Vec::new();

        let mut constraint_order: Vec<(i32, u8, usize)> = Vec::new();
        for (i, c) in ik_constraints.iter().enumerate() {
            constraint_order.push((c.order, 0, i));
        }
        for (i, c) in path_constraints.iter().enumerate() {
            constraint_order.push((c.order, 1, i));
        }
        constraint_order.sort();

        for (_, kind, cidx) in constraint_order {
            if kind == 0 {
                let ik = &ik_constraints[cidx];
                sort_bone(ik.target, &bones, &mut sorted, &mut update_cache);
                let parent = ik.bones[0];
                sort_bone(parent, &bones, &mut sorted, &mut update_cache);
                update_cache.push(UpdateItem::IkConstraint(cidx));
                sort_reset(&children_map[parent], &children_map, &mut sorted);
                if let Some(&child) = ik.bones.last() {
                    sorted[child] = true;
                }
            } else {
                let pc = &path_constraints[cidx];
                let slot_bone = slots[pc.target_slot].bone_index;
                if let Some(m) = paths.get(&slots[pc.target_slot].name) {
                    for pd in m.values() {
                        if pd.vertices.len() != pd.vertex_count * 2 {
                            // weighted path: every influencing bone must be up to date first
                            let mut i = 0usize;
                            while i < pd.vertices.len() {
                                let n = pd.vertices[i] as usize;
                                i += 1;
                                for _ in 0..n {
                                    let b = pd.vertices[i] as usize;
                                    if b < bones.len() {
                                        sort_bone(b, &bones, &mut sorted, &mut update_cache);
                                    }
                                    i += 4;
                                }
                            }
                        } else {
                            sort_bone(slot_bone, &bones, &mut sorted, &mut update_cache);
                        }
                    }
                }
                for &b in &pc.bones {
                    sort_bone(b, &bones, &mut sorted, &mut update_cache);
                }
                update_cache.push(UpdateItem::PathConstraint(cidx));
                for &b in &pc.bones {
                    sort_reset(&children_map[b], &children_map, &mut sorted);
                }
                for &b in &pc.bones {
                    sorted[b] = true;
                }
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

                            if let Some(sh_arr) = b_data.get("shear").and_then(|v| v.as_array()) {
                                for sh in sh_arr {
                                    let time = sh.get("time").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    let x = sh.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    let y = sh.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
                                    if time > duration {
                                        duration = time;
                                    }
                                    timeline.shear.push(ShearKeyframe { curve: parse_curve(sh), time, x, y });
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

                let mut path_timelines: HashMap<usize, PathConstraintTimeline> = HashMap::new();
                if let Some(pm) = anim_val.get("path").and_then(|v| v.as_object()) {
                    for (cname, cval) in pm {
                        let ci = match path_constraints.iter().position(|c| &c.name == cname) {
                            Some(i) => i,
                            None => continue,
                        };
                        let mut tl = PathConstraintTimeline::default();
                        let rd = |kf: &Value, k: &str, d: f32| kf.get(k).and_then(|x| x.as_f64()).map(|x| x as f32).unwrap_or(d);
                        for (key, dst) in [("position", 0), ("spacing", 1), ("mix", 2)] {
                            if let Some(arr) = cval.get(key).and_then(|v| v.as_array()) {
                                for kf in arr {
                                    let time = rd(kf, "time", 0.0);
                                    if time > duration {
                                        duration = time;
                                    }
                                    let (v1, v2) = match dst {
                                        0 => (rd(kf, "position", 0.0), 0.0),
                                        1 => (rd(kf, "spacing", 0.0), 0.0),
                                        _ => {
                                            let r = rd(kf, "rotateMix", 1.0);
                                            (r, rd(kf, "translateMix", 1.0))
                                        }
                                    };
                                    let k = PathKeyframe { curve: parse_curve(kf), time, v1, v2 };
                                    match dst {
                                        0 => tl.position.push(k),
                                        1 => tl.spacing.push(k),
                                        _ => tl.mix.push(k),
                                    }
                                }
                            }
                        }
                        path_timelines.insert(ci, tl);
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
                        path_constraints: path_timelines,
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
            clips,
            attachment_colors,
            paths,
            path_constraints,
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

    /// Name of the attachment active in `slot_idx` at `time` (setup attachment + attachment timeline).
    fn slot_attachment_at(&self, slot_idx: usize, anim: Option<&AnimationData>, time: f32) -> Option<String> {
        let slot = self.skeleton.slots.get(slot_idx)?;
        let mut name = slot.default_attachment.clone();
        if let Some(kfs) = anim.and_then(|a| a.slot_attachments.get(&slot.index)) {
            for kf in kfs {
                if kf.time <= time {
                    name = kf.name.clone();
                } else {
                    break;
                }
            }
        }
        name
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
                shear_x: 0.0,
                shear_y: 0.0,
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
            let mut anim_shx = 0.0;
            let mut anim_shy = 0.0;

            if let Some(anim) = anim {
                if let Some(timeline) = anim.bones.get(&i) {
                    if !timeline.rotate.is_empty() && time >= timeline.rotate[0].time {
                        anim_rot = interpolate_rotation(&timeline.rotate, time);
                    }
                    if !timeline.translate.is_empty() && time >= timeline.translate[0].time {
                        let (tx, ty) = interpolate_translation(&timeline.translate, time);
                        anim_x = tx;
                        anim_y = ty;
                    }
                    if !timeline.scale.is_empty() && time >= timeline.scale[0].time {
                        let (sx, sy) = interpolate_scale(&timeline.scale, time);
                        anim_sx = sx;
                        anim_sy = sy;
                    }
                    if !timeline.shear.is_empty() && time >= timeline.shear[0].time {
                        let (hx, hy) = interpolate_shear(&timeline.shear, time);
                        anim_shx = hx;
                        anim_shy = hy;
                    }
                }
            }

            applied[i] = AppliedTransform {
                x: b.x + anim_x,
                y: b.y + anim_y,
                rotation: b.rotation + anim_rot,
                scale_x: b.scale_x * anim_sx,
                scale_y: b.scale_y * anim_sy,
                shear_x: b.shear_x + anim_shx,
                shear_y: b.shear_y + anim_shy,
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
                        &self.skeleton.bones[b_idx],
                        applied[b_idx].x,
                        applied[b_idx].y,
                        applied[b_idx].rotation,
                        applied[b_idx].scale_x,
                        applied[b_idx].scale_y,
                        applied[b_idx].shear_x,
                        applied[b_idx].shear_y,
                    );
                }
                UpdateItem::PathConstraint(pi) => {
                    let pc = &self.skeleton.path_constraints[pi];
                    let slot = &self.skeleton.slots[pc.target_slot];
                    let att_name = match self.slot_attachment_at(pc.target_slot, anim, time) {
                        Some(n) => n,
                        None => continue,
                    };
                    let path = match self.skeleton.paths.get(&slot.name).and_then(|m| m.get(&att_name)) {
                        Some(p) => p,
                        None => continue,
                    };
                    let (mut position, mut spacing, mut rotate_mix, mut translate_mix) =
                        (pc.position, pc.spacing, pc.rotate_mix, pc.translate_mix);
                    if let Some(tl) = anim.and_then(|a| a.path_constraints.get(&pi)) {
                        if !tl.position.is_empty() && time >= tl.position[0].time {
                            position = interpolate_path_kf(&tl.position, time).0;
                        }
                        if !tl.spacing.is_empty() && time >= tl.spacing[0].time {
                            spacing = interpolate_path_kf(&tl.spacing, time).0;
                        }
                        if !tl.mix.is_empty() && time >= tl.mix[0].time {
                            let (r, t) = interpolate_path_kf(&tl.mix, time);
                            rotate_mix = r;
                            translate_mix = t;
                        }
                    }
                    let target_bone = world_mats[slot.bone_index];
                    let full = world_vertices(&path.vertices, path.vertex_count, None, target_bone, &world_mats);
                    apply_path_constraint(
                        pc,
                        &self.skeleton.bones,
                        &mut world_mats,
                        path,
                        &full,
                        target_bone,
                        position,
                        spacing,
                        rotate_mix,
                        translate_mix,
                    );
                }
                UpdateItem::IkConstraint(ik_idx) => {
                    let ik = &self.skeleton.ik_constraints[ik_idx];
                    let target_x = world_mats[ik.target].wx;
                    let target_y = world_mats[ik.target].wy;

                    if ik.bones.len() == 1 {
                        // Port of Spine 3.8 IkConstraint.apply(bone, targetX, targetY, ...)
                        let b_idx = ik.bones[0];
                        let b_bone = &self.skeleton.bones[b_idx];
                        let p_idx = b_bone.parent;
                        let p_mat = p_idx.map(|p| world_mats[p]).unwrap_or_default();
                        let (pa, mut pb, pc, mut pd) = (p_mat.wa, p_mat.wb, p_mat.wc, p_mat.wd);
                        let ap = applied[b_idx];

                        let mut rotation_ik = -ap.shear_x - ap.rotation;
                        let (tx, ty);
                        match b_bone.inherit {
                            BoneInherit::OnlyTranslation => {
                                tx = target_x - world_mats[b_idx].wx;
                                ty = target_y - world_mats[b_idx].wy;
                            }
                            mode => {
                                if mode == BoneInherit::NoRotationOrReflection {
                                    let s = (pa * pd - pb * pc).abs() / (pa * pa + pc * pc).max(1e-8);
                                    pb = -pc * s;
                                    pd = pa * s;
                                    rotation_ik += pc.atan2(pa).to_degrees();
                                }
                                let x = target_x - p_mat.wx;
                                let y = target_y - p_mat.wy;
                                let det = pa * pd - pb * pc;
                                if det.abs() > 1e-8 {
                                    tx = (x * pd - y * pb) / det - ap.x;
                                    ty = (y * pa - x * pc) / det - ap.y;
                                } else {
                                    tx = 0.0;
                                    ty = 0.0;
                                }
                            }
                        }
                        rotation_ik += ty.atan2(tx).to_degrees();
                        if ap.scale_x < 0.0 {
                            rotation_ik += 180.0;
                        }
                        while rotation_ik > 180.0 {
                            rotation_ik -= 360.0;
                        }
                        while rotation_ik < -180.0 {
                            rotation_ik += 360.0;
                        }

                        let mut sx = ap.scale_x;
                        let mut sy = ap.scale_y;
                        if ik.compress || ik.stretch {
                            let (stx, sty) = match b_bone.inherit {
                                BoneInherit::NoScale | BoneInherit::NoScaleOrReflection => (
                                    target_x - world_mats[b_idx].wx,
                                    target_y - world_mats[b_idx].wy,
                                ),
                                _ => (tx, ty),
                            };
                            let bl = b_bone.length * sx;
                            let dd = (stx * stx + sty * sty).sqrt();
                            // same operator precedence as the reference runtime
                            if (ik.compress && dd < bl) || (ik.stretch && dd > bl && bl > 1e-4) {
                                let s = (dd / bl - 1.0) * ik.mix + 1.0;
                                sx *= s;
                                if ik.uniform {
                                    sy *= s;
                                }
                            }
                        }

                        let final_rot = ap.rotation + rotation_ik * ik.mix;
                        applied[b_idx].rotation = final_rot;
                        applied[b_idx].scale_x = sx;
                        applied[b_idx].scale_y = sy;

                        let p_ref = p_idx.map(|p| &world_mats[p]);
                        world_mats[b_idx] = update_world_transform_with(
                            p_ref,
                            &self.skeleton.bones[b_idx],
                            ap.x,
                            ap.y,
                            final_rot,
                            sx,
                            sy,
                            ap.shear_x,
                            ap.shear_y,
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
                                &self.skeleton.bones[parent_idx],
                                px,
                                py,
                                final_rot,
                                applied[parent_idx].scale_x,
                                applied[parent_idx].scale_y,
                                applied[parent_idx].shear_x,
                                applied[parent_idx].shear_y,
                            );
                            world_mats[child_idx] = update_world_transform_with(
                                Some(&world_mats[parent_idx]),
                                &self.skeleton.bones[child_idx],
                                cx,
                                cy,
                                0.0,
                                applied[child_idx].scale_x,
                                applied[child_idx].scale_y,
                                applied[child_idx].shear_x,
                                applied[child_idx].shear_y,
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
                            &self.skeleton.bones[parent_idx],
                            px,
                            py,
                            final_parent_rot,
                            sx,
                            applied[parent_idx].scale_y,
                            applied[parent_idx].shear_x,
                            applied[parent_idx].shear_y,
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
                            &self.skeleton.bones[child_idx],
                            cx,
                            cy,
                            final_child_rot,
                            applied[child_idx].scale_x,
                            applied[child_idx].scale_y,
                            applied[child_idx].shear_x,
                            applied[child_idx].shear_y,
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

    /// Builds world-space geometry for every visible attachment, in draw order.
    /// Handles draw-order / attachment / colour / deform timelines, attachment tint and
    /// clipping attachments exactly like the reference Spine runtime.
    fn build_draw_items(
        &self,
        world_mats: &[WorldMatrix],
        time: f32,
        anim: Option<&AnimationData>,
    ) -> Vec<DrawItem> {
        let mut items: Vec<DrawItem> = Vec::new();
        let mut clipper = Clipper::default();

        let slot_order: Vec<usize> = match anim {
            Some(anim) if !anim.draw_orders.is_empty() => {
                let mut active_order = None;
                for kf in &anim.draw_orders {
                    if kf.time <= time {
                        active_order = Some(&kf.slots);
                    } else {
                        break;
                    }
                }
                active_order.cloned().unwrap_or_else(|| (0..self.skeleton.slots.len()).collect())
            }
            _ => (0..self.skeleton.slots.len()).collect(),
        };

        let mut cur_deform: Vec<f32> = Vec::new();

        for slot_idx in slot_order {
            let slot = match self.skeleton.slots.get(slot_idx) {
                Some(s) => s,
                None => continue,
            };

            let mut active_att_name = slot.default_attachment.clone();
            let mut slot_color: [f32; 4] = slot.color_rgba;
            if let Some(anim) = anim {
                if let Some(slot_kf) = anim.slot_attachments.get(&slot.index) {
                    for kf in slot_kf {
                        if kf.time <= time {
                            active_att_name = kf.name.clone();
                        } else {
                            break;
                        }
                    }
                }
                if let Some(color_kfs) = anim.slot_colors.get(&slot.index) {
                    // before the first key the setup colour stays in effect
                    if !color_kfs.is_empty() && time >= color_kfs[0].time {
                        slot_color = interpolate_color(color_kfs, time);
                    }
                }
            }

            let att_name = match active_att_name {
                Some(n) => n,
                None => {
                    clipper.clip_end_with_slot(&slot.name);
                    continue;
                }
            };

            let bone_mat = match world_mats.get(slot.bone_index) {
                Some(m) => *m,
                None => continue,
            };

            // ---- clipping attachment
            if let Some(clip) = self.skeleton.clips.get(&slot.name).and_then(|m| m.get(&att_name)) {
                if !clipper.is_clipping() {
                    let poly = world_vertices(&clip.vertices, clip.vertex_count, None, bone_mat, world_mats);
                    if poly.len() >= 6 {
                        clipper.clip_start(poly, clip.end_slot.clone());
                    }
                }
                continue;
            }

            let att = match self.skeleton.attachments.get(&slot.name).and_then(|m| m.get(&att_name)) {
                Some(a) => a,
                None => {
                    clipper.clip_end_with_slot(&slot.name);
                    continue;
                }
            };

            // attachment tint (premultiplied the same way the slot colour is)
            let tint = self
                .skeleton
                .attachment_colors
                .get(&slot.name)
                .and_then(|m| m.get(&att_name))
                .copied()
                .unwrap_or([1.0, 1.0, 1.0, 1.0]);
            // Same maths as the reference runtime: tint, then premultiply in gamma space.
            // (egui's `from_rgba_unmultiplied` premultiplies in linear space, which makes
            // translucent slots look too bright compared with Spine.)
            let to_u8 = |f: f32| (f * 255.0).round().clamp(0.0, 255.0) as u8;
            let fa = (slot_color[3] * tint[3]).clamp(0.0, 1.0);
            let final_color = Color32::from_rgba_premultiplied(
                to_u8(slot_color[0] * tint[0] * fa),
                to_u8(slot_color[1] * tint[1] * fa),
                to_u8(slot_color[2] * tint[2] * fa),
                to_u8(fa),
            );

            if final_color.a() == 0 {
                clipper.clip_end_with_slot(&slot.name);
                continue;
            }

            // ---- geometry in world space
            let (page_name, positions, uvs, tris): (String, Vec<f32>, Vec<f32>, Vec<u32>) = match att {
                AttachmentData::Region { x, y, rotation, scale_x, scale_y, width, height, path, .. } => {
                    let region = match self.atlas.regions.get(path) {
                        Some(r) => r,
                        None => {
                            clipper.clip_end_with_slot(&slot.name);
                            continue;
                        }
                    };
                    let c = self.compute_region_corners(
                        bone_mat, *x, *y, *rotation, *scale_x, *scale_y, *width, *height, region,
                    );
                    let uv = if region.rotate {
                        [region.u2, region.v2, region.u, region.v2, region.u, region.v, region.u2, region.v]
                    } else {
                        [region.u, region.v2, region.u, region.v, region.u2, region.v, region.u2, region.v2]
                    };
                    (
                        region.page_name.clone(),
                        vec![c[0].x, c[0].y, c[1].x, c[1].y, c[2].x, c[2].y, c[3].x, c[3].y],
                        uv.to_vec(),
                        vec![0, 1, 2, 2, 3, 0],
                    )
                }
                AttachmentData::Mesh { path, uvs: reg_uvs, triangles, vertices, .. } => {
                    let region = match self.atlas.regions.get(path) {
                        Some(r) => r,
                        None => {
                            clipper.clip_end_with_slot(&slot.name);
                            continue;
                        }
                    };
                    let tex_size = self
                        .atlas
                        .pages
                        .iter()
                        .find(|p| p.name == region.page_name)
                        .map(|p| Vec2::new(p.width, p.height))
                        .unwrap_or(Vec2::new(1024.0, 1024.0));

                    cur_deform.clear();
                    if let Some(anim) = anim {
                        if let Some(def_kfs) = anim.deforms.get(&(slot.index, att_name.clone())) {
                            // before the first key there is no deform (setup pose)
                            if !def_kfs.is_empty() && time >= def_kfs[0].time {
                                interpolate_deform(def_kfs, time, &mut cur_deform);
                            }
                        }
                    }

                    let n = reg_uvs.len() / 2;
                    let deform = if cur_deform.is_empty() { None } else { Some(cur_deform.as_slice()) };
                    let pos = world_vertices(vertices, n, deform, bone_mat, world_mats);
                    let mut uv = Vec::with_capacity(n * 2);
                    for i in 0..n {
                        let (u, v) = compute_mesh_uv(region, reg_uvs[i * 2], reg_uvs[i * 2 + 1], tex_size);
                        uv.push(u);
                        uv.push(v);
                    }
                    (
                        region.page_name.clone(),
                        pos,
                        uv,
                        triangles.iter().map(|&t| t as u32).collect(),
                    )
                }
            };

            let verts: Vec<DrawVertex>;
            let indices: Vec<u32>;
            if clipper.is_clipping() {
                let (cv, ct) = clipper.clip_triangles(&positions, &tris, &uvs);
                verts = cv
                    .into_iter()
                    .map(|v| DrawVertex { x: v.x, y: v.y, u: v.u, v: v.v, color: final_color })
                    .collect();
                indices = ct;
            } else {
                let mut vv = Vec::with_capacity(positions.len() / 2);
                for i in 0..positions.len() / 2 {
                    vv.push(DrawVertex {
                        x: positions[i * 2],
                        y: positions[i * 2 + 1],
                        u: uvs[i * 2],
                        v: uvs[i * 2 + 1],
                        color: final_color,
                    });
                }
                verts = vv;
                indices = tris;
            }

            if !verts.is_empty() && !indices.is_empty() {
                items.push(DrawItem {
                    slot_name: slot.name.clone(),
                    att_name: att_name.clone(),
                    page: page_name,
                    verts,
                    indices,
                });
            }
            clipper.clip_end_with_slot(&slot.name);
        }
        clipper.clip_end();
        items
    }

    /// Renders into `viewport_rect` (fit + clip). Same as before.
    pub fn render(&self, ui: &mut egui::Ui, viewport_rect: Rect, cam_zoom: f32, cam_offset: Vec2) {
        self.render_fit(ui, viewport_rect, viewport_rect, cam_zoom, cam_offset);
    }

    /// Fits the skeleton into `fit_rect` but clips drawing to `clip_rect`
    /// (so zoomed-in content can extend past the fit box).
    pub fn render_fit(&self, ui: &mut egui::Ui, viewport_rect: Rect, clip_rect: Rect, cam_zoom: f32, cam_offset: Vec2) {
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

        let to_screen = |x: f32, y: f32| -> Pos2 {
            let sx = viewport_rect.center().x + (x - bounds_center.x) * scale * cam_zoom + cam_offset.x;
            let sy = viewport_rect.center().y - (y - bounds_center.y) * scale * cam_zoom + cam_offset.y;
            Pos2::new(sx, sy)
        };

        let world_mats = self.evaluate_bones(self.anim_time);
        let anim = self
            .active_anim
            .as_ref()
            .and_then(|name| self.skeleton.animations.get(name));

        let items = self.build_draw_items(&world_mats, self.anim_time, anim);
        let painter = ui.painter().with_clip_rect(clip_rect);

        // Merge consecutive items that share a texture page into one egui mesh.
        let mut current: Option<(String, egui::Mesh)> = None;
        let flush = |current: &mut Option<(String, egui::Mesh)>, p: &egui::Painter| {
            if let Some((_page, mesh)) = current.take() {
                if !mesh.is_empty() {
                    p.add(egui::Shape::mesh(mesh));
                }
            }
        };

        for item in items {
            let tex_handle = match self.textures.get(&item.page) {
                Some(t) => t,
                None => continue,
            };
            if let Some((ref cur_page, _)) = current {
                if cur_page != &item.page {
                    flush(&mut current, &painter);
                }
            }
            if current.is_none() {
                current = Some((item.page.clone(), egui::Mesh::with_texture(tex_handle.id())));
            }
            if let Some((_, ref mut mesh)) = current {
                let base = mesh.vertices.len() as u32;
                for v in &item.verts {
                    mesh.vertices.push(egui::epaint::Vertex {
                        pos: to_screen(v.x, v.y),
                        uv: Pos2::new(v.u, v.v),
                        color: v.color,
                    });
                }
                for tri in item.indices.chunks(3) {
                    if tri.len() == 3 {
                        mesh.add_triangle(base + tri[0], base + tri[1], base + tri[2]);
                    }
                }
            }
        }
        flush(&mut current, &painter);
    }
}

#[derive(Clone, Copy)]
struct DrawVertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
    /// premultiplied (egui convention)
    color: Color32,
}

#[derive(Clone)]
struct DrawItem {
    #[allow(dead_code)]
    slot_name: String,
    #[allow(dead_code)]
    att_name: String,
    page: String,
    verts: Vec<DrawVertex>,
    indices: Vec<u32>,
}

/// World-space vertices of an (optionally weighted / deformed) vertex attachment.
fn world_vertices(
    vertices: &[f32],
    vertex_count: usize,
    deform: Option<&[f32]>,
    bone: WorldMatrix,
    world_mats: &[WorldMatrix],
) -> Vec<f32> {
    let mut out = Vec::with_capacity(vertex_count * 2);
    if vertices.len() == vertex_count * 2 {
        let src = match deform {
            Some(d) if d.len() == vertices.len() => d,
            _ => vertices,
        };
        for i in 0..vertex_count {
            let (vx, vy) = (src[i * 2], src[i * 2 + 1]);
            out.push(vx * bone.wa + vy * bone.wb + bone.wx);
            out.push(vx * bone.wc + vy * bone.wd + bone.wy);
        }
    } else {
        let mut v_idx = 0usize;
        let mut def_idx = 0usize;
        for _ in 0..vertex_count {
            if v_idx >= vertices.len() {
                break;
            }
            let count = vertices[v_idx] as usize;
            v_idx += 1;
            let (mut px, mut py) = (0.0f32, 0.0f32);
            for _ in 0..count {
                let b_idx = vertices[v_idx] as usize;
                let bx = vertices[v_idx + 1];
                let by = vertices[v_idx + 2];
                let weight = vertices[v_idx + 3];
                v_idx += 4;
                let (dx, dy) = match deform {
                    Some(d) if def_idx + 1 < d.len() => (d[def_idx], d[def_idx + 1]),
                    _ => (0.0, 0.0),
                };
                def_idx += 2;
                if let Some(m) = world_mats.get(b_idx) {
                    let (vx, vy) = (bx + dx, by + dy);
                    px += weight * (vx * m.wa + vy * m.wb + m.wx);
                    py += weight * (vx * m.wc + vy * m.wd + m.wy);
                }
            }
            out.push(px);
            out.push(py);
        }
    }
    out
}


// ============================================================================
// Clipping (port of spine-ts SkeletonClipping + Triangulator, Spine 3.8)
// ============================================================================

/// A clipping attachment (polygon that masks the following slots).
#[derive(Debug, Clone)]
pub struct ClipData {
    pub vertices: Vec<f32>,
    pub vertex_count: usize,
    pub end_slot: Option<String>,
}

fn tri_positive_area(p1x: f32, p1y: f32, p2x: f32, p2y: f32, p3x: f32, p3y: f32) -> bool {
    p1x * (p3y - p2y) + p2x * (p1y - p3y) + p3x * (p2y - p1y) >= 0.0
}

fn tri_winding(p1x: f32, p1y: f32, p2x: f32, p2y: f32, p3x: f32, p3y: f32) -> i32 {
    let px = p2x - p1x;
    let py = p2y - p1y;
    if p3x * py - p3y * px + px * p1y - p1x * py >= 0.0 {
        1
    } else {
        -1
    }
}

fn tri_is_concave(index: usize, vertex_count: usize, v: &[f32], indices: &[usize]) -> bool {
    let previous = indices[(vertex_count + index - 1) % vertex_count] << 1;
    let current = indices[index] << 1;
    let next = indices[(index + 1) % vertex_count] << 1;
    !tri_positive_area(v[previous], v[previous + 1], v[current], v[current + 1], v[next], v[next + 1])
}

fn triangulate(vertices: &[f32]) -> Vec<usize> {
    let mut vertex_count = vertices.len() >> 1;
    let mut indices: Vec<usize> = (0..vertex_count).collect();
    let mut is_concave: Vec<bool> =
        (0..vertex_count).map(|i| tri_is_concave(i, vertex_count, vertices, &indices)).collect();
    let mut triangles: Vec<usize> = Vec::new();

    while vertex_count > 3 {
        let mut previous = vertex_count - 1;
        let mut i = 0usize;
        let mut next = 1usize;
        loop {
            let mut found = false;
            if !is_concave[i] {
                let p1 = indices[previous] << 1;
                let p2 = indices[i] << 1;
                let p3 = indices[next] << 1;
                let (p1x, p1y) = (vertices[p1], vertices[p1 + 1]);
                let (p2x, p2y) = (vertices[p2], vertices[p2 + 1]);
                let (p3x, p3y) = (vertices[p3], vertices[p3 + 1]);
                let mut ii = (next + 1) % vertex_count;
                let mut blocked = false;
                while ii != previous {
                    if is_concave[ii] {
                        let v = indices[ii] << 1;
                        let (vx, vy) = (vertices[v], vertices[v + 1]);
                        if tri_positive_area(p3x, p3y, p1x, p1y, vx, vy)
                            && tri_positive_area(p1x, p1y, p2x, p2y, vx, vy)
                            && tri_positive_area(p2x, p2y, p3x, p3y, vx, vy)
                        {
                            blocked = true;
                            break;
                        }
                    }
                    ii = (ii + 1) % vertex_count;
                }
                if !blocked {
                    found = true;
                }
            }
            if found {
                break;
            }
            if next == 0 {
                loop {
                    if !is_concave[i] {
                        break;
                    }
                    if i == 0 {
                        break;
                    }
                    i -= 1;
                    if i == 0 {
                        break;
                    }
                }
                break;
            }
            previous = i;
            i = next;
            next = (next + 1) % vertex_count;
        }

        triangles.push(indices[(vertex_count + i - 1) % vertex_count]);
        triangles.push(indices[i]);
        triangles.push(indices[(i + 1) % vertex_count]);
        indices.remove(i);
        is_concave.remove(i);
        vertex_count -= 1;
        let previous_index = (vertex_count + i - 1) % vertex_count;
        let next_index = if i == vertex_count { 0 } else { i };
        is_concave[previous_index] = tri_is_concave(previous_index, vertex_count, vertices, &indices);
        is_concave[next_index] = tri_is_concave(next_index, vertex_count, vertices, &indices);
    }
    if vertex_count == 3 {
        triangles.push(indices[2]);
        triangles.push(indices[0]);
        triangles.push(indices[1]);
    }
    triangles
}

fn decompose(vertices: &[f32], triangles: &[usize]) -> Vec<Vec<f32>> {
    let mut convex: Vec<Vec<f32>> = Vec::new();
    let mut convex_idx: Vec<Vec<usize>> = Vec::new();
    let mut polygon: Vec<f32> = Vec::new();
    let mut polygon_indices: Vec<usize> = Vec::new();
    let mut fan_base: i64 = -1;
    let mut last_winding = 0;

    let mut i = 0;
    while i + 2 < triangles.len() {
        let t1 = triangles[i] << 1;
        let t2 = triangles[i + 1] << 1;
        let t3 = triangles[i + 2] << 1;
        let (x1, y1) = (vertices[t1], vertices[t1 + 1]);
        let (x2, y2) = (vertices[t2], vertices[t2 + 1]);
        let (x3, y3) = (vertices[t3], vertices[t3 + 1]);
        let mut merged = false;
        if fan_base == t1 as i64 {
            let o = polygon.len() - 4;
            let w1 = tri_winding(polygon[o], polygon[o + 1], polygon[o + 2], polygon[o + 3], x3, y3);
            let w2 = tri_winding(x3, y3, polygon[0], polygon[1], polygon[2], polygon[3]);
            if w1 == last_winding && w2 == last_winding {
                polygon.push(x3);
                polygon.push(y3);
                polygon_indices.push(t3);
                merged = true;
            }
        }
        if !merged {
            if !polygon.is_empty() {
                convex.push(std::mem::take(&mut polygon));
                convex_idx.push(std::mem::take(&mut polygon_indices));
            }
            polygon = vec![x1, y1, x2, y2, x3, y3];
            polygon_indices = vec![t1, t2, t3];
            last_winding = tri_winding(x1, y1, x2, y2, x3, y3);
            fan_base = t1 as i64;
        }
        i += 3;
    }
    if !polygon.is_empty() {
        convex.push(polygon);
        convex_idx.push(polygon_indices);
    }

    let n = convex.len();
    for i in 0..n {
        if convex_idx[i].is_empty() {
            continue;
        }
        let first_index = convex_idx[i][0];
        let last_index = *convex_idx[i].last().unwrap();
        let o = convex[i].len() - 4;
        let mut prev_prev_x = convex[i][o];
        let mut prev_prev_y = convex[i][o + 1];
        let mut prev_x = convex[i][o + 2];
        let mut prev_y = convex[i][o + 3];
        let first_x = convex[i][0];
        let first_y = convex[i][1];
        let second_x = convex[i][2];
        let second_y = convex[i][3];
        let winding = tri_winding(prev_prev_x, prev_prev_y, prev_x, prev_y, first_x, first_y);

        let mut ii = 0usize;
        while ii < n {
            if ii == i {
                ii += 1;
                continue;
            }
            if convex_idx[ii].len() != 3 {
                ii += 1;
                continue;
            }
            let other_first = convex_idx[ii][0];
            let other_second = convex_idx[ii][1];
            let other_last = convex_idx[ii][2];
            let ol = convex[ii].len();
            let x3 = convex[ii][ol - 2];
            let y3 = convex[ii][ol - 1];
            if other_first != first_index || other_second != last_index {
                ii += 1;
                continue;
            }
            let w1 = tri_winding(prev_prev_x, prev_prev_y, prev_x, prev_y, x3, y3);
            let w2 = tri_winding(x3, y3, first_x, first_y, second_x, second_y);
            if w1 == winding && w2 == winding {
                convex[ii].clear();
                convex_idx[ii].clear();
                convex[i].push(x3);
                convex[i].push(y3);
                convex_idx[i].push(other_last);
                prev_prev_x = prev_x;
                prev_prev_y = prev_y;
                prev_x = x3;
                prev_y = y3;
                // spine-ts sets ii = 0 and then the for-loop increments it, so scanning restarts at 1
                ii = 1;
                continue;
            }
            ii += 1;
        }
    }

    convex.retain(|p| !p.is_empty());
    convex
}

fn make_clockwise(polygon: &mut [f32]) {
    let len = polygon.len();
    if len < 4 {
        return;
    }
    let mut area = polygon[len - 2] * polygon[1] - polygon[0] * polygon[len - 1];
    let mut i = 0usize;
    while i + 3 < len + 0 && i < len.saturating_sub(3) {
        let (p1x, p1y, p2x, p2y) = (polygon[i], polygon[i + 1], polygon[i + 2], polygon[i + 3]);
        area += p1x * p2y - p2x * p1y;
        i += 2;
    }
    if area < 0.0 {
        return;
    }
    let last_x = len - 2;
    let n = len >> 1;
    let mut i = 0usize;
    while i < n {
        let x = polygon[i];
        let y = polygon[i + 1];
        let other = last_x - i;
        polygon[i] = polygon[other];
        polygon[i + 1] = polygon[other + 1];
        polygon[other] = x;
        polygon[other + 1] = y;
        i += 2;
    }
}

/// Stateful clipper: mirrors `spine.SkeletonClipping`.
#[derive(Default)]
struct Clipper {
    polygons: Option<Vec<Vec<f32>>>,
    end_slot: Option<String>,
}

#[derive(Clone, Copy)]
struct ClipVertex {
    x: f32,
    y: f32,
    u: f32,
    v: f32,
}

impl Clipper {
    fn is_clipping(&self) -> bool {
        self.polygons.is_some()
    }

    fn clip_start(&mut self, world_polygon: Vec<f32>, end_slot: Option<String>) {
        if self.is_clipping() {
            return;
        }
        let mut poly = world_polygon;
        make_clockwise(&mut poly);
        let tris = triangulate(&poly);
        let mut polygons = decompose(&poly, &tris);
        for p in polygons.iter_mut() {
            make_clockwise(p);
            let (a, b) = (p[0], p[1]);
            p.push(a);
            p.push(b);
        }
        self.polygons = Some(polygons);
        self.end_slot = end_slot;
    }

    fn clip_end_with_slot(&mut self, slot_name: &str) {
        if self.is_clipping() && self.end_slot.as_deref() == Some(slot_name) {
            self.clip_end();
        }
    }

    fn clip_end(&mut self) {
        self.polygons = None;
        self.end_slot = None;
    }

    /// Sutherland-Hodgman. Returns (clipped, output).
    fn clip(
        x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32,
        clipping_area: &[f32],
        out: &mut Vec<f32>,
    ) -> bool {
        let mut clipped = false;
        let mut input: Vec<f32> = vec![x1, y1, x2, y2, x3, y3, x1, y1];
        let mut output: Vec<f32> = Vec::new();
        let last = clipping_area.len() - 4;
        let mut i = 0usize;
        loop {
            let edge_x = clipping_area[i];
            let edge_y = clipping_area[i + 1];
            let edge_x2 = clipping_area[i + 2];
            let edge_y2 = clipping_area[i + 3];
            let delta_x = edge_x - edge_x2;
            let delta_y = edge_y - edge_y2;
            let input_len = input.len() - 2;
            let output_start = output.len();
            let mut ii = 0usize;
            while ii < input_len {
                let input_x = input[ii];
                let input_y = input[ii + 1];
                let input_x2 = input[ii + 2];
                let input_y2 = input[ii + 3];
                let side2 = delta_x * (input_y2 - edge_y2) - delta_y * (input_x2 - edge_x2) > 0.0;
                if delta_x * (input_y - edge_y2) - delta_y * (input_x - edge_x2) > 0.0 {
                    if side2 {
                        output.push(input_x2);
                        output.push(input_y2);
                        ii += 2;
                        continue;
                    }
                    let c0 = input_y2 - input_y;
                    let c2 = input_x2 - input_x;
                    let s = c0 * (edge_x2 - edge_x) - c2 * (edge_y2 - edge_y);
                    if s.abs() > 0.000001 {
                        let ua = (c2 * (edge_y - input_y) - c0 * (edge_x - input_x)) / s;
                        output.push(edge_x + (edge_x2 - edge_x) * ua);
                        output.push(edge_y + (edge_y2 - edge_y) * ua);
                    } else {
                        output.push(edge_x);
                        output.push(edge_y);
                    }
                } else if side2 {
                    let c0 = input_y2 - input_y;
                    let c2 = input_x2 - input_x;
                    let s = c0 * (edge_x2 - edge_x) - c2 * (edge_y2 - edge_y);
                    if s.abs() > 0.000001 {
                        let ua = (c2 * (edge_y - input_y) - c0 * (edge_x - input_x)) / s;
                        output.push(edge_x + (edge_x2 - edge_x) * ua);
                        output.push(edge_y + (edge_y2 - edge_y) * ua);
                    } else {
                        output.push(edge_x);
                        output.push(edge_y);
                    }
                    output.push(input_x2);
                    output.push(input_y2);
                }
                clipped = true;
                ii += 2;
            }
            if output_start == output.len() {
                out.clear();
                return true;
            }
            let (f0, f1) = (output[0], output[1]);
            output.push(f0);
            output.push(f1);
            if i == last {
                break;
            }
            std::mem::swap(&mut input, &mut output);
            output.clear();
            i += 2;
        }
        out.clear();
        let n = output.len() - 2;
        out.extend_from_slice(&output[..n]);
        clipped
    }

    /// Clips triangles (positions/uvs at stride 2). Returns (vertices, triangles).
    fn clip_triangles(
        &self,
        vertices: &[f32],
        triangles: &[u32],
        uvs: &[f32],
    ) -> (Vec<ClipVertex>, Vec<u32>) {
        let polygons = match &self.polygons {
            Some(p) => p,
            None => return (Vec::new(), Vec::new()),
        };
        let mut out_v: Vec<ClipVertex> = Vec::new();
        let mut out_t: Vec<u32> = Vec::new();
        let mut index: u32 = 0;
        let mut clip_output: Vec<f32> = Vec::new();

        let mut i = 0usize;
        'outer: while i + 2 < triangles.len() {
            let o1 = (triangles[i] as usize) << 1;
            let o2 = (triangles[i + 1] as usize) << 1;
            let o3 = (triangles[i + 2] as usize) << 1;
            let (x1, y1, u1, v1) = (vertices[o1], vertices[o1 + 1], uvs[o1], uvs[o1 + 1]);
            let (x2, y2, u2, v2) = (vertices[o2], vertices[o2 + 1], uvs[o2], uvs[o2 + 1]);
            let (x3, y3, u3, v3) = (vertices[o3], vertices[o3 + 1], uvs[o3], uvs[o3 + 1]);
            i += 3;

            for poly in polygons.iter() {
                if Self::clip(x1, y1, x2, y2, x3, y3, poly, &mut clip_output) {
                    let len = clip_output.len();
                    if len == 0 {
                        continue;
                    }
                    let d0 = y2 - y3;
                    let d1 = x3 - x2;
                    let d2 = x1 - x3;
                    let d4 = y3 - y1;
                    let d = 1.0 / (d0 * d2 + d1 * (y1 - y3));
                    let mut count = len >> 1;
                    let mut ii = 0usize;
                    while ii < len {
                        let x = clip_output[ii];
                        let y = clip_output[ii + 1];
                        let c0 = x - x3;
                        let c1 = y - y3;
                        let a = (d0 * c0 + d1 * c1) * d;
                        let b = (d4 * c0 + d2 * c1) * d;
                        let c = 1.0 - a - b;
                        out_v.push(ClipVertex {
                            x,
                            y,
                            u: u1 * a + u2 * b + u3 * c,
                            v: v1 * a + v2 * b + v3 * c,
                        });
                        ii += 2;
                    }
                    count -= 1;
                    for k in 1..count {
                        out_t.push(index);
                        out_t.push(index + k as u32);
                        out_t.push(index + k as u32 + 1);
                    }
                    index += count as u32 + 1;
                } else {
                    out_v.push(ClipVertex { x: x1, y: y1, u: u1, v: v1 });
                    out_v.push(ClipVertex { x: x2, y: y2, u: u2, v: v2 });
                    out_v.push(ClipVertex { x: x3, y: y3, u: u3, v: v3 });
                    out_t.push(index);
                    out_t.push(index + 1);
                    out_t.push(index + 2);
                    index += 3;
                    continue 'outer;
                }
            }
        }
        (out_v, out_t)
    }
}


// ============================================================================
// Path constraints (port of spine-ts PathConstraint, Spine 3.8)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathPositionMode {
    Fixed,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathSpacingMode {
    Length,
    Fixed,
    Percent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathRotateMode {
    Tangent,
    Chain,
    ChainScale,
}

/// A path attachment (bezier spline the constrained bones follow).
#[derive(Debug, Clone)]
pub struct PathData {
    pub vertices: Vec<f32>,
    pub vertex_count: usize,
    pub lengths: Vec<f32>,
    pub closed: bool,
    pub constant_speed: bool,
}

#[derive(Debug, Clone)]
pub struct PathConstraintData {
    pub name: String,
    pub order: i32,
    pub bones: Vec<usize>,
    pub target_slot: usize,
    pub position_mode: PathPositionMode,
    pub spacing_mode: PathSpacingMode,
    pub rotate_mode: PathRotateMode,
    pub offset_rotation: f32,
    pub position: f32,
    pub spacing: f32,
    pub rotate_mix: f32,
    pub translate_mix: f32,
}

#[derive(Debug, Clone)]
pub struct PathKeyframe {
    pub curve: Curve,
    pub time: f32,
    pub v1: f32,
    pub v2: f32,
}

#[derive(Debug, Clone, Default)]
pub struct PathConstraintTimeline {
    pub position: Vec<PathKeyframe>,
    pub spacing: Vec<PathKeyframe>,
    /// v1 = rotateMix, v2 = translateMix
    pub mix: Vec<PathKeyframe>,
}

fn interpolate_path_kf(kfs: &[PathKeyframe], time: f32) -> (f32, f32) {
    let last = kfs.last().unwrap();
    if time >= last.time {
        return (last.v1, last.v2);
    }
    for i in 0..kfs.len() - 1 {
        let k0 = &kfs[i];
        let k1 = &kfs[i + 1];
        if time >= k0.time && time < k1.time {
            let f = curve_percent(k0.curve, (time - k0.time) / (k1.time - k0.time));
            return (k0.v1 + (k1.v1 - k0.v1) * f, k0.v2 + (k1.v2 - k0.v2) * f);
        }
    }
    (last.v1, last.v2)
}

fn path_add_before_position(p: f32, temp: &[f32], i: usize, out: &mut [f32], o: usize) {
    let x1 = temp[i];
    let y1 = temp[i + 1];
    let dx = temp[i + 2] - x1;
    let dy = temp[i + 3] - y1;
    let r = dy.atan2(dx);
    out[o] = x1 + p * r.cos();
    out[o + 1] = y1 + p * r.sin();
    out[o + 2] = r;
}

fn path_add_after_position(p: f32, temp: &[f32], i: usize, out: &mut [f32], o: usize) {
    let x1 = temp[i + 2];
    let y1 = temp[i + 3];
    let dx = x1 - temp[i];
    let dy = y1 - temp[i + 1];
    let r = dy.atan2(dx);
    out[o] = x1 + p * r.cos();
    out[o + 1] = y1 + p * r.sin();
    out[o + 2] = r;
}

#[allow(clippy::too_many_arguments)]
fn path_add_curve_position(
    p: f32, x1: f32, y1: f32, cx1: f32, cy1: f32, cx2: f32, cy2: f32, x2: f32, y2: f32,
    out: &mut [f32], o: usize, tangents: bool,
) {
    if p == 0.0 || p.is_nan() {
        out[o] = x1;
        out[o + 1] = y1;
        out[o + 2] = (cy1 - y1).atan2(cx1 - x1);
        return;
    }
    let tt = p * p;
    let ttt = tt * p;
    let u = 1.0 - p;
    let uu = u * u;
    let uuu = uu * u;
    let ut = u * p;
    let ut3 = ut * 3.0;
    let uut3 = u * ut3;
    let utt3 = ut3 * p;
    let x = x1 * uuu + cx1 * uut3 + cx2 * utt3 + x2 * ttt;
    let y = y1 * uuu + cy1 * uut3 + cy2 * utt3 + y2 * ttt;
    out[o] = x;
    out[o + 1] = y;
    if tangents {
        if p < 0.001 {
            out[o + 2] = (cy1 - y1).atan2(cx1 - x1);
        } else {
            out[o + 2] = (y - (y1 * uu + cy1 * ut * 2.0 + cy2 * tt))
                .atan2(x - (x1 * uu + cx1 * ut * 2.0 + cx2 * tt));
        }
    }
}

/// `full` = world-space path vertices (x,y pairs). Returns positions: [x,y,rot] * spacesCount + 2.
#[allow(clippy::too_many_arguments)]
fn path_compute_world_positions(
    path: &PathData,
    full: &[f32],
    mut position: f32,
    spaces: &mut [f32],
    spaces_count: usize,
    tangents: bool,
    percent_position: bool,
    percent_spacing: bool,
) -> Vec<f32> {
    const NONE: i64 = -1;
    const BEFORE: i64 = -2;
    const AFTER: i64 = -3;
    let mut out = vec![0.0f32; spaces_count * 3 + 2];
    let closed = path.closed;
    let mut vertices_length = full.len();
    let mut curve_count = (vertices_length / 6) as i64;
    let mut prev_curve = NONE;
    let copy = |start: usize, count: usize, world: &mut [f32], offset: usize| {
        for k in 0..count {
            world[offset + k] = full.get(start + k).copied().unwrap_or(0.0);
        }
    };

    if !path.constant_speed {
        let lengths = &path.lengths;
        curve_count -= if closed { 1 } else { 2 };
        if curve_count < 0 || lengths.is_empty() {
            return out;
        }
        let cc = curve_count as usize;
        let path_length = lengths[cc.min(lengths.len() - 1)];
        if percent_position {
            position *= path_length;
        }
        if percent_spacing {
            for s in spaces.iter_mut().take(spaces_count).skip(1) {
                *s *= path_length;
            }
        }
        let mut world = [0.0f32; 8];
        let mut curve: usize = 0;
        let mut o = 0usize;
        for i in 0..spaces_count {
            let space = spaces[i];
            position += space;
            let mut p = position;
            if closed {
                p %= path_length;
                if p < 0.0 {
                    p += path_length;
                }
                curve = 0;
            } else if p < 0.0 {
                if prev_curve != BEFORE {
                    prev_curve = BEFORE;
                    copy(2, 4, &mut world, 0);
                }
                path_add_before_position(p, &world, 0, &mut out, o);
                o += 3;
                continue;
            } else if p > path_length {
                if prev_curve != AFTER {
                    prev_curve = AFTER;
                    copy(vertices_length - 6, 4, &mut world, 0);
                }
                path_add_after_position(p - path_length, &world, 0, &mut out, o);
                o += 3;
                continue;
            }
            loop {
                if curve >= lengths.len() {
                    curve = lengths.len() - 1;
                    break;
                }
                let length = lengths[curve];
                if p > length {
                    curve += 1;
                    continue;
                }
                if curve == 0 {
                    p /= length;
                } else {
                    let prev = lengths[curve - 1];
                    p = (p - prev) / (length - prev);
                }
                break;
            }
            if curve as i64 != prev_curve {
                prev_curve = curve as i64;
                if closed && curve as i64 == curve_count {
                    copy(vertices_length - 4, 4, &mut world, 0);
                    copy(0, 4, &mut world, 4);
                } else {
                    copy(curve * 6 + 2, 8, &mut world, 0);
                }
            }
            path_add_curve_position(
                p, world[0], world[1], world[2], world[3], world[4], world[5], world[6], world[7],
                &mut out, o, tangents || (i > 0 && space == 0.0),
            );
            o += 3;
        }
        return out;
    }

    // constant speed
    let mut world: Vec<f32>;
    if closed {
        vertices_length += 2;
        world = vec![0.0; vertices_length];
        copy(2, vertices_length - 4, &mut world, 0);
        copy(0, 2, &mut world, vertices_length - 4);
        world[vertices_length - 2] = world[0];
        world[vertices_length - 1] = world[1];
    } else {
        curve_count -= 1;
        vertices_length -= 4;
        world = vec![0.0; vertices_length];
        copy(2, vertices_length, &mut world, 0);
    }
    if curve_count <= 0 {
        return out;
    }
    let cc = curve_count as usize;
    let mut curves = vec![0.0f32; cc];
    let mut path_length = 0.0f32;
    let mut x1 = world[0];
    let mut y1 = world[1];
    let (mut cx1, mut cy1, mut cx2, mut cy2, mut x2, mut y2);
    let (mut tmpx, mut tmpy, mut dddfx, mut dddfy, mut ddfx, mut ddfy, mut dfx, mut dfy);
    let mut w = 2usize;
    for i in 0..cc {
        cx1 = world[w];
        cy1 = world[w + 1];
        cx2 = world[w + 2];
        cy2 = world[w + 3];
        x2 = world[w + 4];
        y2 = world[w + 5];
        tmpx = (x1 - cx1 * 2.0 + cx2) * 0.1875;
        tmpy = (y1 - cy1 * 2.0 + cy2) * 0.1875;
        dddfx = ((cx1 - cx2) * 3.0 - x1 + x2) * 0.09375;
        dddfy = ((cy1 - cy2) * 3.0 - y1 + y2) * 0.09375;
        ddfx = tmpx * 2.0 + dddfx;
        ddfy = tmpy * 2.0 + dddfy;
        dfx = (cx1 - x1) * 0.75 + tmpx + dddfx * 0.16666667;
        dfy = (cy1 - y1) * 0.75 + tmpy + dddfy * 0.16666667;
        path_length += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx;
        dfy += ddfy;
        ddfx += dddfx;
        ddfy += dddfy;
        path_length += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx;
        dfy += ddfy;
        path_length += (dfx * dfx + dfy * dfy).sqrt();
        dfx += ddfx + dddfx;
        dfy += ddfy + dddfy;
        path_length += (dfx * dfx + dfy * dfy).sqrt();
        curves[i] = path_length;
        x1 = x2;
        y1 = y2;
        w += 6;
    }
    if percent_position {
        position *= path_length;
    } else if let Some(&l) = path.lengths.get(cc - 1) {
        position *= path_length / l;
    }
    if percent_spacing {
        for s in spaces.iter_mut().take(spaces_count).skip(1) {
            *s *= path_length;
        }
    }

    let mut segments = [0.0f32; 10];
    let mut curve_length = 0.0f32;
    let mut curve: usize = 0;
    let mut segment: usize = 0;
    let (mut cx1, mut cy1, mut cx2, mut cy2, mut x2, mut y2) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
    let mut x1 = 0.0f32;
    let mut y1 = 0.0f32;
    let mut o = 0usize;
    for i in 0..spaces_count {
        let space = spaces[i];
        position += space;
        let mut p = position;
        if closed {
            p %= path_length;
            if p < 0.0 {
                p += path_length;
            }
            curve = 0;
        } else if p < 0.0 {
            path_add_before_position(p, &world, 0, &mut out, o);
            o += 3;
            continue;
        } else if p > path_length {
            path_add_after_position(p - path_length, &world, vertices_length - 4, &mut out, o);
            o += 3;
            continue;
        }
        loop {
            if curve >= curves.len() {
                curve = curves.len() - 1;
                break;
            }
            let length = curves[curve];
            if p > length {
                curve += 1;
                continue;
            }
            if curve == 0 {
                p /= length;
            } else {
                let prev = curves[curve - 1];
                p = (p - prev) / (length - prev);
            }
            break;
        }
        if curve as i64 != prev_curve {
            prev_curve = curve as i64;
            let mut ii = curve * 6;
            x1 = world[ii];
            y1 = world[ii + 1];
            cx1 = world[ii + 2];
            cy1 = world[ii + 3];
            cx2 = world[ii + 4];
            cy2 = world[ii + 5];
            x2 = world[ii + 6];
            y2 = world[ii + 7];
            let tmpx = (x1 - cx1 * 2.0 + cx2) * 0.03;
            let tmpy = (y1 - cy1 * 2.0 + cy2) * 0.03;
            let dddfx = ((cx1 - cx2) * 3.0 - x1 + x2) * 0.006;
            let dddfy = ((cy1 - cy2) * 3.0 - y1 + y2) * 0.006;
            let mut ddfx = tmpx * 2.0 + dddfx;
            let mut ddfy = tmpy * 2.0 + dddfy;
            let mut dfx = (cx1 - x1) * 0.3 + tmpx + dddfx * 0.16666667;
            let mut dfy = (cy1 - y1) * 0.3 + tmpy + dddfy * 0.16666667;
            curve_length = (dfx * dfx + dfy * dfy).sqrt();
            segments[0] = curve_length;
            ii = 1;
            while ii < 8 {
                dfx += ddfx;
                dfy += ddfy;
                ddfx += dddfx;
                ddfy += dddfy;
                curve_length += (dfx * dfx + dfy * dfy).sqrt();
                segments[ii] = curve_length;
                ii += 1;
            }
            dfx += ddfx;
            dfy += ddfy;
            curve_length += (dfx * dfx + dfy * dfy).sqrt();
            segments[8] = curve_length;
            dfx += ddfx + dddfx;
            dfy += ddfy + dddfy;
            curve_length += (dfx * dfx + dfy * dfy).sqrt();
            segments[9] = curve_length;
            segment = 0;
        }
        p *= curve_length;
        loop {
            if segment >= 10 {
                segment = 9;
                break;
            }
            let length = segments[segment];
            if p > length {
                segment += 1;
                continue;
            }
            if segment == 0 {
                p /= length;
            } else {
                let prev = segments[segment - 1];
                p = segment as f32 + (p - prev) / (length - prev);
            }
            break;
        }
        path_add_curve_position(
            p * 0.1, x1, y1, cx1, cy1, cx2, cy2, x2, y2, &mut out, o,
            tangents || (i > 0 && space == 0.0),
        );
        o += 3;
    }
    out
}

/// Applies one path constraint to the (already updated) world matrices.
#[allow(clippy::too_many_arguments)]
fn apply_path_constraint(
    pc: &PathConstraintData,
    bones: &[BoneData],
    world_mats: &mut [WorldMatrix],
    path: &PathData,
    full_world: &[f32],
    target_bone: WorldMatrix,
    position: f32,
    spacing: f32,
    rotate_mix: f32,
    translate_mix: f32,
) {
    let translate = translate_mix > 0.0;
    let rotate = rotate_mix > 0.0;
    if !translate && !rotate {
        return;
    }
    const EPSILON: f32 = 0.00001;
    let percent_spacing = pc.spacing_mode == PathSpacingMode::Percent;
    let tangents = pc.rotate_mode == PathRotateMode::Tangent;
    let scale = pc.rotate_mode == PathRotateMode::ChainScale;
    let bone_count = pc.bones.len();
    let spaces_count = if tangents { bone_count } else { bone_count + 1 };
    let mut spaces = vec![0.0f32; spaces_count];
    let mut lengths = vec![0.0f32; if scale { bone_count } else { 0 }];

    if scale || !percent_spacing {
        let length_spacing = pc.spacing_mode == PathSpacingMode::Length;
        let n = spaces_count - 1;
        let mut i = 0usize;
        while i < n {
            let b = pc.bones[i];
            let setup_length = bones[b].length;
            let m = world_mats[b];
            if setup_length < EPSILON {
                if scale {
                    lengths[i] = 0.0;
                }
                i += 1;
                spaces[i] = 0.0;
            } else if percent_spacing {
                if scale {
                    let x = setup_length * m.wa;
                    let y = setup_length * m.wc;
                    lengths[i] = (x * x + y * y).sqrt();
                }
                i += 1;
                spaces[i] = spacing;
            } else {
                let x = setup_length * m.wa;
                let y = setup_length * m.wc;
                let l = (x * x + y * y).sqrt();
                if scale {
                    lengths[i] = l;
                }
                i += 1;
                spaces[i] = (if length_spacing { setup_length + spacing } else { spacing }) * l / setup_length;
            }
        }
    } else {
        for s in spaces.iter_mut().skip(1) {
            *s = spacing;
        }
    }

    let positions = path_compute_world_positions(
        path,
        full_world,
        position,
        &mut spaces,
        spaces_count,
        tangents,
        pc.position_mode == PathPositionMode::Percent,
        percent_spacing,
    );
    let mut bone_x = positions[0];
    let mut bone_y = positions[1];
    let mut offset_rotation = pc.offset_rotation;
    let tip;
    if offset_rotation == 0.0 {
        tip = pc.rotate_mode == PathRotateMode::Chain;
    } else {
        tip = false;
        let p = target_bone;
        offset_rotation *= if p.wa * p.wd - p.wb * p.wc > 0.0 {
            std::f32::consts::PI / 180.0
        } else {
            -std::f32::consts::PI / 180.0
        };
    }
    let pi = std::f32::consts::PI;
    let mut p = 3usize;
    for i in 0..bone_count {
        let b = pc.bones[i];
        {
            let m = &mut world_mats[b];
            m.wx += (bone_x - m.wx) * translate_mix;
            m.wy += (bone_y - m.wy) * translate_mix;
        }
        let x = positions[p];
        let y = positions[p + 1];
        let dx = x - bone_x;
        let dy = y - bone_y;
        if scale {
            let l = lengths[i];
            if l != 0.0 {
                let s = ((dx * dx + dy * dy).sqrt() / l - 1.0) * rotate_mix + 1.0;
                let m = &mut world_mats[b];
                m.wa *= s;
                m.wc *= s;
            }
        }
        bone_x = x;
        bone_y = y;
        if rotate {
            let m = world_mats[b];
            let (a, bb, c, d) = (m.wa, m.wb, m.wc, m.wd);
            let mut r;
            if tangents {
                r = positions[p - 1];
            } else if spaces[i + 1] == 0.0 {
                r = positions[p + 2];
            } else {
                r = dy.atan2(dx);
            }
            r -= c.atan2(a);
            if tip {
                let cos = r.cos();
                let sin = r.sin();
                let length = bones[b].length;
                bone_x += (length * (cos * a - sin * c) - dx) * rotate_mix;
                bone_y += (length * (sin * a + cos * c) - dy) * rotate_mix;
            } else {
                r += offset_rotation;
            }
            if r > pi {
                r -= pi * 2.0;
            } else if r < -pi {
                r += pi * 2.0;
            }
            r *= rotate_mix;
            let cos = r.cos();
            let sin = r.sin();
            let mm = &mut world_mats[b];
            mm.wa = cos * a - sin * c;
            mm.wb = cos * bb - sin * d;
            mm.wc = sin * a + cos * c;
            mm.wd = sin * bb + cos * d;
        }
        p += 3;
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

fn interpolate_shear(keyframes: &[ShearKeyframe], time: f32) -> (f32, f32) {
    if keyframes.is_empty() {
        return (0.0, 0.0);
    }
    if keyframes.len() == 1 || time <= keyframes[0].time {
        return (keyframes[0].x, keyframes[0].y);
    }
    let last = keyframes.last().unwrap();
    if time >= last.time {
        return (last.x, last.y);
    }
    for i in 0..keyframes.len() - 1 {
        let k0 = &keyframes[i];
        let k1 = &keyframes[i + 1];
        if time >= k0.time && time < k1.time {
            let frac = curve_percent(k0.curve, (time - k0.time) / (k1.time - k0.time));
            return (k0.x + (k1.x - k0.x) * frac, k0.y + (k1.y - k0.y) * frac);
        }
    }
    (last.x, last.y)
}

fn interpolate_color(keyframes: &[SlotColorKeyframe], time: f32) -> [f32; 4] {
    if keyframes.is_empty() {
        return [1.0, 1.0, 1.0, 1.0];
    }
    let first = &keyframes[0];
    let last = keyframes.last().unwrap();
    if keyframes.len() == 1 || time <= first.time {
        return [first.r, first.g, first.b, first.a];
    }
    if time >= last.time {
        return [last.r, last.g, last.b, last.a];
    }
    for i in 0..keyframes.len() - 1 {
        let k0 = &keyframes[i];
        let k1 = &keyframes[i + 1];
        if time >= k0.time && time < k1.time {
            let f = curve_percent(k0.curve, (time - k0.time) / (k1.time - k0.time));
            return [
                k0.r + (k1.r - k0.r) * f,
                k0.g + (k1.g - k0.g) * f,
                k0.b + (k1.b - k0.b) * f,
                k0.a + (k1.a - k0.a) * f,
            ];
        }
    }
    [1.0, 1.0, 1.0, 1.0]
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
