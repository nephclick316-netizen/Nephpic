//! The Gradient Editor, for Gradient Map layers (and any gradient a panel hands it):
//! - presets: a searchable swatch grid in folders, with custom presets you can save, rename and delete,
//!   and Import/Export of gradient sets (JSON);
//! - Solid gradients: colour stops under the bar and opacity stops over it, a midpoint diamond per colour segment,
//!   click to add, drag to move, drag off the bar (or Delete) to remove, Alt-drag to duplicate; each stop's colour,
//!   opacity and location in the Stops box, with Foreground / Background shortcuts;
//! - Noise gradients: Roughness, colour model (RGB / HSB), per-channel ranges, Restrict Colours, Add Transparency
//!   and Randomize;
//! - Method (Perceptual, Linear, Classic, Smooth, Stripes), Smoothness, Reverse and Dither;
//! - Preview: edits apply live to the target Gradient Map layer, and Cancel restores it.

use std::path::PathBuf;

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::NephpicApp;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientColorStop {
    pub pos: f32, // 0.0..=1.0
    pub rgb: [u8; 3],
    pub opacity: f32, // 0.0..=1.0 (kept for old presets; opacity stops are separate)
}

/// An opacity stop over the bar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpacityStop {
    pub pos: f32,
    pub opacity: f32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientPresetItem {
    pub category: String,
    pub name: String,
    pub stops: Vec<GradientColorStop>,
    #[serde(default)]
    pub opacity_stops: Vec<OpacityStop>,
    #[serde(default)]
    pub midpoints: Vec<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GradientType {
    #[default]
    Solid,
    Noise,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum GradientMethod {
    #[default]
    Smooth,
    Perceptual,
    Linear,
    Classic,
    Stripes,
}

impl GradientMethod {
    pub const ALL: [Self; 5] = [Self::Perceptual, Self::Linear, Self::Classic, Self::Smooth, Self::Stripes];
    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "Smooth",
            Self::Perceptual => "Perceptual",
            Self::Linear => "Linear",
            Self::Classic => "Classic",
            Self::Stripes => "Stripes",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum NoiseModel {
    #[default]
    Rgb,
    Hsb,
}

/// Which stop the Stops box edits.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopSel {
    Color(usize),
    Opacity(usize),
    Midpoint(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct GradientEditorState {
    pub open: bool,
    pub name: String,
    pub kind: GradientType,
    pub smoothness: f32,
    pub method: GradientMethod,
    pub dither: bool,
    pub reverse: bool,
    pub stops: Vec<GradientColorStop>,
    pub opacity_stops: Vec<OpacityStop>,
    /// One per colour segment (sorted stops), 0.05..=0.95.
    pub midpoints: Vec<f32>,
    pub selected_stop: usize,
    pub sel: StopSel,
    pub target_layer: Option<u64>,
    pub custom_presets: Vec<GradientPresetItem>,
    pub custom_loaded: bool,
    pub status: String,
    pub search: String,
    pub preview: bool,
    /// The target's params when the editor opened, restored by Cancel after a live preview.
    original: Option<Value>,
    previewed: bool,
    last_sent: Option<Value>,
    // Noise
    pub roughness: f32,
    pub noise_model: NoiseModel,
    pub noise_min: [f32; 3],
    pub noise_max: [f32; 3],
    pub restrict_colors: bool,
    pub add_transparency: bool,
    pub seed: u64,
    pub renaming: Option<(usize, String)>,
}

impl Default for GradientEditorState {
    fn default() -> Self {
        Self {
            open: false,
            name: "Black, White".to_string(),
            kind: GradientType::Solid,
            smoothness: 100.0,
            method: GradientMethod::Perceptual,
            dither: false,
            reverse: false,
            stops: vec![
                GradientColorStop { pos: 0.0, rgb: [0, 0, 0], opacity: 1.0 },
                GradientColorStop { pos: 1.0, rgb: [255, 255, 255], opacity: 1.0 },
            ],
            opacity_stops: default_opacity(),
            midpoints: vec![0.5],
            selected_stop: 0,
            sel: StopSel::Color(0),
            target_layer: None,
            custom_presets: Vec::new(),
            custom_loaded: false,
            status: String::new(),
            search: String::new(),
            preview: true,
            original: None,
            previewed: false,
            last_sent: None,
            roughness: 50.0,
            noise_model: NoiseModel::Rgb,
            noise_min: [0.0; 3],
            noise_max: [100.0; 3],
            restrict_colors: true,
            add_transparency: false,
            seed: 1,
            renaming: None,
        }
    }
}

fn default_opacity() -> Vec<OpacityStop> {
    vec![OpacityStop { pos: 0.0, opacity: 1.0 }, OpacityStop { pos: 1.0, opacity: 1.0 }]
}

fn custom_presets_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config").join("nephpic").join("gradients.json"))
}

fn load_custom_presets() -> Vec<GradientPresetItem> {
    let Some(p) = custom_presets_path() else { return Vec::new() };
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_custom_presets(list: &[GradientPresetItem]) -> Result<(), String> {
    let p = custom_presets_path().ok_or_else(|| "No config dir".to_string())?;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let json = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(p, json).map_err(|e| e.to_string())
}

/// A folder of built-in presets: its name and its (name, stops) gradients.
type PresetFolder = (&'static str, Vec<(&'static str, Vec<(f32, [u8; 3])>)>);

fn builtin_presets() -> Vec<PresetFolder> {
    vec![
        ("Basics", vec![
            ("White to Black", vec![(0.0, [255, 255, 255]), (1.0, [0, 0, 0])]),
            ("Black to White", vec![(0.0, [0, 0, 0]), (1.0, [255, 255, 255])]),
            ("Vermilion to Deep Navy", vec![(0.0, [232, 77, 36]), (1.0, [26, 35, 78])]),
        ]),
        ("Blues", vec![
            ("Ocean Deep", vec![(0.0, [10, 28, 72]), (0.5, [28, 108, 188]), (1.0, [144, 224, 239])]),
            ("Arctic Sky", vec![(0.0, [34, 87, 168]), (1.0, [202, 235, 255])]),
        ]),
        ("Purples", vec![
            ("Royal Violet", vec![(0.0, [38, 12, 74]), (0.5, [124, 58, 237]), (1.0, [232, 180, 255])]),
            ("Ultraviolet", vec![(0.0, [88, 28, 135]), (1.0, [236, 72, 153])]),
        ]),
        ("Pinks", vec![
            ("Rose Quartz", vec![(0.0, [157, 23, 77]), (0.5, [244, 114, 182]), (1.0, [253, 242, 248])]),
            ("Flamingo", vec![(0.0, [255, 94, 126]), (1.0, [255, 195, 160])]),
        ]),
        ("Reds", vec![
            ("Crimson Ember", vec![(0.0, [69, 10, 10]), (0.5, [220, 38, 38]), (1.0, [254, 202, 202])]),
            ("Ruby", vec![(0.0, [127, 29, 29]), (1.0, [239, 68, 68])]),
        ]),
        ("Oranges", vec![
            ("Sunset Flame", vec![(0.0, [154, 52, 18]), (0.5, [249, 115, 22]), (1.0, [254, 240, 138])]),
            ("Amber Gold", vec![(0.0, [180, 83, 9]), (1.0, [253, 224, 71])]),
        ]),
        ("Greens", vec![
            ("Emerald Forest", vec![(0.0, [6, 78, 59]), (0.5, [16, 185, 129]), (1.0, [167, 243, 208])]),
            ("Mint Fresh", vec![(0.0, [20, 184, 166]), (1.0, [204, 251, 241])]),
        ]),
        ("Grays", vec![
            ("Platinum", vec![(0.0, [24, 24, 27]), (0.5, [113, 113, 122]), (1.0, [244, 244, 245])]),
            ("Charcoal Mist", vec![(0.0, [39, 39, 42]), (1.0, [212, 212, 216])]),
        ]),
        ("Cloud", vec![
            ("Morning Cloud", vec![(0.0, [148, 163, 184]), (0.5, [226, 232, 240]), (1.0, [255, 255, 255])]),
        ]),
        ("Iridescent", vec![
            ("Prism Aura", vec![(0.0, [99, 102, 241]), (0.33, [236, 72, 153]), (0.66, [245, 158, 11]), (1.0, [16, 185, 129])]),
        ]),
        ("Pastels", vec![
            ("Cotton Candy", vec![(0.0, [196, 181, 253]), (0.5, [251, 207, 232]), (1.0, [254, 243, 199])]),
        ]),
        ("Neutrals", vec![
            ("Warm Sand", vec![(0.0, [68, 64, 60]), (0.5, [168, 162, 158]), (1.0, [245, 245, 244])]),
        ]),
    ]
}


fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let v = u32::from_str_radix(s, 16).ok()?;
    Some([(v >> 16) as u8, (v >> 8) as u8, v as u8])
}

/// The colour stops sorted by location, with the midpoints re-fitted to the segment count.
fn normalize(st: &mut GradientEditorState) {
    st.stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let segs = st.stops.len().saturating_sub(1);
    st.midpoints.resize(segs, 0.5);
    for m in &mut st.midpoints {
        *m = m.clamp(0.05, 0.95);
    }
    st.opacity_stops.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    if st.opacity_stops.is_empty() {
        st.opacity_stops = default_opacity();
    }
}

/// The colour stops the gradient renders: the solid stops, or the generated noise stops.
fn render_stops(st: &GradientEditorState) -> Vec<GradientColorStop> {
    match st.kind {
        GradientType::Solid => {
            let mut s = st.stops.clone();
            s.sort_by(|a, b| a.pos.total_cmp(&b.pos));
            s
        }
        GradientType::Noise => noise_stops(st),
    }
}

/// A small deterministic PRNG for Noise gradients (so Randomize changes them and nothing else does).
fn next_rand(state: &mut u64) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    ((*state >> 40) as f32) / ((1u64 << 24) as f32)
}

fn hsb_to_rgb(h: f32, s: f32, v: f32) -> [u8; 3] {
    let h = (h.rem_euclid(1.0)) * 6.0;
    let i = h.floor() as i32;
    let f = h - i as f32;
    let (p, q, t) = (v * (1.0 - s), v * (1.0 - s * f), v * (1.0 - s * (1.0 - f)));
    let (r, g, b) = match i {
        0 => (v, t, p),
        1 => (q, v, p),
        2 => (p, v, t),
        3 => (p, q, v),
        4 => (t, p, v),
        _ => (v, p, q),
    };
    [(r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8]
}

/// A Noise gradient as colour stops: a random walk per channel within each channel's range, its step size
/// set by Roughness.
fn noise_stops(st: &GradientEditorState) -> Vec<GradientColorStop> {
    let mut rng = st.seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1;
    let rough = (st.roughness / 100.0).clamp(0.0, 1.0);
    let count = (6.0 + rough * 58.0) as usize;
    let mut ch = [next_rand(&mut rng), next_rand(&mut rng), next_rand(&mut rng)];
    (0..count)
        .map(|i| {
            for (c, v) in ch.iter_mut().enumerate() {
                let step = (next_rand(&mut rng) - 0.5) * (0.08 + rough * 1.4);
                let (lo, hi) = (st.noise_min[c] / 100.0, st.noise_max[c] / 100.0);
                *v = (*v + step).clamp(lo.min(hi), hi.max(lo));
            }
            let mut rgb = match st.noise_model {
                NoiseModel::Rgb => [(ch[0] * 255.0) as u8, (ch[1] * 255.0) as u8, (ch[2] * 255.0) as u8],
                NoiseModel::Hsb => hsb_to_rgb(ch[0], ch[1], ch[2]),
            };
            if st.restrict_colors {
                // Keep away from oversaturated extremes, as the reference's Restrict Colours does.
                let l = rgb[0] as f32 * 0.3 + rgb[1] as f32 * 0.59 + rgb[2] as f32 * 0.11;
                for c in &mut rgb {
                    *c = (l + (*c as f32 - l) * 0.8).clamp(0.0, 255.0) as u8;
                }
            }
            let opacity = if st.add_transparency { 0.25 + 0.75 * next_rand(&mut rng) } else { 1.0 };
            GradientColorStop { pos: i as f32 / (count - 1) as f32, rgb, opacity }
        })
        .collect()
}

/// Sample the gradient at `t` in `[0.0, 1.0]` (colour stops only, linear between them).
pub fn sample_gradient(stops: &[GradientColorStop], t: f32, reverse: bool) -> Color32 {
    sample_full(stops, &[], &[], t, reverse)
}

/// Sample colour (with midpoints) and opacity (from opacity stops, else the colour stops' own opacity) at `t`.
fn sample_full(stops: &[GradientColorStop], mids: &[f32], opac: &[OpacityStop], t: f32, reverse: bool) -> Color32 {
    if stops.is_empty() {
        return Color32::BLACK;
    }
    let t = if reverse { 1.0 - t } else { t }.clamp(0.0, 1.0);
    let mut sorted: Vec<&GradientColorStop> = stops.iter().collect();
    sorted.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let mut rgb = [sorted[0].rgb[0] as f32, sorted[0].rgb[1] as f32, sorted[0].rgb[2] as f32];
    let mut own_a = sorted[0].opacity;
    if t > sorted[sorted.len() - 1].pos {
        let l = sorted[sorted.len() - 1];
        rgb = [l.rgb[0] as f32, l.rgb[1] as f32, l.rgb[2] as f32];
        own_a = l.opacity;
    } else {
        for (i, win) in sorted.windows(2).enumerate() {
            let (a, b) = (win[0], win[1]);
            if t >= a.pos && t <= b.pos {
                let span = (b.pos - a.pos).max(1e-5);
                let mut k = ((t - a.pos) / span).clamp(0.0, 1.0);
                // The midpoint moves where the halfway colour falls: a gamma on the segment.
                let m = mids.get(i).copied().unwrap_or(0.5).clamp(0.05, 0.95);
                k = k.powf((0.5f32).ln() / m.ln());
                for c in 0..3 {
                    rgb[c] = a.rgb[c] as f32 + (b.rgb[c] as f32 - a.rgb[c] as f32) * k;
                }
                own_a = a.opacity + (b.opacity - a.opacity) * k;
                break;
            }
        }
    }
    let alpha = if opac.is_empty() {
        own_a
    } else {
        let mut o: Vec<&OpacityStop> = opac.iter().collect();
        o.sort_by(|a, b| a.pos.total_cmp(&b.pos));
        if t <= o[0].pos {
            o[0].opacity
        } else if t >= o[o.len() - 1].pos {
            o[o.len() - 1].opacity
        } else {
            o.windows(2)
                .find(|w| t >= w[0].pos && t <= w[1].pos)
                .map(|w| w[0].opacity + (w[1].opacity - w[0].opacity) * ((t - w[0].pos) / (w[1].pos - w[0].pos).max(1e-5)))
                .unwrap_or(1.0)
        }
    };
    Color32::from_rgba_unmultiplied(rgb[0].round() as u8, rgb[1].round() as u8, rgb[2].round() as u8, (alpha.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn paint_checker(painter: &egui::Painter, rect: Rect) {
    let cell = 6.0;
    painter.rect_filled(rect, CornerRadius::ZERO, Color32::from_gray(250));
    let cols = (rect.width() / cell).ceil() as i32;
    let rows = (rect.height() / cell).ceil() as i32;
    for y in 0..rows {
        for x in 0..cols {
            if (x + y) % 2 == 0 {
                let r = Rect::from_min_size(rect.min + Vec2::new(x as f32 * cell, y as f32 * cell), Vec2::splat(cell)).intersect(rect);
                painter.rect_filled(r, CornerRadius::ZERO, Color32::from_gray(214));
            }
        }
    }
}

pub fn paint_gradient_bar(painter: &egui::Painter, rect: Rect, stops: &[GradientColorStop], reverse: bool) {
    paint_bar(painter, rect, stops, &[], &[], reverse, false);
}

fn paint_bar(painter: &egui::Painter, rect: Rect, stops: &[GradientColorStop], mids: &[f32], opac: &[OpacityStop], reverse: bool, checker: bool) {
    if checker {
        paint_checker(painter, rect);
    }
    let steps = (rect.width() / 2.0).clamp(24.0, 320.0) as usize;
    let sw = rect.width() / steps as f32;
    for i in 0..steps {
        let t = (i as f32 + 0.5) / steps as f32;
        let mut col = sample_full(stops, mids, opac, t, reverse);
        if !checker {
            col = Color32::from_rgb(col.r(), col.g(), col.b());
        }
        let x0 = rect.left() + i as f32 * sw;
        let seg = Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new((x0 + sw + 0.6).min(rect.right()), rect.bottom()));
        painter.rect_filled(seg, CornerRadius::ZERO, col);
    }
}

fn preset_from(name: &str, raw: &[(f32, [u8; 3])]) -> GradientPresetItem {
    GradientPresetItem {
        category: String::new(),
        name: name.to_string(),
        stops: raw.iter().map(|(p, rgb)| GradientColorStop { pos: *p, rgb: *rgb, opacity: 1.0 }).collect(),
        opacity_stops: Vec::new(),
        midpoints: Vec::new(),
    }
}

fn load_preset(st: &mut GradientEditorState, item: &GradientPresetItem) {
    st.name = item.name.clone();
    st.kind = GradientType::Solid;
    st.stops = item.stops.clone();
    st.opacity_stops = if item.opacity_stops.is_empty() { default_opacity() } else { item.opacity_stops.clone() };
    st.midpoints = item.midpoints.clone();
    st.sel = StopSel::Color(0);
    normalize(st);
}

/// The Gradient Map params of the editor's gradient.
fn params(st: &GradientEditorState) -> Value {
    let stops = render_stops(st);
    let stops_json: Vec<Value> = stops.iter().map(|s| json!([s.pos, hex(s.rgb)])).collect();
    let segs = stops.len().saturating_sub(1);
    let mids: Vec<f32> = if st.kind == GradientType::Solid {
        (0..segs).map(|i| st.midpoints.get(i).copied().unwrap_or(0.5).clamp(0.05, 0.95)).collect()
    } else {
        vec![0.5; segs]
    };
    // Stripes draws hard steps: each stop's colour holds until the next.
    let (stops_json, mids) = if st.method == GradientMethod::Stripes && stops.len() > 1 {
        let mut out = Vec::new();
        for w in stops.windows(2) {
            out.push(json!([w[0].pos, hex(w[0].rgb)]));
            out.push(json!([(w[1].pos - 0.0005).max(w[0].pos), hex(w[0].rgb)]));
        }
        let last = &stops[stops.len() - 1];
        out.push(json!([last.pos, hex(last.rgb)]));
        let n = out.len().saturating_sub(1);
        (out, vec![0.5; n])
    } else {
        (stops_json, mids)
    };
    let method = match st.method {
        GradientMethod::Stripes => "classic",
        m => match m {
            GradientMethod::Smooth => "smooth",
            GradientMethod::Perceptual => "perceptual",
            GradientMethod::Linear => "linear",
            _ => "classic",
        },
    };
    json!({
        "source": {
            "stops": stops_json,
            "midpoints": mids,
            "smoothness": (st.smoothness / 100.0).clamp(0.0, 1.0),
            "method": method,
        },
        "reverse": st.reverse,
        "dither": st.dither,
    })
}

/// Whether `layer` is a Gradient Map adjustment layer of the active document.
fn is_gradient_map(app: &NephpicApp, layer: u64) -> bool {
    app.session.active().and_then(|s| s.doc.layer(nephpic_doc::LayerId(layer))).is_some_and(|l| {
        matches!(&l.content, nephpic_doc::LayerContent::Adjustment(nephpic_doc::adjust::Adjustment::GradientMap { .. }))
    })
}

/// The editor's state read from a Gradient Map layer.
/// A Gradient Map layer read for the editor: stops, midpoints, smoothness %, method, reverse, dither, and its params.
type LayerGradient = (Vec<GradientColorStop>, Vec<f32>, f32, GradientMethod, bool, bool, Value);

fn read_layer(app: &NephpicApp, layer: u64) -> Option<LayerGradient> {
    let st = app.session.active()?;
    let l = st.doc.layer(nephpic_doc::LayerId(layer))?;
    let nephpic_doc::LayerContent::Adjustment(nephpic_doc::adjust::Adjustment::GradientMap { stops, reverse, dither, source }) = &l.content else {
        return None;
    };
    let to8 = |c: [f32; 3]| [(c[0].clamp(0.0, 1.0) * 255.0).round() as u8, (c[1].clamp(0.0, 1.0) * 255.0).round() as u8, (c[2].clamp(0.0, 1.0) * 255.0).round() as u8];
    let (cs, mids, smooth, method) = match source {
        Some(src) => (
            src.stops.iter().map(|(p, c)| GradientColorStop { pos: *p, rgb: to8(*c), opacity: 1.0 }).collect(),
            src.midpoints.clone(),
            src.smoothness * 100.0,
            match src.method.as_str() {
                "smooth" => GradientMethod::Smooth,
                "linear" => GradientMethod::Linear,
                "classic" => GradientMethod::Classic,
                _ => GradientMethod::Perceptual,
            },
        ),
        None => (stops.iter().map(|(p, c)| GradientColorStop { pos: *p, rgb: to8(*c), opacity: 1.0 }).collect(), Vec::new(), 100.0, GradientMethod::Classic),
    };
    let original = match source {
        Some(src) => json!({
            "source": { "stops": src.stops.iter().map(|(p, c)| json!([p, hex(to8(*c))])).collect::<Vec<_>>(), "midpoints": src.midpoints, "smoothness": src.smoothness, "method": src.method },
            "reverse": reverse, "dither": dither,
        }),
        None => json!({ "source": null, "stops": stops.iter().map(|(p, c)| json!([p, hex(to8(*c))])).collect::<Vec<_>>(), "reverse": reverse, "dither": dither }),
    };
    Some((cs, mids, smooth, method, *reverse, *dither, original))
}

/// Open the Gradient Editor targeting the active Gradient Map layer (or creating one on OK).
pub fn open(app: &mut NephpicApp, layer_id: Option<u64>) {
    let target = layer_id.or_else(|| app.session.active().and_then(|s| s.active_layer()).map(|l| l.0)).filter(|&l| is_gradient_map(app, l));
    let loaded = target.and_then(|l| read_layer(app, l));
    let st = &mut app.ui.gradient_editor;
    if !st.custom_loaded {
        st.custom_presets = load_custom_presets();
        st.custom_loaded = true;
    }
    st.target_layer = target;
    st.previewed = false;
    st.last_sent = None;
    st.original = None;
    if let Some((cs, mids, smooth, method, reverse, dither, original)) = loaded {
        st.kind = GradientType::Solid;
        st.stops = cs;
        st.midpoints = mids;
        st.smoothness = smooth;
        st.method = method;
        st.reverse = reverse;
        st.dither = dither;
        st.opacity_stops = default_opacity();
        st.original = Some(original);
        st.name = "Custom".to_string();
    }
    normalize(st);
    st.sel = StopSel::Color(0);
    st.status.clear();
    st.open = true;
}

/// Writes the gradient to the target layer (or a new Gradient Map layer). `coalesce` merges live-preview
/// steps into one history step.
fn send(app: &mut NephpicApp, coalesce: bool) -> Result<(), String> {
    let p = params(&app.ui.gradient_editor);
    match app.ui.gradient_editor.target_layer {
        Some(layer) if is_gradient_map(app, layer) => {
            let mut q = p.clone();
            q["layer"] = json!(layer);
            if coalesce {
                q["coalesce"] = json!(format!("gradient-editor-{layer}"));
            }
            app.run("layer.setAdjustment", q)?;
        }
        _ => {
            app.run("layer.newAdjustmentLayer.gradientMap", p.clone())?;
            let id = app.session.active().and_then(|s| s.active_layer()).map(|l| l.0);
            app.ui.gradient_editor.target_layer = id.filter(|&l| is_gradient_map(app, l));
        }
    }
    app.ui.gradient_editor.last_sent = Some(p);
    Ok(())
}

#[cfg(target_os = "macos")]
fn choose_path(save: bool, default_name: &str) -> Option<PathBuf> {
    let script = if save {
        format!("POSIX path of (choose file name with prompt \"Export Gradients\" default name \"{default_name}\")")
    } else {
        "POSIX path of (choose file with prompt \"Import Gradients\")".to_string()
    };
    let out = std::process::Command::new("osascript").args(["-e", &script]).output().ok()?;
    let p = String::from_utf8_lossy(&out.stdout).trim().to_string();
    (out.status.success() && !p.is_empty()).then(|| PathBuf::from(p))
}

#[cfg(not(target_os = "macos"))]
fn choose_path(save: bool, default_name: &str) -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    let p = PathBuf::from(home).join(default_name);
    (save || p.exists()).then_some(p)
}

/// Show the Gradient Editor.
pub fn show_window(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.gradient_editor.open {
        return;
    }
    if !app.ui.gradient_editor.custom_loaded {
        app.ui.gradient_editor.custom_presets = load_custom_presets();
        app.ui.gradient_editor.custom_loaded = true;
    }

    let t = crate::theme::Tokens::get(ctx);
    let screen = ctx.content_rect().size();
    let mut open = app.ui.gradient_editor.open;
    let mut apply_ok = false;
    let mut cancel = false;
    let fg = app.session.tools.foreground;
    let bg = app.session.tools.background;
    let to8 = |c: [f32; 4]| [(c[0].clamp(0.0, 1.0) * 255.0) as u8, (c[1].clamp(0.0, 1.0) * 255.0) as u8, (c[2].clamp(0.0, 1.0) * 255.0) as u8];
    let (fg8, bg8) = (to8(fg), to8(bg));
    let mut do_import = false;
    let mut do_export = false;

    egui::Window::new("Gradient Editor")
        .id(egui::Id::unique("nephclick_gradient_editor_modal"))
        .open(&mut open)
        .movable(true)
        .resizable(true)
        // A dialog-sized editor, like the reference application's, that keeps the size the user gives it.
        .default_size(Vec2::new(560.0_f32.min(screen.x - 40.0), 640.0_f32.min(screen.y - 60.0)))
        .min_size(Vec2::new(440.0, 420.0))
        .max_size(Vec2::new((screen.x - 32.0).max(440.0), (screen.y - 48.0).max(460.0)))
        .frame(egui::Frame::NONE.fill(t.card).stroke(Stroke::new(1.0, t.card_border)).corner_radius(CornerRadius::same(14)).inner_margin(egui::Margin::same(14)))
        .show(ctx, |ui| crate::input_shield::fixed_body(ui, |ui| egui::ScrollArea::vertical().id_salt("gradient_editor_body").auto_shrink([false, false]).show(ui, |ui| {
            let st = &mut app.ui.gradient_editor;
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);

            // ── Presets (left) + actions (right) ──────────────────────────────────────────────────
            ui.horizontal_top(|ui| {
                let list_w = (ui.available_width() - 120.0).max(260.0);
                egui::Frame::NONE.fill(t.field).stroke(Stroke::new(1.0, t.card_border)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    ui.set_width(list_w);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Presets").size(12.0).strong().color(t.text));
                        crate::input_shield::text_field(ui, egui::TextEdit::singleline(&mut st.search).hint_text("Search").desired_width(ui.available_width()));
                    });
                    let q = st.search.to_lowercase();
                    egui::ScrollArea::vertical().id_salt("gradient_presets_grid").max_height(200.0).auto_shrink([false, true]).show(ui, |ui| {
                        let mut pick: Option<GradientPresetItem> = None;
                        let swatch = Vec2::new(42.0, 26.0);
                        let mut groups: Vec<(String, Vec<GradientPresetItem>, bool)> = builtin_presets()
                            .into_iter()
                            .map(|(cat, items)| (cat.to_string(), items.iter().map(|(n, raw)| preset_from(n, raw)).collect(), false))
                            .collect();
                        groups.push(("Custom".to_string(), st.custom_presets.clone(), true));
                        let mut delete: Option<usize> = None;
                        let mut rename: Option<usize> = None;
                        for (cat, items, custom) in groups {
                            let shown: Vec<(usize, GradientPresetItem)> =
                                items.into_iter().enumerate().filter(|(_, it)| q.is_empty() || it.name.to_lowercase().contains(&q) || cat.to_lowercase().contains(&q)).collect();
                            if shown.is_empty() {
                                continue;
                            }
                            egui::CollapsingHeader::new(RichText::new(&cat).size(11.5).color(if custom { t.accent_text } else { t.text }))
                                .id_salt(("grad_cat", &cat))
                                .default_open(cat == "Basics" || custom || !q.is_empty())
                                .show(ui, |ui| {
                                    ui.horizontal_wrapped(|ui| {
                                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                                        for (idx, item) in shown {
                                            let (r, resp) = ui.allocate_exact_size(swatch, Sense::click());
                                            paint_bar(ui.painter(), r, &item.stops, &item.midpoints, &item.opacity_stops, false, true);
                                            let hot = resp.hovered() || st.name == item.name;
                                            ui.painter().rect_stroke(r, CornerRadius::same(4), Stroke::new(if hot { 2.0 } else { 1.0 }, if hot { t.accent } else { t.card_border }), StrokeKind::Inside);
                                            let resp = resp.on_hover_text(&item.name);
                                            if resp.clicked() {
                                                pick = Some(item.clone());
                                            }
                                            if custom {
                                                resp.context_menu(|ui| {
                                                    if ui.button("Rename…").clicked() {
                                                        rename = Some(idx);
                                                        ui.close();
                                                    }
                                                    if ui.button("Delete").clicked() {
                                                        delete = Some(idx);
                                                        ui.close();
                                                    }
                                                });
                                            }
                                        }
                                    });
                                });
                        }
                        if let Some(item) = pick {
                            load_preset(st, &item);
                        }
                        if let Some(i) = delete {
                            st.custom_presets.remove(i);
                            let _ = save_custom_presets(&st.custom_presets);
                        }
                        if let Some(i) = rename {
                            st.renaming = Some((i, st.custom_presets[i].name.clone()));
                        }
                    });
                    if let Some((i, mut name)) = st.renaming.take() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Rename:").size(11.5));
                            let r = crate::input_shield::text_field(ui, egui::TextEdit::singleline(&mut name).desired_width(140.0));
                            let done = ui.button("OK").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                            if done {
                                if let Some(p) = st.custom_presets.get_mut(i) {
                                    p.name = name.clone();
                                }
                                let _ = save_custom_presets(&st.custom_presets);
                            } else if !ui.button("Cancel").clicked() {
                                st.renaming = Some((i, name));
                            }
                        });
                    }
                });

                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let btn = |label: &str, primary: bool| {
                        egui::Button::new(RichText::new(label).size(12.0).color(if primary { t.primary_text } else { t.text }))
                            .fill(if primary { t.primary_bg } else { t.field })
                            .stroke(Stroke::new(1.0, if primary { t.primary_bg } else { t.card_border }))
                            .corner_radius(CornerRadius::same(10))
                            .min_size(Vec2::new(100.0, 28.0))
                    };
                    if ui.add(btn("OK", true)).clicked() {
                        apply_ok = true;
                    }
                    if ui.add(btn("Cancel", false)).clicked() {
                        cancel = true;
                    }
                    ui.checkbox(&mut st.preview, "Preview");
                    ui.add_space(4.0);
                    if ui.add(btn("Import…", false)).on_hover_text("Load gradients from a .json gradient set").clicked() {
                        do_import = true;
                    }
                    if ui.add(btn("Export…", false)).on_hover_text("Save your custom gradients as a .json set").clicked() {
                        do_export = true;
                    }
                });
            });

            // ── Name + New ─────────────────────────────────────────────────────────────────────────
            ui.horizontal(|ui| {
                ui.label(RichText::new("Name:").size(12.0).color(t.text_dim));
                crate::input_shield::text_field(ui, egui::TextEdit::singleline(&mut st.name).desired_width((ui.available_width() - 70.0).max(120.0)));
                if ui.button("New").on_hover_text("Save this gradient as a custom preset").clicked() {
                    st.custom_presets.push(GradientPresetItem {
                        category: "Custom".to_string(),
                        name: if st.name.trim().is_empty() { "Custom Gradient".to_string() } else { st.name.clone() },
                        stops: render_stops(st),
                        opacity_stops: st.opacity_stops.clone(),
                        midpoints: if st.kind == GradientType::Solid { st.midpoints.clone() } else { Vec::new() },
                    });
                    st.status = match save_custom_presets(&st.custom_presets) {
                        Ok(()) => "Saved to Custom presets.".to_string(),
                        Err(e) => format!("Couldn't save the preset: {e}"),
                    };
                }
            });

            // ── Type, Smoothness/Roughness, Method, Reverse, Dither ────────────────────────────────
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Gradient Type:").size(12.0).color(t.text_dim));
                ui.selectable_value(&mut st.kind, GradientType::Solid, "Solid");
                ui.selectable_value(&mut st.kind, GradientType::Noise, "Noise");
                if st.kind == GradientType::Solid {
                    ui.label(RichText::new("Smoothness:").size(12.0).color(t.text_dim));
                    ui.add(egui::DragValue::new(&mut st.smoothness).range(0.0..=100.0).suffix("%"));
                } else {
                    ui.label(RichText::new("Roughness:").size(12.0).color(t.text_dim));
                    ui.add(egui::DragValue::new(&mut st.roughness).range(0.0..=100.0).suffix("%"));
                }
                ui.label(RichText::new("Method:").size(12.0).color(t.text_dim));
                for m in GradientMethod::ALL {
                    ui.selectable_value(&mut st.method, m, m.label());
                }
                ui.checkbox(&mut st.reverse, "Reverse");
                ui.checkbox(&mut st.dither, "Dither");
            });

            let bar_w = ui.available_width().max(320.0);
            match st.kind {
                GradientType::Solid => solid_editor(ui, st, &t, bar_w, fg8, bg8),
                GradientType::Noise => noise_editor(ui, st, &t, bar_w),
            }

            if !st.status.is_empty() {
                ui.label(RichText::new(&st.status).size(11.5).color(t.text_dim));
            }
        })));

    if do_import
        && let Some(path) = choose_path(false, "gradients.json")
    {
        {
            let st = &mut app.ui.gradient_editor;
            st.status = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str::<Vec<GradientPresetItem>>(&s).map_err(|e| e.to_string())) {
                Ok(list) => {
                    let n = list.len();
                    st.custom_presets.extend(list);
                    let _ = save_custom_presets(&st.custom_presets);
                    format!("Imported {n} gradient(s).")
                }
                Err(e) => format!("Couldn't import: {e}"),
            };
        }
    }
    if do_export && let Some(path) = choose_path(true, "gradients.json") {
        let st = &mut app.ui.gradient_editor;
        let list = if st.custom_presets.is_empty() {
            vec![GradientPresetItem { category: "Custom".into(), name: st.name.clone(), stops: render_stops(st), opacity_stops: st.opacity_stops.clone(), midpoints: st.midpoints.clone() }]
        } else {
            st.custom_presets.clone()
        };
        st.status = match serde_json::to_string_pretty(&list).map_err(|e| e.to_string()).and_then(|j| std::fs::write(&path, j).map_err(|e| e.to_string())) {
            Ok(()) => format!("Exported {} gradient(s) to {}.", list.len(), path.display()),
            Err(e) => format!("Couldn't export: {e}"),
        };
    }

    // Sorting while a stop is dragged would hand the drag to another stop: sort once the button is up.
    if !ctx.input(|i| i.pointer.primary_down()) {
        normalize(&mut app.ui.gradient_editor);
    }

    // Live preview on the target Gradient Map layer.
    if app.ui.gradient_editor.preview && !cancel && !apply_ok && app.ui.gradient_editor.target_layer.is_some_and(|l| is_gradient_map(app, l)) {
        let p = params(&app.ui.gradient_editor);
        if app.ui.gradient_editor.last_sent.as_ref() != Some(&p) {
            if app.ui.gradient_editor.last_sent.is_none() {
                // The first pass only remembers what the layer shows.
                app.ui.gradient_editor.last_sent = Some(p);
            } else {
                match send(app, true) {
                    Ok(()) => app.ui.gradient_editor.previewed = true,
                    Err(e) => app.ui.gradient_editor.status = format!("Preview failed: {e}"),
                }
            }
        }
    }

    if apply_ok {
        match send(app, true) {
            Ok(()) => app.ui.status = format!("Applied gradient “{}”.", app.ui.gradient_editor.name),
            Err(e) => {
                app.ui.gradient_editor.status = format!("Couldn't apply the gradient: {e}");
                app.ui.status = app.ui.gradient_editor.status.clone();
                app.ui.status_error = true;
                return;
            }
        }
    }
    if (cancel || !open) && app.ui.gradient_editor.previewed {
        // Put back what the layer had when the editor opened.
        if let (Some(layer), Some(orig)) = (app.ui.gradient_editor.target_layer, app.ui.gradient_editor.original.clone()) {
            let mut q = orig;
            q["layer"] = json!(layer);
            q["coalesce"] = json!(format!("gradient-editor-{layer}"));
            let _ = app.run("layer.setAdjustment", q);
        }
    }
    app.ui.gradient_editor.open = open && !cancel && !apply_ok;
    if !app.ui.gradient_editor.open {
        app.ui.gradient_editor.previewed = false;
        app.ui.gradient_editor.last_sent = None;
    }
}

/// The Solid gradient's bar: opacity stops above, colour stops and midpoints below, and the Stops box.
fn solid_editor(ui: &mut egui::Ui, st: &mut GradientEditorState, t: &crate::theme::Tokens, bar_w: f32, fg8: [u8; 3], bg8: [u8; 3]) {
    let ctx = ui.ctx().clone();
    let pad = 8.0;
    let (area, _) = ui.allocate_exact_size(Vec2::new(bar_w, 20.0 + 34.0 + 22.0), Sense::hover());
    let bar = Rect::from_min_max(Pos2::new(area.left() + pad, area.top() + 20.0), Pos2::new(area.right() - pad, area.top() + 54.0));
    let top_track = Rect::from_min_max(Pos2::new(bar.left(), area.top()), Pos2::new(bar.right(), bar.top()));
    let bot_track = Rect::from_min_max(Pos2::new(bar.left(), bar.bottom()), Pos2::new(bar.right(), area.bottom()));
    paint_bar(ui.painter(), bar, &st.stops, &st.midpoints, &st.opacity_stops, false, true);
    ui.painter().rect_stroke(bar, CornerRadius::same(3), Stroke::new(1.0, t.card_border), StrokeKind::Outside);
    let x_of = |p: f32| egui::lerp(bar.left()..=bar.right(), p);
    let p_of = |x: f32| ((x - bar.left()) / bar.width()).clamp(0.0, 1.0);
    let alt = ui.input(|i| i.modifiers.alt);

    // Click on an empty track adds a stop there.
    let top_resp = ui.interact(top_track, ui.scope_id().with("grad_top_track"), Sense::click());
    if top_resp.clicked() && let Some(pos) = top_resp.interact_pointer_pos() {
        let p = p_of(pos.x);
        let a = sample_full(&st.stops, &st.midpoints, &st.opacity_stops, p, false).a() as f32 / 255.0;
        st.opacity_stops.push(OpacityStop { pos: p, opacity: a });
        st.sel = StopSel::Opacity(st.opacity_stops.len() - 1);
    }
    let bot_resp = ui.interact(bot_track, ui.scope_id().with("grad_bot_track"), Sense::click());
    if bot_resp.clicked() && let Some(pos) = bot_resp.interact_pointer_pos() {
        let p = p_of(pos.x);
        let c = sample_full(&st.stops, &st.midpoints, &[], p, false);
        st.stops.push(GradientColorStop { pos: p, rgb: [c.r(), c.g(), c.b()], opacity: 1.0 });
        normalize(st);
        let i = st.stops.iter().position(|s| (s.pos - p).abs() < 1e-6).unwrap_or(0);
        st.sel = StopSel::Color(i);
    }

    // Opacity stops.
    let mut remove_opacity: Option<usize> = None;
    for i in 0..st.opacity_stops.len() {
        let x = x_of(st.opacity_stops[i].pos);
        let r = Rect::from_center_size(Pos2::new(x, top_track.center().y), Vec2::new(12.0, 16.0));
        let resp = ui.interact(r, ui.scope_id().with(("grad_op_stop", i)), Sense::click_and_drag());
        if resp.drag_started() && alt {
            st.opacity_stops.push(st.opacity_stops[i].clone());
        }
        if resp.clicked() || resp.dragged() {
            st.sel = StopSel::Opacity(i);
        }
        if resp.dragged() && let Some(pos) = ctx.pointer_interact_pos() {
            st.opacity_stops[i].pos = p_of(pos.x);
        }
        if resp.drag_stopped()
            && let Some(pos) = ctx.pointer_latest_pos()
            && (pos.y - top_track.center().y).abs() > 34.0
            && st.opacity_stops.len() > 1
        {
            remove_opacity = Some(i);
        }
        let g = (st.opacity_stops[i].opacity * 255.0) as u8;
        let selected = st.sel == StopSel::Opacity(i);
        let tip = [Pos2::new(x, r.bottom()), Pos2::new(x - 6.0, r.bottom() - 6.0), Pos2::new(x + 6.0, r.bottom() - 6.0)];
        ui.painter().add(egui::Shape::convex_polygon(tip.to_vec(), if selected { t.accent } else { t.text_dim }, Stroke::NONE));
        let body = Rect::from_min_max(r.min, Pos2::new(r.right(), r.bottom() - 6.0));
        ui.painter().rect(body, CornerRadius::same(2), Color32::from_gray(g), Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { t.accent } else { t.text_dim }), StrokeKind::Inside);
        resp.on_hover_text(format!("Opacity {:.0}% at {:.0}%", st.opacity_stops[i].opacity * 100.0, st.opacity_stops[i].pos * 100.0));
    }
    if let Some(i) = remove_opacity {
        st.opacity_stops.remove(i);
        st.sel = StopSel::Opacity(0);
    }

    // Colour stops.
    let mut remove_color: Option<usize> = None;
    for i in 0..st.stops.len() {
        let x = x_of(st.stops[i].pos);
        let r = Rect::from_center_size(Pos2::new(x, bot_track.center().y), Vec2::new(12.0, 16.0));
        let resp = ui.interact(r, ui.scope_id().with(("grad_col_stop", i)), Sense::click_and_drag());
        if resp.drag_started() && alt {
            st.stops.push(st.stops[i].clone());
            st.midpoints.push(0.5);
        }
        if resp.clicked() || resp.dragged() {
            st.sel = StopSel::Color(i);
        }
        if resp.dragged() && let Some(pos) = ctx.pointer_interact_pos() {
            st.stops[i].pos = p_of(pos.x);
        }
        if resp.drag_stopped()
            && let Some(pos) = ctx.pointer_latest_pos()
            && (pos.y - bot_track.center().y).abs() > 34.0
            && st.stops.len() > 2
        {
            remove_color = Some(i);
        }
        let rgb = st.stops[i].rgb;
        let selected = st.sel == StopSel::Color(i);
        let tip = [Pos2::new(x, r.top()), Pos2::new(x + 6.0, r.top() + 6.0), Pos2::new(x - 6.0, r.top() + 6.0)];
        ui.painter().add(egui::Shape::convex_polygon(tip.to_vec(), if selected { t.accent } else { t.text_dim }, Stroke::NONE));
        let body = Rect::from_min_max(Pos2::new(r.left(), r.top() + 6.0), r.max);
        ui.painter().rect(body, CornerRadius::same(2), Color32::from_rgb(rgb[0], rgb[1], rgb[2]), Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { t.accent } else { t.text_dim }), StrokeKind::Inside);
        resp.on_hover_text(format!("{} at {:.0}% — drag off the bar to remove, Alt-drag to duplicate", hex(rgb), st.stops[i].pos * 100.0));
    }
    if let Some(i) = remove_color {
        st.stops.remove(i);
        st.sel = StopSel::Color(0);
    }

    // Midpoint diamonds between the selected colour stop's neighbours (all segments, as small diamonds).
    let mut sorted: Vec<(usize, f32)> = st.stops.iter().enumerate().map(|(i, s)| (i, s.pos)).collect();
    sorted.sort_by(|a, b| a.1.total_cmp(&b.1));
    for seg in 0..sorted.len().saturating_sub(1) {
        let (a, b) = (sorted[seg].1, sorted[seg + 1].1);
        if b - a < 0.02 {
            continue;
        }
        let m = st.midpoints.get(seg).copied().unwrap_or(0.5);
        let x = x_of(a + (b - a) * m);
        let c = Pos2::new(x, bot_track.top() + 4.0);
        let r = Rect::from_center_size(c, Vec2::splat(9.0));
        let resp = ui.interact(r, ui.scope_id().with(("grad_mid", seg)), Sense::click_and_drag());
        if resp.clicked() || resp.dragged() {
            st.sel = StopSel::Midpoint(seg);
        }
        if resp.dragged() && let Some(pos) = ctx.pointer_interact_pos()
            && seg < st.midpoints.len()
        {
            st.midpoints[seg] = ((p_of(pos.x) - a) / (b - a)).clamp(0.05, 0.95);
        }
        let selected = st.sel == StopSel::Midpoint(seg);
        let d = 3.5;
        let pts = vec![Pos2::new(c.x, c.y - d), Pos2::new(c.x + d, c.y), Pos2::new(c.x, c.y + d), Pos2::new(c.x - d, c.y)];
        ui.painter().add(egui::Shape::convex_polygon(pts, if selected { t.accent } else { t.text_dim }, Stroke::NONE));
    }

    // Delete / Backspace removes the selected stop.
    if !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace)) {
        match st.sel {
            StopSel::Color(i) if st.stops.len() > 2 && i < st.stops.len() => {
                st.stops.remove(i);
                st.sel = StopSel::Color(0);
            }
            StopSel::Opacity(i) if st.opacity_stops.len() > 1 && i < st.opacity_stops.len() => {
                st.opacity_stops.remove(i);
                st.sel = StopSel::Opacity(0);
            }
            _ => {}
        }
    }

    // ── Stops box ──────────────────────────────────────────────────────────────────────────────
    egui::Frame::NONE.fill(t.field).stroke(Stroke::new(1.0, t.card_border)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new("Stops").size(11.5).strong().color(t.text_dim));
        match st.sel {
            StopSel::Opacity(i) if i < st.opacity_stops.len() => {
                let mut op = st.opacity_stops[i].opacity * 100.0;
                let mut loc = st.opacity_stops[i].pos * 100.0;
                let mut del = false;
                ui.horizontal(|ui| {
                    ui.label("Opacity:");
                    if ui.add(egui::DragValue::new(&mut op).range(0.0..=100.0).suffix("%")).changed() {
                        st.opacity_stops[i].opacity = op / 100.0;
                    }
                    ui.label("Location:");
                    if ui.add(egui::DragValue::new(&mut loc).range(0.0..=100.0).suffix("%")).changed() {
                        st.opacity_stops[i].pos = loc / 100.0;
                    }
                    del = st.opacity_stops.len() > 1 && ui.button("Delete").clicked();
                });
                if del {
                    st.opacity_stops.remove(i);
                    st.sel = StopSel::Opacity(0);
                }
            }
            StopSel::Midpoint(seg) if seg < st.midpoints.len() => {
                let mut m = st.midpoints[seg] * 100.0;
                ui.horizontal(|ui| {
                    ui.label("Midpoint location:");
                    if ui.add(egui::DragValue::new(&mut m).range(5.0..=95.0).suffix("%")).changed() {
                        st.midpoints[seg] = m / 100.0;
                    }
                    ui.label(RichText::new("(where the two colours mix evenly)").size(11.0).color(t.text_dim));
                });
            }
            StopSel::Color(i) if i < st.stops.len() => {
                let mut rgb = st.stops[i].rgb;
                let mut loc = st.stops[i].pos * 100.0;
                let mut del = false;
                ui.horizontal_wrapped(|ui| {
                    ui.label("Color:");
                    if ui.color_edit_button_srgb(&mut rgb).changed() {
                        st.stops[i].rgb = rgb;
                    }
                    let mut h = hex(st.stops[i].rgb);
                    if crate::input_shield::text_field(ui, egui::TextEdit::singleline(&mut h).desired_width(64.0)).changed()
                        && let Some(v) = parse_hex(&h)
                    {
                        st.stops[i].rgb = v;
                    }
                    if ui.small_button("Foreground").on_hover_text("Use the foreground colour").clicked() {
                        st.stops[i].rgb = fg8;
                    }
                    if ui.small_button("Background").on_hover_text("Use the background colour").clicked() {
                        st.stops[i].rgb = bg8;
                    }
                    ui.label("Location:");
                    if ui.add(egui::DragValue::new(&mut loc).range(0.0..=100.0).suffix("%")).changed() {
                        st.stops[i].pos = loc / 100.0;
                    }
                    del = st.stops.len() > 2 && ui.button("Delete").clicked();
                });
                if del {
                    st.stops.remove(i);
                    st.sel = StopSel::Color(0);
                }
            }
            _ => {
                ui.label(RichText::new("Click under the bar to add a colour stop, above it for an opacity stop.").size(11.0).color(t.text_dim));
            }
        }
    });
}

/// The Noise gradient's options and preview.
fn noise_editor(ui: &mut egui::Ui, st: &mut GradientEditorState, t: &crate::theme::Tokens, bar_w: f32) {
    let stops = noise_stops(st);
    let (bar, _) = ui.allocate_exact_size(Vec2::new(bar_w, 34.0), Sense::hover());
    paint_bar(ui.painter(), bar, &stops, &[], &[], false, st.add_transparency);
    ui.painter().rect_stroke(bar, CornerRadius::same(3), Stroke::new(1.0, t.card_border), StrokeKind::Outside);
    egui::Frame::NONE.fill(t.field).stroke(Stroke::new(1.0, t.card_border)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label("Color Model:");
            ui.selectable_value(&mut st.noise_model, NoiseModel::Rgb, "RGB");
            ui.selectable_value(&mut st.noise_model, NoiseModel::Hsb, "HSB");
        });
        let names = match st.noise_model {
            NoiseModel::Rgb => ["R", "G", "B"],
            NoiseModel::Hsb => ["H", "S", "B"],
        };
        for c in 0..3 {
            ui.horizontal(|ui| {
                ui.label(RichText::new(names[c]).strong());
                ui.add(egui::DragValue::new(&mut st.noise_min[c]).range(0.0..=100.0).suffix("%").prefix("min "));
                ui.add(egui::DragValue::new(&mut st.noise_max[c]).range(0.0..=100.0).suffix("%").prefix("max "));
            });
        }
        ui.horizontal(|ui| {
            ui.checkbox(&mut st.restrict_colors, "Restrict Colors");
            ui.checkbox(&mut st.add_transparency, "Add Transparency");
            if ui.button("Randomize").clicked() {
                st.seed = st.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) | 1;
            }
        });
    });
}
