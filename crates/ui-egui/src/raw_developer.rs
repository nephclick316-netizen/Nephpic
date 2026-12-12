//! Full Camera Raw / RAW Developer Studio (Images 1–12):
//! - Complete functional RAW editing pipeline with real-time preview, live RGB histogram,
//!   12 tabs/sections (`Edit`, `Curve`, `Color Mixer`, `Color Grading`, `Detail & Optics`,
//!   `Lens Blur`, `Calibration`, `Geometry`, `Remove`, `Masking`, `Red Eye`, `Presets`),
//!   persistent User Presets (`~/.config/nephpic/raw_presets.json`), and a Multi-Image
//!   Batch Filmstrip (add multiple images, sync settings, batch export, or commit to document).

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use serde::{Deserialize, Serialize};

use crate::NephpicApp;
use crate::raw_lens_blur::MaskHandle;
use crate::raw_tools::{self, Eye, LocalMask, MaskKind, Spot, UprightMode};

fn default_true() -> bool {
    true
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum RawRailTab {
    #[default]
    Edit,
    Geometry,
    Remove,
    Masking,
    RedEye,
    Presets,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CurveChannel {
    #[default]
    Rgb,
    Red,
    Green,
    Blue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum MixerSubTab {
    #[default]
    Hue,
    Saturation,
    Luminance,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BokehShape {
    #[default]
    Circle,
    Bubble,
    FiveBlade,
    Ring,
    CatEye,
}

/// All RAW develop parameters (serializable so users can save/load Presets and sync across batch images!).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RawDevelopParams {
    // Light (Img 1)
    pub exposure: f32,    // -4.0..=4.0
    pub contrast: f32,    // -100..=100
    pub highlights: f32,  // -100..=100
    pub shadows: f32,     // -100..=100
    pub whites: f32,      // -100..=100
    pub blacks: f32,      // -100..=100
    pub bw: bool,
    pub hdr: bool,
    // Color (Img 1)
    pub temp: f32,        // -100..=100
    pub tint: f32,        // -100..=100
    pub vibrance: f32,    // -100..=100
    pub saturation: f32,  // -100..=100
    // Effects (Img 1)
    pub texture: f32,     // -100..=100
    pub clarity: f32,     // -100..=100
    pub dehaze: f32,      // -100..=100
    pub vignette: f32,    // -100..=100
    pub grain: f32,       // 0..=100
    // Curve (Img 2): control points [x, y] in 0..=1 per channel
    pub curve_rgb: Vec<[f32; 2]>,
    pub curve_r: Vec<[f32; 2]>,
    pub curve_g: Vec<[f32; 2]>,
    pub curve_b: Vec<[f32; 2]>,
    // Color Mixer (Img 3): 8 bands (Reds, Oranges, Yellows, Greens, Aquas, Blues, Purples, Magentas)
    pub hsl_hue: [f32; 8],
    pub hsl_sat: [f32; 8],
    pub hsl_lum: [f32; 8],
    // Color Grading (Img 4): [hue_deg, sat 0..1, lum -1..1]
    pub grade_mid: [f32; 3],
    pub grade_shd: [f32; 3],
    pub grade_hi: [f32; 3],
    pub grade_blending: f32, // 0..=100
    pub grade_balance: f32,  // -100..=100
    // Detail & Optics (Img 5)
    pub sharpening: f32,     // 0..=150
    pub noise_red: f32,      // 0..=100
    pub color_noise: f32,    // 0..=100
    pub distortion: f32,     // -100..=100
    pub defringe: f32,       // 0..=100
    // Lens Blur (Img 6)
    pub lens_blur_on: bool,
    pub lens_blur_amount: f32, // 0..=100
    pub bokeh_boost: f32,      // 0..=100
    pub cat_eye: f32,          // 0..=100
    pub focus_near: f32,       // 0..=1
    pub focus_far: f32,        // 0..=1
    pub visualize_depth: bool,
    /// The bokeh / blur type the Lens Blur draws.
    #[serde(default)]
    pub lens_blur_shape: BokehShape,
    /// The detected subject, kept sharp by Lens Blur (not saved with presets).
    #[serde(skip)]
    pub subject_mask: crate::raw_lens_blur::MaskHandle,
    // Calibration (Img 7)
    pub cal_shadow_tint: f32,
    pub cal_red_hue: f32,
    pub cal_red_sat: f32,
    pub cal_green_hue: f32,
    pub cal_green_sat: f32,
    pub cal_blue_hue: f32,
    pub cal_blue_sat: f32,
    // Geometry (Img 8)
    pub geo_vertical: f32,
    pub geo_horizontal: f32,
    pub geo_rotate: f32,
    pub geo_aspect: f32,
    pub geo_scale: f32,
    pub geo_offset_x: f32,
    pub geo_offset_y: f32,
    /// Upright: the automatic perspective correction last applied, and the guides drawn for Guided
    /// (`[x0, y0, x1, y1]`, normalized source coordinates).
    #[serde(default)]
    pub geo_upright: UprightMode,
    #[serde(default)]
    pub geo_guides: Vec<[f32; 4]>,
    /// Scale up so a correction leaves no empty corners.
    #[serde(default = "default_true")]
    pub geo_constrain: bool,
    // Remove (Img 9)
    pub remove_size: f32,
    /// Healed and cloned spots.
    #[serde(default)]
    pub remove_spots: Vec<Spot>,
    /// People and objects removed (on-device segmentation; not saved).
    #[serde(skip)]
    pub remove_regions: Vec<MaskHandle>,
    /// Reflection and glare reduction, 0..100.
    #[serde(default)]
    pub reflections: f32,
    // Red Eye (Img 11)
    pub red_eye_pupil: f32,
    pub red_eye_darken: f32,
    #[serde(default)]
    pub red_eyes: Vec<Eye>,
    /// Local adjustment masks (Img 10).
    #[serde(default)]
    pub masks: Vec<LocalMask>,
}

impl RawDevelopParams {
    /// The geometry settings.
    pub fn geo(&self) -> raw_tools::Geo {
        raw_tools::Geo {
            rotate: self.geo_rotate,
            vertical: self.geo_vertical,
            horizontal: self.geo_horizontal,
            scale: self.geo_scale,
            aspect: self.geo_aspect,
            offset_x: self.geo_offset_x,
            offset_y: self.geo_offset_y,
            distortion: self.distortion,
        }
    }

    /// Takes over what belongs to this picture alone from `from` (spots, removals, eyes, masks, guides, the subject):
    /// a preset or another image's settings never carry them.
    pub fn keep_image_specific(&mut self, from: &RawDevelopParams) {
        self.subject_mask = from.subject_mask.clone();
        self.remove_spots = from.remove_spots.clone();
        self.remove_regions = from.remove_regions.clone();
        self.red_eyes = from.red_eyes.clone();
        self.masks = from.masks.clone();
        self.geo_guides = from.geo_guides.clone();
    }

    /// What the cached retouch stage depends on.
    fn retouch_key(&self) -> RetouchKey {
        RetouchKey {
            spots: self.remove_spots.clone(),
            regions: self.remove_regions.clone(),
            reflections: self.reflections,
            eyes: self.red_eyes.clone(),
            pupil: self.red_eye_pupil,
            darken: self.red_eye_darken,
        }
    }
}

/// The inputs of the retouch stage (spot healing, removals, reflections, red eye), to know when to redo it.
#[derive(Clone, Debug, Default, PartialEq)]
struct RetouchKey {
    spots: Vec<Spot>,
    regions: Vec<MaskHandle>,
    reflections: f32,
    eyes: Vec<Eye>,
    pupil: f32,
    darken: f32,
}

impl Default for RawDevelopParams {
    fn default() -> Self {
        let diag = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];
        Self {
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            whites: 0.0,
            blacks: 0.0,
            bw: false,
            hdr: false,
            temp: 0.0,
            tint: 0.0,
            vibrance: 0.0,
            saturation: 0.0,
            texture: 0.0,
            clarity: 0.0,
            dehaze: 0.0,
            vignette: 0.0,
            grain: 0.0,
            curve_rgb: diag.clone(),
            curve_r: diag.clone(),
            curve_g: diag.clone(),
            curve_b: diag,
            hsl_hue: [0.0; 8],
            hsl_sat: [0.0; 8],
            hsl_lum: [0.0; 8],
            grade_mid: [0.0, 0.0, 0.0],
            grade_shd: [0.0, 0.0, 0.0],
            grade_hi: [0.0, 0.0, 0.0],
            grade_blending: 50.0,
            grade_balance: 0.0,
            sharpening: 0.0,
            noise_red: 0.0,
            color_noise: 0.0,
            distortion: 0.0,
            defringe: 0.0,
            lens_blur_on: false,
            lens_blur_amount: 50.0,
            bokeh_boost: 0.0,
            cat_eye: 0.0,
            focus_near: 0.2,
            focus_far: 0.7,
            visualize_depth: false,
            lens_blur_shape: BokehShape::Circle,
            subject_mask: crate::raw_lens_blur::MaskHandle::default(),
            cal_shadow_tint: 0.0,
            cal_red_hue: 0.0,
            cal_red_sat: 0.0,
            cal_green_hue: 0.0,
            cal_green_sat: 0.0,
            cal_blue_hue: 0.0,
            cal_blue_sat: 0.0,
            geo_vertical: 0.0,
            geo_horizontal: 0.0,
            geo_rotate: 0.0,
            geo_aspect: 0.0,
            geo_scale: 100.0,
            geo_offset_x: 0.0,
            geo_offset_y: 0.0,
            geo_upright: UprightMode::Off,
            geo_guides: Vec::new(),
            geo_constrain: true,
            remove_size: 25.0,
            remove_spots: Vec::new(),
            remove_regions: Vec::new(),
            reflections: 0.0,
            red_eye_pupil: 50.0,
            red_eye_darken: 50.0,
            red_eyes: Vec::new(),
            masks: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedRawPreset {
    pub category: String,
    pub name: String,
    pub params: RawDevelopParams,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BatchImageItem {
    pub path: Option<PathBuf>,
    pub name: String,
    pub params: RawDevelopParams,
    pub selected: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RawDeveloperState {
    pub open: bool,
    pub rail_tab: RawRailTab,
    pub curve_channel: CurveChannel,
    pub mixer_tab: MixerSubTab,
    pub bokeh_shape: BokehShape,
    pub split_before_after: bool,
    pub zoom_pct: f32,
    pub params: RawDevelopParams,
    pub new_preset_name: String,
    pub user_presets: Vec<SavedRawPreset>,
    pub presets_loaded: bool,
    /// Multi-image batch filmstrip: index 0 is the active document; additional items are loaded from disk!
    pub batch: Vec<BatchImageItem>,
    pub active_batch_idx: usize,
    pub status: String,
    /// Lens Blur asked for subject detection (handled where the preview pixels are at hand).
    pub lens_detect_requested: bool,
    /// Subject detection is running.
    pub lens_detecting: bool,
    /// The Remove tab's tool.
    pub remove_tool: RemoveTool,
    /// The selected local mask (index into `params.masks`), its brush size and whether its overlay shows.
    pub selected_mask: Option<usize>,
    pub mask_brush: f32,
    pub show_mask_overlay: bool,
    /// Where a drag on the preview started (normalized output coordinates), and the last brush dab.
    pub drag_from: Option<[f32; 2]>,
    pub last_dab: Option<[f32; 2]>,
    /// Requests from the tabs, carried out where the preview pixels are at hand.
    pub pending: Vec<Pending>,
    pub next_mask_id: u64,
}

/// The Remove tab's tools.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RemoveTool {
    /// Heal: patch the spot from a matching area, blended into its surroundings.
    #[default]
    Heal,
    /// Clone: copy a matching area as it is.
    Clone,
    /// Remove a person or object: click it, it is selected on the device and filled from its surroundings.
    Object,
}

/// A request the tabs make on the preview's pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pending {
    Upright(UprightMode),
    DetectSpots { blemishes: bool },
    DetectRedEyes,
    /// Segment the mask with this id (Subject, Background, People, Sky).
    Segment(u64),
    /// Select the object under the source point `(u, v)`, for removal or for a mask.
    ObjectAt { target: raw_tools::JobTarget, u: f32, v: f32 },
}

impl Default for RawDeveloperState {
    fn default() -> Self {
        Self {
            open: false,
            rail_tab: RawRailTab::Edit,
            curve_channel: CurveChannel::Rgb,
            mixer_tab: MixerSubTab::Hue,
            bokeh_shape: BokehShape::Circle,
            split_before_after: false,
            zoom_pct: 100.0,
            params: RawDevelopParams::default(),
            new_preset_name: String::new(),
            user_presets: Vec::new(),
            presets_loaded: false,
            batch: Vec::new(),
            active_batch_idx: 0,
            status: String::new(),
            lens_detect_requested: false,
            lens_detecting: false,
            remove_tool: RemoveTool::Heal,
            selected_mask: None,
            mask_brush: 4.0,
            show_mask_overlay: true,
            drag_from: None,
            last_dab: None,
            pending: Vec::new(),
            next_mask_id: 1,
        }
    }
}

/// Cached source & processed preview textures + live RGB histogram stored in egui temp memory.
#[derive(Clone)]
struct RawPreviewCache {
    batch_idx: usize,
    /// The layer the preview shows (the document's item), to notice another layer being selected.
    layer: Option<nephpic_doc::LayerId>,
    retouch_key: RetouchKey,
    retouched: Vec<u8>,
    last_overlay: Option<LocalMask>,
    source_w: u32,
    source_h: u32,
    source_rgba: Vec<u8>,
    last_params: RawDevelopParams,
    before_tex: egui::TextureHandle,
    after_tex: egui::TextureHandle,
    hist_r: [u32; 64],
    hist_g: [u32; 64],
    hist_b: [u32; 64],
}

fn raw_preview_cache_id() -> egui::Id {
    egui::Id::unique("nephclick_raw_developer_preview_cache")
}

fn presets_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config").join("nephpic").join("raw_presets.json"))
}

fn load_user_presets() -> Vec<SavedRawPreset> {
    let Some(p) = presets_path() else { return Vec::new() };
    std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

fn save_user_presets(list: &[SavedRawPreset]) -> Result<(), String> {
    let p = presets_path().ok_or_else(|| "No config dir".to_string())?;
    if let Some(parent) = p.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let data = serde_json::to_string_pretty(list).map_err(|e| e.to_string())?;
    std::fs::write(p, data).map_err(|e| e.to_string())
}

/// Open the RAW Developer Studio on the active document.
pub fn open(app: &mut NephpicApp) {
    // The filmstrip's caption for the document: the layer that is developed.
    let doc_name = app
        .session
        .active()
        .map(|s| {
            let layer = s.active_layer().and_then(|id| s.doc.layer(id)).map(|l| l.name.clone()).unwrap_or_default();
            if layer.is_empty() { s.doc.name.clone() } else { format!("{layer} · {}", s.doc.name) }
        })
        .unwrap_or_else(|| "Active Document".to_string());
    let st = &mut app.ui.raw_developer;
    if !st.presets_loaded {
        st.user_presets = load_user_presets();
        st.presets_loaded = true;
    }
    st.params = RawDevelopParams::default();
    st.selected_mask = None;
    st.pending.clear();
    st.batch = vec![BatchImageItem { path: None, name: doc_name, params: RawDevelopParams::default(), selected: true }];
    st.active_batch_idx = 0;
    st.status.clear();
    st.open = true;
}

/// The whole pipeline: the retouch stage, then development.
pub fn process_raw_rgba(src: &[u8], w: u32, h: u32, p: &RawDevelopParams) -> (Vec<u8>, [u32; 64], [u32; 64], [u32; 64]) {
    let retouched = retouch_rgba(src, w, h, p);
    develop_rgba(&retouched, w, h, p, None)
}

/// The retouch stage, on the source pixels: spot healing and cloning, people and object removal, reflection
/// reduction and red-eye correction.
pub fn retouch_rgba(src: &[u8], w: u32, h: u32, p: &RawDevelopParams) -> Vec<u8> {
    let mut buf = src.to_vec();
    for region in p.remove_regions.iter().filter_map(|r| r.0.as_ref()) {
        raw_tools::remove_region(&mut buf, w, h, region);
    }
    raw_tools::heal_spots(&mut buf, w, h, &p.remove_spots);
    raw_tools::reduce_reflections(&mut buf, w, h, p.reflections);
    raw_tools::fix_red_eyes(&mut buf, w, h, &p.red_eyes, p.red_eye_pupil, p.red_eye_darken);
    buf
}

/// Development (Light, Color, Curve, Color Mixer 8-band HSL, Color Grading 3-way wheels, Calibration, local masks,
/// Lens Blur, Geometry, Vignette, Grain) of retouched pixels, with the result's RGB histogram.
pub fn develop_rgba(src: &[u8], w: u32, h: u32, p: &RawDevelopParams, overlay: Option<&LocalMask>) -> (Vec<u8>, [u32; 64], [u32; 64], [u32; 64]) {
    let mut out = vec![0u8; src.len()];
    let mut hist_r = [0u32; 64];
    let mut hist_g = [0u32; 64];
    let mut hist_b = [0u32; 64];

    let exp_mul = 2.0_f32.powf(p.exposure);
    let con_mul = 1.0 + (p.contrast / 100.0) * 0.85;
    let sat_mul = (1.0 + p.saturation / 100.0).max(0.0);
    let vib = p.vibrance / 100.0;
    let temp_shift = p.temp / 320.0;
    let tint_shift = p.tint / 360.0;
    let dehaze = p.dehaze / 120.0;
    let hi_adj = p.highlights / 220.0;
    let sh_adj = p.shadows / 220.0;
    let wh_adj = p.whites / 260.0;
    let bl_adj = p.blacks / 260.0;
    let vig_str = p.vignette / 100.0;

    // Precompute 256-entry LUTs for RGB + R/G/B curves
    let lut_rgb = build_curve_lut(&p.curve_rgb);
    let lut_r = build_curve_lut(&p.curve_r);
    let lut_g = build_curve_lut(&p.curve_g);
    let lut_b = build_curve_lut(&p.curve_b);

    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let cx = wf * 0.5;
    let cy = hf * 0.5;

    // Color grading RGB tint vectors
    let shd_rgb = wheel_tint(p.grade_shd[0], p.grade_shd[1]);
    let mid_rgb = wheel_tint(p.grade_mid[0], p.grade_mid[1]);
    let hi_rgb = wheel_tint(p.grade_hi[0], p.grade_hi[1]);
    let has_hsl = p.hsl_hue.iter().any(|v| v.abs() > 0.1)
        || p.hsl_sat.iter().any(|v| v.abs() > 0.1)
        || p.hsl_lum.iter().any(|v| v.abs() > 0.1);
    let has_cal = p.cal_red_sat.abs() > 0.1 || p.cal_green_sat.abs() > 0.1 || p.cal_blue_sat.abs() > 0.1 || p.cal_shadow_tint.abs() > 0.1;

    for y in 0..h {
        for x in 0..w {
            let dst_idx = ((y * w + x) * 4) as usize;
            let src_idx = dst_idx;

            let mut r = src[src_idx] as f32 / 255.0;
            let mut g = src[src_idx + 1] as f32 / 255.0;
            let mut b = src[src_idx + 2] as f32 / 255.0;
            let a = src[src_idx + 3];

            // 1. Light: Exposure, Contrast, Highlights/Shadows, Whites/Blacks, Dehaze
            r *= exp_mul;
            g *= exp_mul;
            b *= exp_mul;

            let lum = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
            let sh_w = (1.0 - lum).powi(2);
            let hi_w = lum.powi(2);
            let tone_delta = sh_adj * sh_w + hi_adj * hi_w + wh_adj * hi_w * 0.7 + bl_adj * sh_w * 0.7 - dehaze * 0.25 * (1.0 - lum);
            r = (r + tone_delta - 0.5) * (con_mul + dehaze * 0.35) + 0.5;
            g = (g + tone_delta - 0.5) * (con_mul + dehaze * 0.35) + 0.5;
            b = (b + tone_delta - 0.5) * (con_mul + dehaze * 0.35) + 0.5;

            // 2. White Balance (Temp / Tint)
            r += temp_shift;
            b -= temp_shift;
            g -= tint_shift;
            r += tint_shift * 0.5;
            b += tint_shift * 0.5;

            // 3. Curves LUT (RGB + per-channel)
            r = lut_r[(lut_rgb[(r.clamp(0.0, 1.0) * 255.0) as usize] * 255.0) as usize];
            g = lut_g[(lut_rgb[(g.clamp(0.0, 1.0) * 255.0) as usize] * 255.0) as usize];
            b = lut_b[(lut_rgb[(b.clamp(0.0, 1.0) * 255.0) as usize] * 255.0) as usize];

            // 4. Color Mixer (8-band HSL)
            if has_hsl {
                let (mut hh, mut ss, mut ll) = rgb_to_hsl_f(r, g, b);
                let band = ((hh / 45.0).floor() as usize) % 8;
                hh = (hh + p.hsl_hue[band] * 0.45 + 360.0) % 360.0;
                ss = (ss * (1.0 + p.hsl_sat[band] / 100.0)).clamp(0.0, 1.0);
                ll = (ll + p.hsl_lum[band] / 260.0).clamp(0.0, 1.0);
                let (nr, ng, nb) = hsl_to_rgb_f(hh, ss, ll);
                r = nr;
                g = ng;
                b = nb;
            }

            // 5. Color Grading (3-way Shadows / Midtones / Highlights wheels)
            let mid_w = (1.0 - (lum - 0.5).abs() * 2.0).max(0.0);
            r += shd_rgb[0] * sh_w + mid_rgb[0] * mid_w + hi_rgb[0] * hi_w + (p.grade_shd[2] * sh_w + p.grade_mid[2] * mid_w + p.grade_hi[2] * hi_w) * 0.25;
            g += shd_rgb[1] * sh_w + mid_rgb[1] * mid_w + hi_rgb[1] * hi_w + (p.grade_shd[2] * sh_w + p.grade_mid[2] * mid_w + p.grade_hi[2] * hi_w) * 0.25;
            b += shd_rgb[2] * sh_w + mid_rgb[2] * mid_w + hi_rgb[2] * hi_w + (p.grade_shd[2] * sh_w + p.grade_mid[2] * mid_w + p.grade_hi[2] * hi_w) * 0.25;

            // 6. Calibration primary saturation & shadow tint
            if has_cal {
                r *= 1.0 + p.cal_red_sat / 200.0;
                g *= 1.0 + p.cal_green_sat / 200.0;
                b *= 1.0 + p.cal_blue_sat / 200.0;
                g += (p.cal_shadow_tint / 300.0) * sh_w;
            }

            // 7. Vibrance, Saturation, B&W
            let lum2 = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
            if p.bw {
                r = lum2;
                g = lum2;
                b = lum2;
            } else {
                let max_c = r.max(g).max(b);
                let min_c = r.min(g).min(b);
                let cur_sat = max_c - min_c;
                let eff_sat = (sat_mul + vib * (1.0 - cur_sat)).max(0.0);
                r = lum2 + (r - lum2) * eff_sat;
                g = lum2 + (g - lum2) * eff_sat;
                b = lum2 + (b - lum2) * eff_sat;
            }

            out[dst_idx] = (r.clamp(0.0, 1.0) * 255.0) as u8;
            out[dst_idx + 1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
            out[dst_idx + 2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
            out[dst_idx + 3] = a;
        }
    }

    // Local masks: each mask's own adjustments, through its weights.
    raw_tools::apply_local_masks(&mut out, w, h, &p.masks);
    if let Some(m) = overlay {
        raw_tools::overlay_mask(&mut out, w, h, m);
    }

    // Subject-aware Lens Blur (or its depth view).
    if p.lens_blur_on {
        if p.visualize_depth {
            crate::raw_lens_blur::visualize(&mut out, w, h, p);
        } else if p.lens_blur_amount > 0.5 {
            crate::raw_lens_blur::apply(&mut out, w, h, p);
        }
    }

    // Geometry: Upright and the manual transform, with lens distortion.
    let geo = p.geo();
    if !geo.is_identity() {
        out = raw_tools::warp(&out, w, h, &geo);
    }

    // Vignette and grain sit on the final frame; then the histogram.
    for y in 0..h {
        let ny = (y as f32 - cy) / hf;
        for x in 0..w {
            let nx = (x as f32 - cx) / wf;
            let i = ((y * w + x) * 4) as usize;
            let (mut r, mut g, mut b) = (out[i] as f32 / 255.0, out[i + 1] as f32 / 255.0, out[i + 2] as f32 / 255.0);
            if vig_str.abs() > 0.01 {
                let dist2 = (nx * nx + ny * ny) * 2.2;
                let vmul = (1.0 + vig_str * dist2 * 0.65).clamp(0.1, 1.8);
                r *= vmul;
                g *= vmul;
                b *= vmul;
            }
            if p.grain > 0.5 {
                let hash = ((x.wrapping_mul(374761393) ^ y.wrapping_mul(668265263)).wrapping_mul(1274126177) >> 24) as f32 / 255.0 - 0.5;
                let g_amt = hash * (p.grain / 100.0) * 0.18;
                r += g_amt;
                g += g_amt;
                b += g_amt;
            }
            let rb = (r.clamp(0.0, 1.0) * 255.0) as u8;
            let gb = (g.clamp(0.0, 1.0) * 255.0) as u8;
            let bb = (b.clamp(0.0, 1.0) * 255.0) as u8;
            out[i] = rb;
            out[i + 1] = gb;
            out[i + 2] = bb;
            if out[i + 3] > 0 {
                hist_r[(rb >> 2) as usize] += 1;
                hist_g[(gb >> 2) as usize] += 1;
                hist_b[(bb >> 2) as usize] += 1;
            }
        }
    }

    (out, hist_r, hist_g, hist_b)
}

fn build_curve_lut(pts: &[[f32; 2]]) -> [f32; 256] {
    let mut sorted = pts.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut lut = [0.0f32; 256];
    for (i, slot) in lut.iter_mut().enumerate() {
        let x = i as f32 / 255.0;
        if sorted.is_empty() {
            *slot = x;
        } else if x <= sorted[0][0] {
            *slot = sorted[0][1].clamp(0.0, 1.0);
        } else if x >= sorted[sorted.len() - 1][0] {
            *slot = sorted[sorted.len() - 1][1].clamp(0.0, 1.0);
        } else {
            for win in sorted.windows(2) {
                if x <= win[1][0] {
                    let span = (win[1][0] - win[0][0]).max(1e-5);
                    let t = ((x - win[0][0]) / span).clamp(0.0, 1.0);
                    *slot = (win[0][1] + (win[1][1] - win[0][1]) * t).clamp(0.0, 1.0);
                    break;
                }
            }
        }
    }
    lut
}

fn wheel_tint(hue_deg: f32, sat: f32) -> [f32; 3] {
    if sat <= 0.001 {
        return [0.0, 0.0, 0.0];
    }
    let (r, g, b) = hsl_to_rgb_f(hue_deg, 1.0, 0.5);
    let s = sat * 0.25;
    [(r - 0.5) * s, (g - 0.5) * s, (b - 0.5) * s]
}

fn rgb_to_hsl_f(r: f32, g: f32, b: f32) -> (f32, f32, f32) {
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) * 0.5;
    if (max - min).abs() < 1e-6 {
        return (0.0, 0.0, l);
    }
    let d = max - min;
    let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
    let mut h = if (max - r).abs() < 1e-6 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-6 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    h *= 60.0;
    (h, s, l)
}

fn hsl_to_rgb_f(h: f32, s: f32, l: f32) -> (f32, f32, f32) {
    let h = ((h % 360.0) + 360.0) % 360.0;
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c * 0.5;
    let (r1, g1, b1) = match h as u32 {
        0..=59 => (c, x, 0.0),
        60..=119 => (x, c, 0.0),
        120..=179 => (0.0, c, x),
        180..=239 => (0.0, x, c),
        240..=299 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    (r1 + m, g1 + m, b1 + m)
}

fn builtin_raw_presets() -> Vec<(&'static str, &'static str, RawDevelopParams)> {
    let p_portrait = RawDevelopParams { exposure: 0.2, contrast: 14.0, shadows: 22.0, temp: 8.0, vibrance: 18.0, ..RawDevelopParams::default() };

    let p_cinema = RawDevelopParams { contrast: 26.0, highlights: -25.0, shadows: 15.0, grade_shd: [205.0, 0.45, -0.05], grade_hi: [34.0, 0.35, 0.05], vignette: -18.0, ..RawDevelopParams::default() };

    let p_vintage = RawDevelopParams { contrast: -12.0, blacks: 18.0, temp: 16.0, saturation: -22.0, grain: 28.0, ..RawDevelopParams::default() };

    let p_bw = RawDevelopParams { bw: true, contrast: 34.0, clarity: 25.0, blacks: -14.0, ..RawDevelopParams::default() };

    let p_blur_bg = RawDevelopParams { lens_blur_on: true, lens_blur_amount: 55.0, vibrance: 15.0, ..RawDevelopParams::default() };

    let p_landscape = RawDevelopParams { dehaze: 22.0, vibrance: 32.0, highlights: -30.0, shadows: 25.0, ..RawDevelopParams::default() };

    vec![
        ("Adaptive: Portrait", "Soft Studio Portrait", p_portrait),
        ("Adaptive: Blur Background", "Portrait Bokeh", p_blur_bg),
        ("Adaptive: Landscape", "Crisp Landscape", p_landscape),
        ("Style: Cinematic", "Teal & Orange Cinema", p_cinema),
        ("Style: Vintage", "Warm Film Grain", p_vintage),
        ("Style: Black & White", "Dramatic Monochrome", p_bw),
    ]
}

/// The mask the preview tints, when its overlay is on.
fn overlay_of(st: &RawDeveloperState) -> Option<LocalMask> {
    st.selected_mask.filter(|_| st.show_mask_overlay && st.rail_tab == RawRailTab::Masking).and_then(|i| st.params.masks.get(i)).filter(|m| m.ready()).cloned()
}

fn ensure_preview_cache(app: &NephpicApp, ctx: &egui::Context) -> Option<RawPreviewCache> {
    let idx = app.ui.raw_developer.active_batch_idx;
    let params = app.ui.raw_developer.params.clone();
    let overlay = overlay_of(&app.ui.raw_developer);
    let layer = if idx == 0 { app.session.active().and_then(|s| s.active_layer()) } else { None };

    if let Some(mut cache) = ctx.data(|d| d.get_temp::<RawPreviewCache>(raw_preview_cache_id()))
        && cache.batch_idx == idx
        && cache.layer == layer
    {
        if cache.last_params != params || cache.last_overlay != overlay {
            let key = params.retouch_key();
            if key != cache.retouch_key {
                cache.retouched = retouch_rgba(&cache.source_rgba, cache.source_w, cache.source_h, &params);
                cache.retouch_key = key;
            }
            let (proc_rgba, hr, hg, hb) = develop_rgba(&cache.retouched, cache.source_w, cache.source_h, &params, overlay.as_ref());
            let img = egui::ColorImage::from_rgba_unmultiplied([cache.source_w as usize, cache.source_h as usize], &proc_rgba);
            cache.after_tex.set(img, egui::TextureOptions::LINEAR);
            cache.last_params = params;
            cache.last_overlay = overlay;
            cache.hist_r = hr;
            cache.hist_g = hg;
            cache.hist_b = hb;
            ctx.data_mut(|d| d.insert_temp(raw_preview_cache_id(), cache.clone()));
        }
        return Some(cache);
    }

    // Source pixels: a file of the filmstrip, or the selected layer of the document.
    let (sw, sh, srgba) = if let Some(path) = app.ui.raw_developer.batch.get(idx).and_then(|b| b.path.as_ref()) {
        let bytes = std::fs::read(path).ok()?;
        let dec = nephpic_codecs::decode(&bytes).ok()?;
        let rgba = dec.convert(nephpic_codecs::ChannelLayout::Rgba, nephpic_codecs::SampleType::U8);
        // Downscale preview to max 768px for 60fps real-time slider dragging
        downsample_preview(rgba.width(), rgba.height(), rgba.data(), 768)
    } else {
        layer_rgba(app, 768).ok()?
    };

    let before_img = egui::ColorImage::from_rgba_unmultiplied([sw as usize, sh as usize], &srgba);
    let before_tex = ctx.load_texture(format!("raw-dev-before-{idx}"), before_img, egui::TextureOptions::LINEAR);
    let retouched = retouch_rgba(&srgba, sw, sh, &params);
    let (proc_rgba, hr, hg, hb) = develop_rgba(&retouched, sw, sh, &params, overlay.as_ref());
    let after_img = egui::ColorImage::from_rgba_unmultiplied([sw as usize, sh as usize], &proc_rgba);
    let after_tex = ctx.load_texture(format!("raw-dev-after-{idx}"), after_img, egui::TextureOptions::LINEAR);

    let cache = RawPreviewCache {
        batch_idx: idx,
        layer,
        retouch_key: params.retouch_key(),
        retouched,
        last_overlay: overlay,
        source_w: sw,
        source_h: sh,
        source_rgba: srgba,
        last_params: params,
        before_tex,
        after_tex,
        hist_r: hr,
        hist_g: hg,
        hist_b: hb,
    };
    ctx.data_mut(|d| d.insert_temp(raw_preview_cache_id(), cache.clone()));
    Some(cache)
}

/// The selected layer's pixels over the canvas as straight RGBA8, reduced so the longer side is at most `max_side`
/// (0: full size). Only a pixel layer can be developed.
fn layer_rgba(app: &NephpicApp, max_side: u32) -> Result<(u32, u32, Vec<u8>), String> {
    let st = app.session.active().ok_or_else(|| "No document is open.".to_string())?;
    let id = st.active_layer().ok_or_else(|| "Select a layer to develop.".to_string())?;
    let layer = st.doc.layer(id).ok_or_else(|| "The selected layer no longer exists.".to_string())?;
    let nephpic_doc::LayerContent::Raster(surface) = &layer.content else {
        return Err(format!("“{}” is not a pixel layer: select a pixel layer, or rasterize this one first.", layer.name));
    };
    let (w, h) = (st.doc.size.width, st.doc.size.height);
    let rect = nephpic_geom::Rect::from_size(nephpic_geom::Size::new(w, h));
    let rgba = if surface.format() == nephpic_color::PixelFormat::RGBA8 {
        surface.to_interleaved(rect)
    } else {
        surface.convert(nephpic_color::PixelFormat::RGBA8).to_interleaved(rect)
    };
    Ok(if max_side > 0 && w.max(h) > max_side { downsample_preview(w, h, &rgba, max_side) } else { (w, h, rgba) })
}

fn downsample_preview(w: u32, h: u32, rgba: &[u8], max_side: u32) -> (u32, u32, Vec<u8>) {
    if w <= max_side && h <= max_side {
        return (w, h, rgba.to_vec());
    }
    let scale = max_side as f32 / w.max(h) as f32;
    let nw = ((w as f32 * scale).round() as u32).max(1);
    let nh = ((h as f32 * scale).round() as u32).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        let sy = ((y as u64 * h as u64) / nh as u64).min((h - 1) as u64) as u32;
        for x in 0..nw {
            let sx = ((x as u64 * w as u64) / nw as u64).min((w - 1) as u64) as u32;
            let s = ((sy * w + sx) * 4) as usize;
            let d = ((y * nw + x) * 4) as usize;
            out[d..d + 4].copy_from_slice(&rgba[s..s + 4]);
        }
    }
    (nw, nh, out)
}

/// Develops the selected layer at full size and puts the result back into that layer (one undoable step). A
/// selection limits the change to the selected pixels.
fn commit_raw_to_active_doc(app: &mut NephpicApp) -> Result<String, String> {
    let params = app.ui.raw_developer.params.clone();
    let (w, h, src) = layer_rgba(app, 0)?;
    let (mut out, _, _, _) = process_raw_rgba(&src, w, h, &params);
    let st = app.session.active_mut().ok_or_else(|| "No document is open.".to_string())?;
    let id = st.active_layer().ok_or_else(|| "Select a layer to develop.".to_string())?;
    if let Some(sel) = &st.doc.selection {
        for y in 0..h {
            for x in 0..w {
                let k = sel.sample_channel(x as i32, y as i32, 0).clamp(0.0, 1.0);
                if k >= 1.0 {
                    continue;
                }
                let i = ((y * w + x) * 4) as usize;
                for c in 0..4 {
                    out[i + c] = (src[i + c] as f32 * (1.0 - k) + out[i + c] as f32 * k).round() as u8;
                }
            }
        }
    }
    let before = Arc::clone(&st.doc);
    let rect = nephpic_geom::Rect::from_size(nephpic_geom::Size::new(w, h));
    let developed = nephpic_raster::Surface::from_interleaved(nephpic_color::PixelFormat::RGBA8, rect, &out);
    let doc = Arc::make_mut(st.doc_mut());
    let layer = doc.layer_mut(id).ok_or_else(|| "The selected layer no longer exists.".to_string())?;
    let name = layer.name.clone();
    let nephpic_doc::LayerContent::Raster(surface) = &mut layer.content else {
        return Err(format!("“{name}” is not a pixel layer."));
    };
    let format = surface.format();
    *surface = if format == nephpic_color::PixelFormat::RGBA8 { developed } else { developed.convert(format) };
    st.history.record("RAW Developer", before, Default::default());
    st.record_unknown_damage();
    let msg = format!("Developed “{name}” with the RAW Developer.");
    app.ui.status = msg.clone();
    app.ui.status_error = false;
    Ok(msg)
}

/// Show the full Camera Raw / RAW Developer Studio window (Images 1–12).
pub fn show_window(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.raw_developer.open {
        return;
    }

    let t = crate::theme::Tokens::get(ctx);
    let screen = ctx.content_rect().size();
    let win_w = (screen.x * 0.9).clamp(760.0, 1400.0).min(screen.x - 16.0);
    let win_h = (screen.y * 0.86).clamp(520.0, 900.0).min(screen.y - 32.0);
    if let Some(done) = crate::raw_lens_blur::poll_subject_detection(ctx) {
        app.ui.raw_developer.lens_detecting = false;
        match done {
            Ok(mask) => {
                app.ui.raw_developer.params.subject_mask = crate::raw_lens_blur::MaskHandle(Some(Arc::new(mask)));
                app.ui.raw_developer.status = "Subject selected: Lens Blur keeps it sharp.".to_string();
            }
            Err(e) => app.ui.raw_developer.status = format!("Couldn't select the subject ({e}). Lens Blur focuses on the centre."),
        }
    }
    finish_segmentations(app, ctx);
    let preview = ensure_preview_cache(app, ctx);
    if preview.is_none()
        && app.ui.raw_developer.active_batch_idx == 0
        && let Err(e) = layer_rgba(app, 64)
    {
        app.ui.raw_developer.status = e;
    }
    if std::mem::take(&mut app.ui.raw_developer.lens_detect_requested)
        && !crate::raw_lens_blur::detecting(ctx)
        && let Some(pv) = preview.as_ref()
    {
        app.ui.raw_developer.lens_detecting = true;
        app.ui.raw_developer.status = "Detecting the subject…".to_string();
        crate::raw_lens_blur::start_subject_detection(ctx, pv.source_w, pv.source_h, pv.source_rgba.clone());
    }
    let thumbs = filmstrip_thumbnails(app, ctx);
    let segmenting = raw_tools::segmentations_running(ctx);

    let mut open = app.ui.raw_developer.open;
    let mut apply_ok = false;
    let mut cancel = false;
    let mut add_batch_images = false;
    let mut batch_export = false;
    let mut ai_auto_grade = false;

    egui::Window::new("RAW Developer Studio")
        .id(egui::Id::unique("nephclick_raw_developer_studio"))
        .open(&mut open)
        .movable(true)
        .resizable(true)
        .default_size(Vec2::new(win_w, win_h))
        .min_size(Vec2::new(720.0, 480.0))
        .max_size(Vec2::new((screen.x - 16.0).max(720.0), (screen.y - 32.0).max(480.0)))
        .frame(
            egui::Frame::NONE
                .fill(t.chrome)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ctx, |ui| crate::input_shield::fixed_body(ui, |ui| {
            let st = &mut app.ui.raw_developer;
            let full_w = ui.available_width();
            let right_w = if full_w < 1000.0 { 280.0 } else { 320.0 };
            let rail_w = 38.0;
            let canvas_w = (full_w - right_w - rail_w - 20.0).max(240.0);
            let bottom_h = 150.0;
            let main_h = (ui.available_height() - bottom_h).max(220.0);

            ui.horizontal_top(|ui| {
                // ---- Left: live preview, where the tabs' tools act ----
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(canvas_w, main_h), Sense::click_and_drag());
                ui.painter().rect_filled(rect, CornerRadius::same(8), t.canvas);
                if let Some(cache) = &preview {
                    let scale = (rect.width() / cache.source_w as f32).min(rect.height() / cache.source_h as f32) * (st.zoom_pct / 100.0);
                    let sz = Vec2::new(cache.source_w as f32 * scale, cache.source_h as f32 * scale);
                    let img_rect = Rect::from_center_size(rect.center(), sz);
                    let clipped = ui.painter().with_clip_rect(rect);
                    if st.split_before_after {
                        let mid_x = img_rect.center().x;
                        let left_r = Rect::from_min_max(img_rect.min, Pos2::new(mid_x, img_rect.bottom()));
                        let right_r = Rect::from_min_max(Pos2::new(mid_x, img_rect.top()), img_rect.max);
                        clipped.image(cache.before_tex.id(), left_r, Rect::from_min_max(Pos2::ZERO, Pos2::new(0.5, 1.0)), Color32::WHITE);
                        clipped.image(cache.after_tex.id(), right_r, Rect::from_min_max(Pos2::new(0.5, 0.0), Pos2::new(1.0, 1.0)), Color32::WHITE);
                        clipped.line_segment([Pos2::new(mid_x, img_rect.top()), Pos2::new(mid_x, img_rect.bottom())], Stroke::new(2.0, Color32::WHITE));
                    } else {
                        clipped.image(cache.after_tex.id(), img_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                    }
                    preview_tools(ui, &t, st, cache, rect, img_rect, &resp);
                } else {
                    let msg = if st.status.is_empty() { "Select a pixel layer, or add images below".to_string() } else { st.status.clone() };
                    ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, msg, FontId::proportional(13.0), t.text_dim);
                }

                ui.add_space(6.0);

                // ---- Middle-right: histogram + the active tab's controls ----
                ui.allocate_ui_with_layout(Vec2::new(right_w, main_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.set_width(right_w);
                    if let Some(cache) = &preview {
                        draw_rgb_histogram(ui, &t, right_w - 4.0, 74.0, &cache.hist_r, &cache.hist_g, &cache.hist_b);
                    }
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().id_salt("raw_dev_controls_scroll").auto_shrink([false, false]).max_height(main_h - 86.0).show(ui, |ui| {
                        ui.set_width(right_w - 14.0);
                        match st.rail_tab {
                            RawRailTab::Edit => draw_edit_tab(ui, &t, st, preview.as_ref(), &mut ai_auto_grade),
                            RawRailTab::Geometry => draw_geometry_tab(ui, &t, st),
                            RawRailTab::Remove => draw_remove_tab(ui, &t, st, segmenting),
                            RawRailTab::Masking => draw_masking_tab(ui, &t, st, segmenting),
                            RawRailTab::RedEye => draw_red_eye_tab(ui, &t, st),
                            RawRailTab::Presets => draw_presets_tab(ui, &t, st),
                        }
                    });
                });

                ui.add_space(4.0);

                // ---- Far-right vertical tool rail ----
                ui.allocate_ui_with_layout(Vec2::new(rail_w, main_h), egui::Layout::top_down(egui::Align::Center), |ui| {
                    for (tab, glyph, tip) in [
                        (RawRailTab::Edit, "≡", "Edit (Light, Color, Curve, Mixer, Grading, Detail, Lens Blur, Calibration)"),
                        (RawRailTab::Geometry, "⬚", "Geometry & Upright perspective correction"),
                        (RawRailTab::Remove, "✚", "Remove & Distraction Removal"),
                        (RawRailTab::Masking, "◎", "Masks (Subject, Sky, Background, Objects, People, Brush, Gradients, Ranges)"),
                        (RawRailTab::RedEye, "◉", "Red Eye Removal"),
                        (RawRailTab::Presets, "◒", "Presets & User Presets"),
                    ] {
                        let active = st.rail_tab == tab;
                        let bg = if active { t.accent } else { t.card };
                        let fg = if active { Color32::WHITE } else { t.icon };
                        let btn = egui::Button::new(RichText::new(glyph).size(15.0).color(fg))
                            .fill(bg)
                            .stroke(Stroke::new(1.0, t.card_border))
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::splat(32.0));
                        if ui.add(btn).on_hover_text(tip).clicked() {
                            st.rail_tab = tab;
                            st.drag_from = None;
                        }
                        ui.add_space(4.0);
                    }
                });
            });

            ui.add_space(6.0);
            ui.separator();

            // ---- Filmstrip: thumbnails with captions; files can be taken out again ----
            let mut switch_to: Option<usize> = None;
            let mut remove_item: Option<usize> = None;
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    if ui.button("+ Add Images…").on_hover_text("Load more images to edit in batch").clicked() {
                        add_batch_images = true;
                    }
                    if st.batch.len() > 1 {
                        if ui.button("Sync to All").on_hover_text("Copy the current settings to every image (spots, eyes and masks stay with their image)").clicked() {
                            let cur = st.params.clone();
                            for b in &mut st.batch {
                                let own = b.params.clone();
                                b.params = cur.clone();
                                b.params.keep_image_specific(&own);
                            }
                            st.status = format!("Synced settings to all {} images.", st.batch.len());
                        }
                        if ui.button("Batch Export…").clicked() {
                            batch_export = true;
                        }
                    }
                });
                egui::ScrollArea::horizontal().id_salt("raw_dev_filmstrip").max_height(92.0).auto_shrink([false, true]).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        for (i, item) in st.batch.iter().enumerate() {
                            let active = st.active_batch_idx == i;
                            let (tile, tile_resp) = ui.allocate_exact_size(Vec2::new(96.0, 84.0), Sense::click());
                            let img_r = Rect::from_min_size(tile.min + Vec2::new(4.0, 4.0), Vec2::new(88.0, 58.0));
                            ui.painter().rect_filled(tile, CornerRadius::same(8), if active { t.accent_soft } else { t.field });
                            ui.painter().rect_stroke(tile, CornerRadius::same(8), Stroke::new(if active { 2.0 } else { 1.0 }, if active { t.accent } else { t.card_border }), StrokeKind::Inside);
                            if let Some(Some(tex)) = thumbs.get(i) {
                                let ts = tex.size_vec2();
                                let k = (img_r.width() / ts.x).min(img_r.height() / ts.y);
                                ui.painter().image(tex.id(), Rect::from_center_size(img_r.center(), ts * k), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                            } else {
                                ui.painter().rect_filled(img_r, CornerRadius::same(4), t.canvas);
                            }
                            let caption = egui::WidgetText::from(RichText::new(&item.name).size(10.5).color(if active { t.text } else { t.text_dim }));
                            let galley = caption.into_galley(ui, Some(egui::TextWrapMode::Truncate), tile.width() - 8.0, egui::TextStyle::Body);
                            ui.painter().galley(Pos2::new(tile.left() + 4.0, img_r.bottom() + 3.0), galley, t.text);
                            let mut closed = false;
                            if item.path.is_some() {
                                let x_r = Rect::from_center_size(Pos2::new(img_r.right() - 7.0, img_r.top() + 7.0), Vec2::splat(16.0));
                                let x_resp = ui.interact(x_r, ui.scope_id().with(("raw_film_close", i)), Sense::click());
                                ui.painter().circle_filled(x_r.center(), 7.5, if x_resp.hovered() { t.danger } else { Color32::from_black_alpha(150) });
                                let c = x_r.center();
                                let s2 = Stroke::new(1.4, Color32::WHITE);
                                ui.painter().line_segment([c + Vec2::new(-3.0, -3.0), c + Vec2::new(3.0, 3.0)], s2);
                                ui.painter().line_segment([c + Vec2::new(3.0, -3.0), c + Vec2::new(-3.0, 3.0)], s2);
                                if x_resp.on_hover_text("Remove from the filmstrip").clicked() {
                                    remove_item = Some(i);
                                    closed = true;
                                }
                            }
                            if !closed && tile_resp.on_hover_text(&item.name).clicked() {
                                switch_to = Some(i);
                            }
                        }
                    });
                });
            });
            if let Some(i) = switch_to.filter(|i| *i != st.active_batch_idx) {
                if let Some(cur) = st.batch.get_mut(st.active_batch_idx) {
                    cur.params = st.params.clone();
                }
                st.active_batch_idx = i;
                st.params = st.batch[i].params.clone();
                st.selected_mask = None;
            }
            if let Some(i) = remove_item {
                if let Some(cur) = st.batch.get_mut(st.active_batch_idx) {
                    cur.params = st.params.clone();
                }
                st.batch.remove(i);
                ui.ctx().data_mut(|d| d.remove::<RawPreviewCache>(raw_preview_cache_id()));
                if st.active_batch_idx >= i && st.active_batch_idx > 0 {
                    st.active_batch_idx -= usize::from(st.active_batch_idx > i || st.active_batch_idx >= st.batch.len());
                }
                st.active_batch_idx = st.active_batch_idx.min(st.batch.len().saturating_sub(1));
                if let Some(b) = st.batch.get(st.active_batch_idx) {
                    st.params = b.params.clone();
                }
                st.selected_mask = None;
            }

            ui.horizontal(|ui| {
                ui.label(RichText::new("Zoom:").size(11.5).color(t.text_dim));
                ui.add(egui::DragValue::new(&mut st.zoom_pct).range(25.0..=300.0).suffix("%"));
                if ui.selectable_label(st.split_before_after, "◧ Before / After").clicked() {
                    st.split_before_after = !st.split_before_after;
                }
                let busy = segmenting > 0 || st.lens_detecting;
                if busy {
                    ui.add(egui::Spinner::new().size(12.0));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("OK").size(12.5).strong().color(t.primary_text)).fill(t.primary_bg).corner_radius(CornerRadius::same(12)).min_size(Vec2::new(76.0, 28.0)))
                        .on_hover_text("Develop the selected layer and close")
                        .clicked()
                    {
                        apply_ok = true;
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("Cancel").size(12.5).color(t.text)).fill(t.field).stroke(Stroke::new(1.0, t.card_border)).corner_radius(CornerRadius::same(12)).min_size(Vec2::new(76.0, 28.0)))
                        .clicked()
                    {
                        cancel = true;
                    }
                    if ui.button("Reset").clicked() {
                        st.params = RawDevelopParams::default();
                        st.selected_mask = None;
                    }
                    if !st.status.is_empty() {
                        ui.add(egui::Label::new(RichText::new(&st.status).size(11.5).color(t.accent_text)).truncate());
                    }
                });
            });
        }));

    app.ui.raw_developer.open = open && !cancel && !apply_ok;

    run_pending(app, ctx, preview.as_ref());

    if ai_auto_grade {
        app.ui.raw_developer.params.exposure = 0.25;
        app.ui.raw_developer.params.contrast = 18.0;
        app.ui.raw_developer.params.highlights = -20.0;
        app.ui.raw_developer.params.shadows = 20.0;
        app.ui.raw_developer.params.vibrance = 22.0;
        app.ui.raw_developer.params.clarity = 12.0;
        app.ui.raw_developer.status = "Applied AI Auto-Grade balance.".to_string();
    }

    if add_batch_images {
        #[cfg(target_os = "macos")]
        if let Ok(out) = std::process::Command::new("osascript")
            .args([
                "-e",
                "set fs to choose file with prompt \"Select Images for Batch RAW Develop\" with multiple selections allowed\nset out to \"\"\nrepeat with f in fs\nset out to out & (POSIX path of f) & linefeed\nend repeat\nreturn out",
            ])
            .output()
            && out.status.success()
        {
            for line in String::from_utf8_lossy(&out.stdout).lines() {
                let p = PathBuf::from(line.trim());
                if p.is_file() {
                    let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("Image").to_string();
                    let mut params = app.ui.raw_developer.params.clone();
                    params.keep_image_specific(&RawDevelopParams::default());
                    app.ui.raw_developer.batch.push(BatchImageItem { path: Some(p), name, params, selected: true });
                }
            }
        }
    }

    if batch_export {
        #[cfg(target_os = "macos")]
        if let Ok(out) = std::process::Command::new("osascript")
            .args(["-e", "POSIX path of (choose folder with prompt \"Choose Output Folder for Batch Export\")"])
            .output()
            && out.status.success()
        {
            if let Some(cur) = app.ui.raw_developer.batch.get_mut(app.ui.raw_developer.active_batch_idx) {
                cur.params = app.ui.raw_developer.params.clone();
            }
            let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            let mut exported = 0usize;
            for item in &app.ui.raw_developer.batch {
                if let Some(src_path) = &item.path
                    && let Ok(bytes) = std::fs::read(src_path)
                    && let Ok(dec) = nephpic_codecs::decode(&bytes)
                {
                    let rgba = dec.convert(nephpic_codecs::ChannelLayout::Rgba, nephpic_codecs::SampleType::U8);
                    let (proc_rgba, _, _, _) = process_raw_rgba(rgba.data(), rgba.width(), rgba.height(), &item.params);
                    if let Ok(img) = nephpic_codecs::Image::from_u8(rgba.width(), rgba.height(), nephpic_codecs::ChannelLayout::Rgba, proc_rgba)
                        && let Ok(png) = nephpic_codecs::encode(&img, nephpic_codecs::Format::Png, &Default::default())
                    {
                        let stem = src_path.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
                        let _ = std::fs::write(dir.join(format!("{stem}-developed.png")), png);
                        exported += 1;
                    }
                }
            }
            app.ui.raw_developer.status = format!("Batch exported {exported} developed PNG(s) to {}", dir.display());
        }
    }

    if apply_ok {
        let on_document = app.ui.raw_developer.active_batch_idx == 0;
        let res = if on_document { commit_raw_to_active_doc(app) } else { Err("OK develops the document's selected layer: select its thumbnail first, or use Batch Export for files.".to_string()) };
        if let Err(e) = res {
            app.ui.raw_developer.open = true;
            app.ui.raw_developer.status = e.clone();
            app.ui.status = e;
            app.ui.status_error = true;
        }
    }
}

/// The filmstrip's thumbnails, made once per image and kept.
fn filmstrip_thumbnails(app: &NephpicApp, ctx: &egui::Context) -> Vec<Option<egui::TextureHandle>> {
    let layer = app.session.active().and_then(|s| s.active_layer());
    app.ui
        .raw_developer
        .batch
        .iter()
        .map(|item| {
            let key = egui::Id::unique(("nephpic.raw-developer.thumb", item.path.clone(), if item.path.is_none() { layer.map(|l| format!("{l:?}")) } else { None }));
            if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
                return Some(tex);
            }
            let (w, h, rgba) = match &item.path {
                Some(p) => {
                    let bytes = std::fs::read(p).ok()?;
                    let dec = nephpic_codecs::decode(&bytes).ok()?;
                    let rgba = dec.convert(nephpic_codecs::ChannelLayout::Rgba, nephpic_codecs::SampleType::U8);
                    downsample_preview(rgba.width(), rgba.height(), rgba.data(), 160)
                }
                None => layer_rgba(app, 160).ok()?,
            };
            let tex = ctx.load_texture(format!("raw-thumb-{key:?}"), egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba), egui::TextureOptions::LINEAR);
            ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
            Some(tex)
        })
        .collect()
}

/// How the preview maps to the picture: screen points, normalized output coordinates and source coordinates.
struct PreviewMap {
    geo: raw_tools::Geo,
    pw: u32,
    ph: u32,
    img_rect: Rect,
    long: f32,
}

impl PreviewMap {
    fn to_norm(&self, pos: Pos2) -> [f32; 2] {
        [(pos.x - self.img_rect.min.x) / self.img_rect.width(), (pos.y - self.img_rect.min.y) / self.img_rect.height()]
    }
    fn to_src(&self, n: [f32; 2]) -> Option<(f32, f32)> {
        raw_tools::source_point(&self.geo, self.pw, self.ph, n[0], n[1])
    }
    fn src_to_screen(&self, u: f32, v: f32) -> Option<Pos2> {
        raw_tools::output_point(&self.geo, self.pw, self.ph, u, v).map(|(x, y)| Pos2::new(self.img_rect.min.x + x * self.img_rect.width(), self.img_rect.min.y + y * self.img_rect.height()))
    }
    fn norm_to_screen(&self, n: [f32; 2]) -> Pos2 {
        Pos2::new(self.img_rect.min.x + n[0] * self.img_rect.width(), self.img_rect.min.y + n[1] * self.img_rect.height())
    }
}

/// What every preview tool gets.
struct ToolCx<'a> {
    t: &'a crate::theme::Tokens,
    map: PreviewMap,
    painter: egui::Painter,
    resp: &'a egui::Response,
    hover: Option<Pos2>,
    accent: Stroke,
    white: Stroke,
}

/// The tabs' tools on the preview: guides (Geometry › Guided), healing and removal (Remove), eyes (Red Eye) and mask
/// painting, gradients and picks (Masks), with their on-image markers.
fn preview_tools(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState, cache: &RawPreviewCache, rect: Rect, img_rect: Rect, resp: &egui::Response) {
    let map = PreviewMap { geo: st.params.geo(), pw: cache.source_w, ph: cache.source_h, img_rect, long: img_rect.width().max(img_rect.height()) };
    let cx = ToolCx {
        t,
        hover: resp.hover_pos().filter(|p| img_rect.contains(*p)),
        map,
        painter: ui.painter().with_clip_rect(rect),
        resp,
        accent: Stroke::new(1.6, t.accent),
        white: Stroke::new(1.2, Color32::from_white_alpha(220)),
    };
    match st.rail_tab {
        RawRailTab::Geometry => geometry_tools(&cx, st),
        RawRailTab::Remove => remove_tools(&cx, st),
        RawRailTab::RedEye => red_eye_tools(&cx, st),
        RawRailTab::Masking => mask_tools(ui, &cx, st, cache),
        _ => {}
    }
}

fn geometry_tools(cx: &ToolCx<'_>, st: &mut RawDeveloperState) {
    // A rule-of-thirds grid to judge straightness, and the guides.
    for k in 1..3 {
        let x = cx.map.img_rect.left() + cx.map.img_rect.width() * k as f32 / 3.0;
        let y = cx.map.img_rect.top() + cx.map.img_rect.height() * k as f32 / 3.0;
        cx.painter.line_segment([Pos2::new(x, cx.map.img_rect.top()), Pos2::new(x, cx.map.img_rect.bottom())], Stroke::new(1.0, Color32::from_white_alpha(70)));
        cx.painter.line_segment([Pos2::new(cx.map.img_rect.left(), y), Pos2::new(cx.map.img_rect.right(), y)], Stroke::new(1.0, Color32::from_white_alpha(70)));
    }
    for g in &st.params.geo_guides {
        if let (Some(a), Some(b)) = (cx.map.src_to_screen(g[0], g[1]), cx.map.src_to_screen(g[2], g[3])) {
            cx.painter.line_segment([a, b], Stroke::new(2.0, cx.t.accent));
            cx.painter.circle_filled(a, 3.5, cx.t.accent);
            cx.painter.circle_filled(b, 3.5, cx.t.accent);
        }
    }
    if st.params.geo_upright == UprightMode::Guided {
        if cx.resp.drag_started()
            && let Some(p) = cx.resp.interact_pointer_pos()
        {
            st.drag_from = Some(cx.map.to_norm(p));
        }
        if let (Some(from), Some(p)) = (st.drag_from, cx.resp.interact_pointer_pos()) {
            let a = cx.map.norm_to_screen(from);
            cx.painter.line_segment([a, p], Stroke::new(2.0, cx.t.accent));
            if cx.resp.drag_stopped() {
                if let (Some(sa), Some(sb)) = (cx.map.to_src(from), cx.map.to_src(cx.map.to_norm(p)))
                    && (a - p).length() > 12.0
                {
                    if st.params.geo_guides.len() >= 4 {
                        st.params.geo_guides.remove(0);
                    }
                    st.params.geo_guides.push([sa.0, sa.1, sb.0, sb.1]);
                    if st.params.geo_guides.len() >= 2 {
                        st.pending.push(Pending::Upright(UprightMode::Guided));
                    } else {
                        st.status = "Draw one more guide along another edge that should be straight.".to_string();
                    }
                }
                st.drag_from = None;
            }
        }
    }
}

fn remove_tools(cx: &ToolCx<'_>, st: &mut RawDeveloperState) {
    for sp in &st.params.remove_spots {
        if let Some(c) = cx.map.src_to_screen(sp.x, sp.y) {
            cx.painter.circle_stroke(c, sp.r * cx.map.long, cx.white);
        }
    }
    let r_norm = st.params.remove_size / 1000.0;
    if let Some(p) = cx.hover {
        if st.remove_tool == RemoveTool::Object {
            cx.painter.circle_stroke(p, 9.0, cx.accent);
            cx.painter.line_segment([p - Vec2::new(14.0, 0.0), p + Vec2::new(14.0, 0.0)], cx.accent);
            cx.painter.line_segment([p - Vec2::new(0.0, 14.0), p + Vec2::new(0.0, 14.0)], cx.accent);
        } else {
            cx.painter.circle_stroke(p, r_norm * cx.map.long, cx.accent);
        }
    }
    if let Some(p) = cx.resp.interact_pointer_pos().filter(|p| cx.map.img_rect.contains(*p)) {
        let n = cx.map.to_norm(p);
        match st.remove_tool {
            RemoveTool::Object => {
                if cx.resp.clicked()
                    && let Some((u, v)) = cx.map.to_src(n)
                {
                    st.pending.push(Pending::ObjectAt { target: raw_tools::JobTarget::Remove, u, v });
                }
            }
            RemoveTool::Heal | RemoveTool::Clone => {
                let place = cx.resp.clicked() || cx.resp.drag_started() || (cx.resp.dragged() && st.last_dab.is_none_or(|d| ((d[0] - n[0]).powi(2) + (d[1] - n[1]).powi(2)).sqrt() * cx.map.long > r_norm * cx.map.long * 1.2));
                if place && let Some((u, v)) = cx.map.to_src(n) {
                    st.params.remove_spots.push(Spot { x: u, y: v, r: r_norm, clone: st.remove_tool == RemoveTool::Clone });
                    st.last_dab = Some(n);
                }
                if cx.resp.drag_stopped() || cx.resp.clicked() {
                    st.last_dab = None;
                }
            }
        }
    }
}

fn red_eye_tools(cx: &ToolCx<'_>, st: &mut RawDeveloperState) {
    for e in &st.params.red_eyes {
        if let Some(c) = cx.map.src_to_screen(e.x, e.y) {
            cx.painter.circle_stroke(c, e.r * cx.map.long * (0.6 + st.params.red_eye_pupil / 100.0 * 0.9), cx.accent);
        }
    }
    if let Some(p) = cx.hover {
        cx.painter.circle_stroke(p, 0.012 * cx.map.long, cx.white);
    }
    if cx.resp.clicked()
        && let Some(p) = cx.resp.interact_pointer_pos()
        && let Some((u, v)) = cx.map.to_src(cx.map.to_norm(p))
    {
        st.params.red_eyes.push(Eye { x: u, y: v, r: 0.012 });
        st.status = format!("{} eye(s) corrected.", st.params.red_eyes.len());
    }
}

fn mask_tools(ui: &egui::Ui, cx: &ToolCx<'_>, st: &mut RawDeveloperState, cache: &RawPreviewCache) {
    let Some(mi) = st.selected_mask.filter(|i| *i < st.params.masks.len()) else { return };
    let kind = st.params.masks[mi].kind;
    match kind {
        MaskKind::Linear | MaskKind::Radial => {
            let m = &st.params.masks[mi];
            if let (Some(a), Some(b)) = (cx.map.src_to_screen(m.a[0], m.a[1]), cx.map.src_to_screen(m.b[0], m.b[1])) {
                if kind == MaskKind::Linear {
                    cx.painter.line_segment([a, b], cx.accent);
                    let dir = (b - a).normalized().rot90() * 60.0;
                    cx.painter.line_segment([a - dir, a + dir], cx.white);
                    cx.painter.line_segment([b - dir, b + dir], Stroke::new(1.0, Color32::from_white_alpha(120)));
                } else {
                    let r = Rect::from_two_pos(Pos2::new(2.0 * a.x - b.x, 2.0 * a.y - b.y), b);
                    cx.painter.add(egui::Shape::ellipse_stroke(a, r.size() * 0.5, cx.accent));
                }
                cx.painter.circle_filled(a, 4.0, cx.t.accent);
                cx.painter.circle_filled(b, 4.0, Color32::WHITE);
            }
            if cx.resp.drag_started()
                && let Some(p) = cx.resp.interact_pointer_pos()
            {
                st.drag_from = Some(cx.map.to_norm(p));
            }
            if let (Some(from), Some(p)) = (st.drag_from, cx.resp.interact_pointer_pos())
                && cx.resp.dragged()
                && let (Some(sa), Some(sb)) = (cx.map.to_src(from), cx.map.to_src(cx.map.to_norm(p)))
            {
                let m = &mut st.params.masks[mi];
                m.a = [sa.0, sa.1];
                m.b = [sb.0, sb.1];
            }
            if cx.resp.drag_stopped() {
                st.drag_from = None;
            }
        }
        MaskKind::Brush => {
            let r_norm = st.mask_brush / 100.0;
            if let Some(p) = cx.hover {
                cx.painter.circle_stroke(p, r_norm * cx.map.long, cx.accent);
            }
            if let Some(p) = cx.resp.interact_pointer_pos().filter(|p| cx.map.img_rect.contains(*p)) {
                let n = cx.map.to_norm(p);
                let place = cx.resp.clicked() || cx.resp.drag_started() || (cx.resp.dragged() && st.last_dab.is_none_or(|d| ((d[0] - n[0]).powi(2) + (d[1] - n[1]).powi(2)).sqrt() > r_norm * 0.35));
                if place && let Some((u, v)) = cx.map.to_src(n) {
                    let erase = ui.input(|i| i.modifiers.alt);
                    st.params.masks[mi].brush.push([u, v, r_norm, if erase { -1.0 } else { 1.0 }]);
                    st.last_dab = Some(n);
                }
                if cx.resp.drag_stopped() || cx.resp.clicked() {
                    st.last_dab = None;
                }
            }
        }
        MaskKind::ColorRange => {
            if cx.resp.clicked()
                && let Some(p) = cx.resp.interact_pointer_pos()
                && let Some((u, v)) = cx.map.to_src(cx.map.to_norm(p))
            {
                let x = ((u * cx.map.pw as f32) as u32).min(cx.map.pw.saturating_sub(1));
                let y = ((v * cx.map.ph as f32) as u32).min(cx.map.ph.saturating_sub(1));
                let i = ((y * cx.map.pw + x) * 4) as usize;
                if let Some(px) = cache.retouched.get(i..i + 3) {
                    st.params.masks[mi].color = [px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0];
                    st.status = "Picked the colour for the Color Range mask.".to_string();
                }
            }
        }
        MaskKind::Object => {
            if let Some(p) = cx.hover {
                cx.painter.circle_stroke(p, 9.0, cx.accent);
            }
            if cx.resp.clicked()
                && let Some(p) = cx.resp.interact_pointer_pos()
                && let Some((u, v)) = cx.map.to_src(cx.map.to_norm(p))
            {
                let id = st.params.masks[mi].id;
                st.params.masks[mi].a = [u, v];
                st.pending.push(Pending::ObjectAt { target: raw_tools::JobTarget::Mask(id), u, v });
            }
        }
        _ => {}
    }
}

/// Carries out the tabs' requests on the preview's pixels.
fn run_pending(app: &mut NephpicApp, ctx: &egui::Context, preview: Option<&RawPreviewCache>) {
    let pending = std::mem::take(&mut app.ui.raw_developer.pending);
    if pending.is_empty() {
        return;
    }
    let Some(pv) = preview else {
        app.ui.raw_developer.status = "Nothing to work on: select a pixel layer first.".to_string();
        return;
    };
    for action in pending {
        let st = &mut app.ui.raw_developer;
        match action {
            Pending::Upright(mode) => st.status = apply_upright(&mut st.params, mode, &pv.source_rgba, pv.source_w, pv.source_h),
            Pending::DetectSpots { blemishes } => {
                let found = raw_tools::detect_spots(&pv.source_rgba, pv.source_w, pv.source_h, blemishes);
                st.status = if found.is_empty() {
                    format!("No {} found.", if blemishes { "blemishes" } else { "dust spots" })
                } else {
                    format!("Healed {} {}.", found.len(), if blemishes { "blemish(es)" } else { "dust spot(s)" })
                };
                st.params.remove_spots.extend(found);
            }
            Pending::DetectRedEyes => {
                let eyes = raw_tools::detect_red_eyes(&pv.source_rgba, pv.source_w, pv.source_h);
                st.status = if eyes.is_empty() { "No red eyes found: click each pupil in the preview instead.".to_string() } else { format!("Found and corrected {} red eye(s).", eyes.len()) };
                st.params.red_eyes = eyes;
            }
            Pending::Segment(id) => {
                let Some(mask) = st.params.masks.iter_mut().find(|m| m.id == id) else { continue };
                if mask.kind == MaskKind::Sky {
                    match raw_tools::sky_mask(&pv.source_rgba, pv.source_w, pv.source_h) {
                        Ok(m) => {
                            mask.seg = MaskHandle(Some(Arc::new(m)));
                            st.status = "Sky selected.".to_string();
                        }
                        Err(e) => st.status = e,
                    }
                } else {
                    raw_tools::spawn_segmentation(ctx, raw_tools::JobTarget::Mask(id), pv.source_w, pv.source_h, pv.source_rgba.clone(), None);
                    st.status = format!("Selecting the {}…", mask.kind.label().to_lowercase());
                }
            }
            Pending::ObjectAt { target, u, v } => {
                raw_tools::spawn_segmentation(ctx, target, pv.source_w, pv.source_h, pv.source_rgba.clone(), Some((u, v)));
                st.status = "Selecting what you clicked…".to_string();
            }
        }
    }
}

/// Upright `mode` on `params` from the lines of `rgba` (or the drawn guides); returns the status to show.
fn apply_upright(params: &mut RawDevelopParams, mode: UprightMode, rgba: &[u8], w: u32, h: u32) -> String {
    params.geo_upright = mode;
    if mode == UprightMode::Off {
        params.geo_rotate = 0.0;
        params.geo_vertical = 0.0;
        params.geo_horizontal = 0.0;
        params.geo_scale = 100.0;
        return "Upright off.".to_string();
    }
    let lines = if mode == UprightMode::Guided {
        params.geo_guides.iter().map(|g| raw_tools::guide_seg(*g, w, h)).collect()
    } else {
        raw_tools::detect_lines(rgba, w, h)
    };
    let Some(x) = raw_tools::solve_upright(mode, &lines) else {
        return if mode == UprightMode::Guided {
            "Draw at least two guides along edges that should be straight.".to_string()
        } else {
            "No straight lines were found to correct from: try Guided and draw the lines.".to_string()
        };
    };
    params.geo_rotate = (x[0] * 100.0).round() / 100.0;
    params.geo_vertical = x[1].round();
    params.geo_horizontal = x[2].round();
    params.geo_scale = 100.0;
    if params.geo_constrain {
        params.geo_scale = raw_tools::constrain_scale(&params.geo(), w, h);
    }
    format!(
        "Upright {}: rotate {:.1}°, vertical {:.0}, horizontal {:.0} (from {} line{}).",
        mode.label(),
        params.geo_rotate,
        params.geo_vertical,
        params.geo_horizontal,
        lines.len(),
        if lines.len() == 1 { "" } else { "s" }
    )
}

/// Takes in finished on-device segmentations: a mask's selection, or a person or object to remove.
fn finish_segmentations(app: &mut NephpicApp, ctx: &egui::Context) {
    for (target, res) in raw_tools::poll_segmentation(ctx) {
        let st = &mut app.ui.raw_developer;
        match (target, res) {
            (raw_tools::JobTarget::Mask(id), Ok(m)) => {
                if let Some(mask) = st.params.masks.iter_mut().find(|mm| mm.id == id) {
                    mask.seg = MaskHandle(Some(Arc::new(m)));
                    st.status = format!("{} selected: adjust it with the sliders.", mask.kind.label());
                }
            }
            (raw_tools::JobTarget::Remove, Ok(m)) => {
                st.params.remove_regions.push(MaskHandle(Some(Arc::new(m))));
                st.status = "Removed it and filled the area from its surroundings.".to_string();
            }
            (_, Err(e)) => st.status = format!("Couldn't select it: {e}"),
        }
    }
}

fn draw_rgb_histogram(ui: &mut egui::Ui, t: &crate::theme::Tokens, w: f32, h: f32, hr: &[u32; 64], hg: &[u32; 64], hb: &[u32; 64]) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), t.histogram_bg);
    ui.painter().rect_stroke(rect, CornerRadius::same(6), Stroke::new(1.0, t.card_border), StrokeKind::Inside);
    let max_v = hr.iter().chain(hg.iter()).chain(hb.iter()).copied().max().unwrap_or(1).max(1) as f32;
    let bw = rect.width() / 64.0;
    for (bins, col) in [(hr, Color32::from_rgba_unmultiplied(235, 70, 70, 140)), (hg, Color32::from_rgba_unmultiplied(70, 200, 95, 140)), (hb, Color32::from_rgba_unmultiplied(75, 140, 245, 140))] {
        let mut pts = Vec::with_capacity(64);
        for (i, &v) in bins.iter().enumerate() {
            let x = rect.left() + (i as f32 + 0.5) * bw;
            let y = rect.bottom() - (v as f32 / max_v) * (rect.height() - 6.0);
            pts.push(Pos2::new(x, y));
        }
        ui.painter().add(egui::Shape::line(pts, Stroke::new(1.5, col)));
    }
}

fn slider_row(ui: &mut egui::Ui, label: &str, val: &mut f32, range: std::ops::RangeInclusive<f32>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(11.5));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let span = (*range.end() - *range.start()).abs();
            ui.add(egui::DragValue::new(val).range(range.clone()).speed((span / 200.0).max(0.001)));
        });
    });
    full_width_slider(ui, val, range);
}

/// A slider that spans the panel's whole width (egui sizes sliders by `slider_width`, not the space left).
fn full_width_slider(ui: &mut egui::Ui, val: &mut f32, range: std::ops::RangeInclusive<f32>) -> egui::Response {
    let w = (ui.available_width() - 2.0).max(60.0);
    ui.spacing_mut().slider_width = w;
    ui.add_sized([w, 18.0], egui::Slider::new(val, range).show_value(false))
}

fn draw_edit_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState, preview: Option<&RawPreviewCache>, ai_auto_grade: &mut bool) {
    // Top Edit bar: Auto | B&W | HDR | ✦ AI Grade (Img 1)
    ui.horizontal(|ui| {
        ui.label(RichText::new("Edit").size(13.0).strong().color(t.text));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.selectable_label(st.params.hdr, "HDR").clicked() {
                st.params.hdr = !st.params.hdr;
            }
            if ui.selectable_label(st.params.bw, "B&W").clicked() {
                st.params.bw = !st.params.bw;
            }
            if ui.button("Auto").clicked() {
                *ai_auto_grade = true;
            }
        });
    });
    ui.add_space(4.0);

    // 1. Light (Img 1)
    egui::CollapsingHeader::new("Light").default_open(true).show(ui, |ui| {
        slider_row(ui, "Exposure", &mut st.params.exposure, -4.0..=4.0);
        slider_row(ui, "Contrast", &mut st.params.contrast, -100.0..=100.0);
        slider_row(ui, "Highlights", &mut st.params.highlights, -100.0..=100.0);
        slider_row(ui, "Shadows", &mut st.params.shadows, -100.0..=100.0);
        slider_row(ui, "Whites", &mut st.params.whites, -100.0..=100.0);
        slider_row(ui, "Blacks", &mut st.params.blacks, -100.0..=100.0);
    });

    // 2. Color (Img 1)
    egui::CollapsingHeader::new("Color").default_open(false).show(ui, |ui| {
        slider_row(ui, "Temperature", &mut st.params.temp, -100.0..=100.0);
        slider_row(ui, "Tint", &mut st.params.tint, -100.0..=100.0);
        slider_row(ui, "Vibrance", &mut st.params.vibrance, -100.0..=100.0);
        slider_row(ui, "Saturation", &mut st.params.saturation, -100.0..=100.0);
    });

    // 3. Effects (Img 1)
    egui::CollapsingHeader::new("Effects").default_open(false).show(ui, |ui| {
        slider_row(ui, "Texture", &mut st.params.texture, -100.0..=100.0);
        slider_row(ui, "Clarity", &mut st.params.clarity, -100.0..=100.0);
        slider_row(ui, "Dehaze", &mut st.params.dehaze, -100.0..=100.0);
        slider_row(ui, "Vignette", &mut st.params.vignette, -100.0..=100.0);
        slider_row(ui, "Grain", &mut st.params.grain, 0.0..=100.0);
    });

    // 4. Curve (Img 2)
    egui::CollapsingHeader::new("Curve").default_open(false).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Adjust").size(11.5).color(t.text_dim));
            for (ch, lbl, col) in [
                (CurveChannel::Rgb, "○", Color32::WHITE),
                (CurveChannel::Red, "●", Color32::from_rgb(230, 65, 65)),
                (CurveChannel::Green, "●", Color32::from_rgb(65, 200, 85)),
                (CurveChannel::Blue, "●", Color32::from_rgb(65, 130, 240)),
            ] {
                let sel = st.curve_channel == ch;
                if ui.add(egui::Button::new(RichText::new(lbl).color(col)).fill(if sel { t.hover } else { Color32::TRANSPARENT })).clicked() {
                    st.curve_channel = ch;
                }
            }
            if ui.button("Reset").clicked() {
                let d = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]];
                match st.curve_channel {
                    CurveChannel::Rgb => st.params.curve_rgb = d,
                    CurveChannel::Red => st.params.curve_r = d,
                    CurveChannel::Green => st.params.curve_g = d,
                    CurveChannel::Blue => st.params.curve_b = d,
                }
            }
        });
        let pts = match st.curve_channel {
            CurveChannel::Rgb => &mut st.params.curve_rgb,
            CurveChannel::Red => &mut st.params.curve_r,
            CurveChannel::Green => &mut st.params.curve_g,
            CurveChannel::Blue => &mut st.params.curve_b,
        };
        let side = (ui.available_width() - 8.0).clamp(160.0, 240.0);
        let (rect, resp) = ui.allocate_exact_size(Vec2::splat(side), Sense::click_and_drag());
        ui.painter().rect_filled(rect, CornerRadius::same(4), t.histogram_bg);
        for g in 1..4 {
            let f = g as f32 / 4.0;
            let x = egui::lerp(rect.left()..=rect.right(), f);
            let y = egui::lerp(rect.top()..=rect.bottom(), f);
            ui.painter().line_segment([Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())], Stroke::new(0.6, t.card_border));
            ui.painter().line_segment([Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)], Stroke::new(0.6, t.card_border));
        }
        if let Some(cache) = preview {
            let max_v = cache.hist_r.iter().copied().max().unwrap_or(1).max(1) as f32;
            let bw = rect.width() / 64.0;
            for (i, &v) in cache.hist_r.iter().enumerate() {
                let bh = (v as f32 / max_v) * rect.height() * 0.75;
                let r = Rect::from_min_max(Pos2::new(rect.left() + i as f32 * bw, rect.bottom() - bh), Pos2::new(rect.left() + (i + 1) as f32 * bw, rect.bottom()));
                ui.painter().rect_filled(r, CornerRadius::ZERO, Color32::from_white_alpha(20));
            }
        }
        if resp.dragged() && let Some(pos) = ui.ctx().pointer_interact_pos() {
            let nx = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
            let ny = (1.0 - (pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
            if let Some((idx, _)) = pts.iter().enumerate().min_by(|a, b| (a.1[0] - nx).abs().total_cmp(&(b.1[0] - nx).abs())) {
                pts[idx][1] = ny;
                if idx > 0 && idx + 1 < pts.len() {
                    pts[idx][0] = nx.clamp(0.05, 0.95);
                }
            }
        }
        let line_pts: Vec<Pos2> = pts.iter().map(|p| Pos2::new(rect.left() + p[0] * rect.width(), rect.bottom() - p[1] * rect.height())).collect();
        let line_col = match st.curve_channel {
            CurveChannel::Rgb => Color32::WHITE,
            CurveChannel::Red => Color32::from_rgb(235, 70, 70),
            CurveChannel::Green => Color32::from_rgb(70, 210, 95),
            CurveChannel::Blue => Color32::from_rgb(75, 140, 245),
        };
        ui.painter().add(egui::Shape::line(line_pts.clone(), Stroke::new(2.0, line_col)));
        for pt in line_pts {
            ui.painter().circle_filled(pt, 4.5, line_col);
        }
    });

    // 5. Color Mixer (Img 3)
    egui::CollapsingHeader::new("Color Mixer").default_open(false).show(ui, |ui| {
        ui.horizontal(|ui| {
            for (m, lbl) in [(MixerSubTab::Hue, "Hue"), (MixerSubTab::Saturation, "Saturation"), (MixerSubTab::Luminance, "Luminance"), (MixerSubTab::All, "All")] {
                if ui.selectable_label(st.mixer_tab == m, lbl).clicked() {
                    st.mixer_tab = m;
                }
            }
        });
        let bands = ["Reds", "Oranges", "Yellows", "Greens", "Aquas", "Blues", "Purples", "Magentas"];
        for (i, name) in bands.iter().enumerate() {
            match st.mixer_tab {
                MixerSubTab::Hue => slider_row(ui, name, &mut st.params.hsl_hue[i], -100.0..=100.0),
                MixerSubTab::Saturation => slider_row(ui, name, &mut st.params.hsl_sat[i], -100.0..=100.0),
                MixerSubTab::Luminance => slider_row(ui, name, &mut st.params.hsl_lum[i], -100.0..=100.0),
                MixerSubTab::All => {
                    slider_row(ui, &format!("{name} H"), &mut st.params.hsl_hue[i], -100.0..=100.0);
                    slider_row(ui, &format!("{name} S"), &mut st.params.hsl_sat[i], -100.0..=100.0);
                }
            }
        }
    });

    // 6. Color Grading (Img 4)
    egui::CollapsingHeader::new("Color Grading").default_open(false).show(ui, |ui| {
        draw_color_wheel(ui, t, "Midtones", &mut st.params.grade_mid);
        ui.horizontal(|ui| {
            ui.vertical(|ui| draw_color_wheel(ui, t, "Shadows", &mut st.params.grade_shd));
            ui.vertical(|ui| draw_color_wheel(ui, t, "Highlights", &mut st.params.grade_hi));
        });
        slider_row(ui, "Blending", &mut st.params.grade_blending, 0.0..=100.0);
        slider_row(ui, "Balance", &mut st.params.grade_balance, -100.0..=100.0);
    });

    // 7. Detail & Optics (Img 5)
    egui::CollapsingHeader::new("Detail").default_open(false).show(ui, |ui| {
        slider_row(ui, "Sharpening", &mut st.params.sharpening, 0.0..=150.0);
        slider_row(ui, "Noise Reduction", &mut st.params.noise_red, 0.0..=100.0);
        slider_row(ui, "Color Noise Reduction", &mut st.params.color_noise, 0.0..=100.0);
    });
    egui::CollapsingHeader::new("Optics").default_open(false).show(ui, |ui| {
        slider_row(ui, "Distortion", &mut st.params.distortion, -100.0..=100.0);
        slider_row(ui, "Vignette", &mut st.params.vignette, -100.0..=100.0);
        slider_row(ui, "Defringe", &mut st.params.defringe, 0.0..=100.0);
    });

    // 8. Lens Blur (Img 6)
    egui::CollapsingHeader::new("Lens Blur").default_open(st.params.lens_blur_on).show(ui, |ui| {
        let was_on = st.params.lens_blur_on;
        ui.checkbox(&mut st.params.lens_blur_on, "Apply");
        if st.params.lens_blur_on && !was_on && st.params.subject_mask.0.is_none() {
            st.lens_detect_requested = true;
        }
        ui.add_enabled_ui(st.params.lens_blur_on, |ui| {
            // Subject: detected with on-device Vision and kept sharp.
            ui.horizontal(|ui| {
                let (label, color) = if st.lens_detecting {
                    ("Detecting subject…".to_string(), t.text_dim)
                } else if st.params.subject_mask.0.is_some() {
                    ("✓ Subject selected".to_string(), Color32::from_rgb(34, 154, 78))
                } else {
                    ("No subject yet (centre focus)".to_string(), t.text_dim)
                };
                ui.label(RichText::new(label).size(11.5).color(color));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if st.params.subject_mask.0.is_some()
                        && ui.small_button("Clear").on_hover_text("Forget the subject and focus on the centre").clicked()
                    {
                        st.params.subject_mask = crate::raw_lens_blur::MaskHandle::default();
                    }
                    let text = if st.params.subject_mask.0.is_some() { "Re-detect" } else { "Select Subject" };
                    if ui.add_enabled(!st.lens_detecting, egui::Button::new(text)).on_hover_text("Find the subject and keep it sharp").clicked() {
                        st.lens_detect_requested = true;
                    }
                });
            });
            ui.add_space(4.0);
            slider_row(ui, "Blur Amount", &mut st.params.lens_blur_amount, 0.0..=100.0);
            ui.label(RichText::new("Blur Type").size(11.5));
            ui.horizontal_wrapped(|ui| {
                for (b, g, name) in [
                    (BokehShape::Circle, "●", "Circle: smooth, natural round bokeh"),
                    (BokehShape::Bubble, "○", "Bubble: bright-edged soap-bubble bokeh"),
                    (BokehShape::FiveBlade, "⬟", "5-Blade: pentagonal aperture bokeh"),
                    (BokehShape::Ring, "◎", "Ring: mirror-lens donut bokeh"),
                    (BokehShape::CatEye, "⬮", "Cat Eye: swirly vintage bokeh toward the edges"),
                ] {
                    if ui.selectable_label(st.params.lens_blur_shape == b, RichText::new(g).size(15.0)).on_hover_text(name).clicked() {
                        st.params.lens_blur_shape = b;
                        st.bokeh_shape = b;
                    }
                }
            });
            slider_row(ui, "Bokeh Boost", &mut st.params.bokeh_boost, 0.0..=100.0);
            slider_row(ui, "Cat Eye", &mut st.params.cat_eye, 0.0..=100.0);
            ui.label(RichText::new("Focal Range (distance from the subject)").size(11.0).color(t.text_dim));
            slider_row(ui, "Focus Near", &mut st.params.focus_near, 0.0..=1.0);
            slider_row(ui, "Focus Far", &mut st.params.focus_far, 0.0..=1.0);
            if st.params.focus_far < st.params.focus_near {
                st.params.focus_far = st.params.focus_near;
            }
            ui.checkbox(&mut st.params.visualize_depth, "Visualize Depth");
        });
    });

    // 9. Calibration (Img 7)
    egui::CollapsingHeader::new("Calibration").default_open(false).show(ui, |ui| {
        ui.label(RichText::new("Process: Version 6 (Current)").size(11.5).color(t.text_dim));
        slider_row(ui, "Shadows Tint", &mut st.params.cal_shadow_tint, -100.0..=100.0);
        ui.label(RichText::new("Red Primary").size(11.5).strong());
        slider_row(ui, "Hue", &mut st.params.cal_red_hue, -100.0..=100.0);
        slider_row(ui, "Saturation", &mut st.params.cal_red_sat, -100.0..=100.0);
        ui.label(RichText::new("Green Primary").size(11.5).strong());
        slider_row(ui, "Hue", &mut st.params.cal_green_hue, -100.0..=100.0);
        slider_row(ui, "Saturation", &mut st.params.cal_green_sat, -100.0..=100.0);
        ui.label(RichText::new("Blue Primary").size(11.5).strong());
        slider_row(ui, "Hue", &mut st.params.cal_blue_hue, -100.0..=100.0);
        slider_row(ui, "Saturation", &mut st.params.cal_blue_sat, -100.0..=100.0);
    });
}

fn draw_color_wheel(ui: &mut egui::Ui, t: &crate::theme::Tokens, label: &str, wheel: &mut [f32; 3]) {
    ui.label(RichText::new(label).size(11.5).strong().color(t.text));
    let radius = 38.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(radius * 2.0 + 4.0), Sense::click_and_drag());
    let center = rect.center();
    // Draw segmented color wheel ring
    for deg in (0..360).step_by(12) {
        let (r, g, b) = hsl_to_rgb_f(deg as f32, 0.85, 0.5);
        let a = (deg as f32).to_radians();
        let p = Pos2::new(center.x + a.cos() * (radius - 6.0), center.y + a.sin() * (radius - 6.0));
        ui.painter().circle_filled(p, 7.0, Color32::from_rgb((r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8));
    }
    ui.painter().circle_filled(center, radius - 12.0, t.field);
    ui.painter().circle_stroke(center, radius, Stroke::new(1.0, t.card_border));

    if (resp.clicked() || resp.dragged()) && let Some(pos) = ui.ctx().pointer_interact_pos() {
        let d = pos - center;
        let dist = (d.length() / radius).clamp(0.0, 1.0);
        let deg = (d.y.atan2(d.x).to_degrees() + 360.0) % 360.0;
        wheel[0] = deg;
        wheel[1] = dist;
    }
    if resp.double_clicked() {
        *wheel = [0.0, 0.0, 0.0];
    }

    let ha = wheel[0].to_radians();
    let dot = Pos2::new(center.x + ha.cos() * wheel[1] * radius, center.y + ha.sin() * wheel[1] * radius);
    ui.painter().circle_filled(dot, 4.5, Color32::WHITE);
    ui.painter().circle_stroke(dot, 4.5, Stroke::new(1.2, Color32::BLACK));

    full_width_slider(ui, &mut wheel[2], -1.0..=1.0);
}

/// A section title of a tab.
fn section(ui: &mut egui::Ui, t: &crate::theme::Tokens, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).size(12.5).strong().color(t.text));
    ui.add_space(2.0);
}

/// A row of equal-width option buttons that fills the panel; returns the index clicked.
fn button_grid(ui: &mut egui::Ui, t: &crate::theme::Tokens, cols: usize, items: &[(&str, &str, bool)]) -> Option<usize> {
    let mut clicked = None;
    let gap = 6.0;
    let w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).floor().max(40.0);
    for (row_i, row) in items.chunks(cols).enumerate() {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for (j, (label, tip, on)) in row.iter().enumerate() {
                let b = egui::Button::new(RichText::new(*label).size(11.5).color(if *on { Color32::WHITE } else { t.text }))
                    .fill(if *on { t.accent } else { t.field })
                    .stroke(Stroke::new(1.0, if *on { t.accent } else { t.card_border }))
                    .corner_radius(CornerRadius::same(8));
                if ui.add_sized([w, 30.0], b).on_hover_text(*tip).clicked() {
                    clicked = Some(row_i * cols + j);
                }
            }
        });
    }
    clicked
}

fn draw_geometry_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState) {
    ui.label(RichText::new("Geometry").size(14.0).strong().color(t.text));
    section(ui, t, "Upright");
    let modes: Vec<(&str, &str, bool)> = UprightMode::ALL.iter().map(|m| (m.label(), m.tip(), st.params.geo_upright == *m)).collect();
    if let Some(i) = button_grid(ui, t, 3, &modes) {
        let mode = UprightMode::ALL[i];
        st.params.geo_upright = mode;
        if mode == UprightMode::Guided {
            st.status = if st.params.geo_guides.len() >= 2 {
                st.pending.push(Pending::Upright(mode));
                "Guided Upright from your guides.".to_string()
            } else {
                "Drag on the photo along 2–4 edges that should be straight (verticals or horizontals).".to_string()
            };
        } else {
            st.pending.push(Pending::Upright(mode));
        }
    }
    ui.checkbox(&mut st.params.geo_constrain, "Constrain crop (no empty corners)").on_hover_text("Scales the corrected photo up just enough to fill the frame");
    if st.params.geo_upright == UprightMode::Guided {
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} of 4 guides drawn", st.params.geo_guides.len())).size(11.5).color(t.text_dim));
            if ui.small_button("Clear guides").clicked() {
                st.params.geo_guides.clear();
                st.pending.push(Pending::Upright(UprightMode::Guided));
            }
        });
    }
    section(ui, t, "Manual Transforms");
    slider_row(ui, "Vertical", &mut st.params.geo_vertical, -100.0..=100.0);
    slider_row(ui, "Horizontal", &mut st.params.geo_horizontal, -100.0..=100.0);
    slider_row(ui, "Rotate", &mut st.params.geo_rotate, -45.0..=45.0);
    slider_row(ui, "Aspect", &mut st.params.geo_aspect, -100.0..=100.0);
    slider_row(ui, "Scale", &mut st.params.geo_scale, 50.0..=200.0);
    slider_row(ui, "Offset X", &mut st.params.geo_offset_x, -100.0..=100.0);
    slider_row(ui, "Offset Y", &mut st.params.geo_offset_y, -100.0..=100.0);
    ui.add_space(4.0);
    if ui.button("Reset Geometry").clicked() {
        let p = &mut st.params;
        (p.geo_rotate, p.geo_vertical, p.geo_horizontal, p.geo_aspect, p.geo_scale, p.geo_offset_x, p.geo_offset_y) = (0.0, 0.0, 0.0, 0.0, 100.0, 0.0, 0.0);
        p.geo_upright = UprightMode::Off;
        p.geo_guides.clear();
    }
}

fn draw_remove_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState, segmenting: usize) {
    ui.label(RichText::new("Remove & Distraction Removal").size(14.0).strong().color(t.text));
    section(ui, t, "Tool");
    let tools = [
        ("Heal", "Click or paint over a spot: it is patched from a matching area and blended in", st.remove_tool == RemoveTool::Heal),
        ("Clone", "Click or paint: copies a matching area as it is", st.remove_tool == RemoveTool::Clone),
        ("Remove Object", "Click a person or object in the preview to remove it", st.remove_tool == RemoveTool::Object),
    ];
    if let Some(i) = button_grid(ui, t, 3, &tools) {
        st.remove_tool = [RemoveTool::Heal, RemoveTool::Clone, RemoveTool::Object][i];
    }
    if st.remove_tool != RemoveTool::Object {
        slider_row(ui, "Brush Size", &mut st.params.remove_size, 2.0..=200.0);
    } else {
        ui.label(RichText::new("Click what to remove in the preview. It is selected on the device and filled from its surroundings.").size(11.0).color(t.text_dim));
    }

    section(ui, t, "Distraction Removal");
    let items = [
        ("Remove Dust", "Finds small dark specks (sensor dust) on smooth areas and heals them", false),
        ("Remove Blemishes", "Finds small spots on skin and heals them", false),
        ("Remove People", "Click each person to remove in the preview", st.remove_tool == RemoveTool::Object),
        ("Clear All", "Undo every heal, clone and removal", false),
    ];
    match button_grid(ui, t, 2, &items) {
        Some(0) => st.pending.push(Pending::DetectSpots { blemishes: false }),
        Some(1) => st.pending.push(Pending::DetectSpots { blemishes: true }),
        Some(2) => {
            st.remove_tool = RemoveTool::Object;
            st.status = "Click each person you want gone in the preview.".to_string();
        }
        Some(3) => {
            st.params.remove_spots.clear();
            st.params.remove_regions.clear();
            st.params.reflections = 0.0;
        }
        _ => {}
    }
    slider_row(ui, "Reduce Reflections & Glare", &mut st.params.reflections, 0.0..=100.0);
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{} spot(s) · {} removal(s)", st.params.remove_spots.len(), st.params.remove_regions.len())).size(11.0).color(t.text_dim));
        if segmenting > 0 {
            ui.add(egui::Spinner::new().size(11.0));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.add_enabled(!st.params.remove_spots.is_empty() || !st.params.remove_regions.is_empty(), egui::Button::new("Undo Last").small()).clicked() {
                let regions_first = st.remove_tool == RemoveTool::Object && !st.params.remove_regions.is_empty();
                if regions_first || st.params.remove_spots.pop().is_none() {
                    st.params.remove_regions.pop();
                }
            }
        });
    });
}

fn draw_masking_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState, segmenting: usize) {
    ui.label(RichText::new("Masks").size(14.0).strong().color(t.text));
    section(ui, t, "Create New Mask");
    let kinds: Vec<(&str, &str, bool)> = MaskKind::ALL.iter().map(|k| (k.label(), k.how(), false)).collect();
    if let Some(i) = button_grid(ui, t, 2, &kinds) {
        let kind = MaskKind::ALL[i];
        let id = st.next_mask_id;
        st.next_mask_id += 1;
        st.params.masks.push(LocalMask::new(kind, id));
        st.selected_mask = Some(st.params.masks.len() - 1);
        match kind {
            MaskKind::Subject | MaskKind::Background | MaskKind::People | MaskKind::Sky => st.pending.push(Pending::Segment(id)),
            _ => st.status = kind.how().to_string(),
        }
    }

    if !st.params.masks.is_empty() {
        section(ui, t, "Masks");
        let mut remove: Option<usize> = None;
        for i in 0..st.params.masks.len() {
            let sel = st.selected_mask == Some(i);
            let m = &mut st.params.masks[i];
            ui.horizontal(|ui| {
                ui.checkbox(&mut m.visible, "").on_hover_text("Show this mask's adjustments");
                let ready = if m.ready() { "" } else if m.kind.segmented() || m.kind == MaskKind::Sky { " (selecting…)" } else { " (draw it)" };
                if ui.selectable_label(sel, format!("{}{ready}", m.name)).clicked() {
                    st.selected_mask = Some(i);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("✕").on_hover_text("Delete mask").clicked() {
                        remove = Some(i);
                    }
                });
            });
        }
        if let Some(i) = remove {
            st.params.masks.remove(i);
            st.selected_mask = None;
        }
    }
    if segmenting > 0 {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(11.0));
            ui.label(RichText::new("Selecting on the device…").size(11.0).color(t.text_dim));
        });
    }

    let Some(i) = st.selected_mask.filter(|i| *i < st.params.masks.len()) else {
        ui.add_space(6.0);
        ui.label(RichText::new("Create a mask, then adjust only that part of the photo.").size(11.0).color(t.text_dim));
        return;
    };
    let brush = &mut st.mask_brush;
    let overlay = &mut st.show_mask_overlay;
    let m = &mut st.params.masks[i];
    section(ui, t, &format!("{} — Adjustments", m.kind.label()));
    ui.label(RichText::new(m.kind.how()).size(11.0).color(t.text_dim));
    ui.horizontal(|ui| {
        ui.checkbox(&mut m.invert, "Invert");
        ui.checkbox(overlay, "Show overlay");
    });
    match m.kind {
        MaskKind::Brush => {
            slider_row(ui, "Brush Size", brush, 0.5..=25.0);
            slider_row(ui, "Feather", &mut m.feather, 0.0..=100.0);
            if ui.small_button("Clear strokes").clicked() {
                m.brush.clear();
            }
        }
        MaskKind::Radial => slider_row(ui, "Feather", &mut m.feather, 0.0..=100.0),
        MaskKind::ColorRange => {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::new(22.0, 16.0), Sense::hover());
                let c = m.color.map(|v| (v * 255.0) as u8);
                ui.painter().rect_filled(r, CornerRadius::same(3), Color32::from_rgb(c[0], c[1], c[2]));
                ui.label(RichText::new("Click a colour in the preview").size(11.0).color(t.text_dim));
            });
            slider_row(ui, "Range", &mut m.range, 0.0..=100.0);
        }
        MaskKind::LuminanceRange => {
            slider_row(ui, "From", &mut m.lum_lo, 0.0..=1.0);
            slider_row(ui, "To", &mut m.lum_hi, 0.0..=1.0);
            slider_row(ui, "Smoothness", &mut m.feather, 0.0..=100.0);
        }
        _ => {}
    }
    slider_row(ui, "Exposure", &mut m.exposure, -4.0..=4.0);
    slider_row(ui, "Contrast", &mut m.contrast, -100.0..=100.0);
    slider_row(ui, "Highlights", &mut m.highlights, -100.0..=100.0);
    slider_row(ui, "Shadows", &mut m.shadows, -100.0..=100.0);
    slider_row(ui, "Temperature", &mut m.temp, -100.0..=100.0);
    slider_row(ui, "Tint", &mut m.tint, -100.0..=100.0);
    slider_row(ui, "Saturation", &mut m.saturation, -100.0..=100.0);
}

fn draw_red_eye_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState) {
    ui.label(RichText::new("Red Eye").size(14.0).strong().color(t.text));
    ui.label(RichText::new("Detect them automatically, or click each red pupil in the preview.").size(11.0).color(t.text_dim));
    ui.add_space(4.0);
    match button_grid(ui, t, 2, &[("Auto Detect", "Finds red, round pupils and corrects them", false), ("Clear Eyes", "Remove every correction", false)]) {
        Some(0) => st.pending.push(Pending::DetectRedEyes),
        Some(1) => st.params.red_eyes.clear(),
        _ => {}
    }
    slider_row(ui, "Pupil Size", &mut st.params.red_eye_pupil, 0.0..=100.0);
    slider_row(ui, "Darken", &mut st.params.red_eye_darken, 0.0..=100.0);
    ui.label(RichText::new(format!("{} eye(s) corrected", st.params.red_eyes.len())).size(11.0).color(t.text_dim));
}

fn draw_presets_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState) {
    ui.label(RichText::new("Presets").size(14.0).strong().color(t.text));
    ui.horizontal(|ui| {
        crate::input_shield::text_field(ui, egui::TextEdit::singleline(&mut st.new_preset_name).hint_text("New preset name…").desired_width(160.0));
        if ui
            .add(egui::Button::new(RichText::new("+ Save").color(Color32::WHITE)).fill(t.accent).corner_radius(CornerRadius::same(8)))
            .clicked()
        {
            let name = if st.new_preset_name.trim().is_empty() {
                format!("User Preset {}", st.user_presets.len() + 1)
            } else {
                st.new_preset_name.trim().to_string()
            };
            st.user_presets.push(SavedRawPreset { category: "User Presets".to_string(), name: name.clone(), params: st.params.clone() });
            let _ = save_user_presets(&st.user_presets);
            st.new_preset_name.clear();
            st.status = format!("Saved preset '{name}'.");
        }
    });
    ui.add_space(6.0);

    if !st.user_presets.is_empty() {
        egui::CollapsingHeader::new(RichText::new("User Presets").strong().color(t.accent_text)).default_open(true).show(ui, |ui| {
            let cloned = st.user_presets.clone();
            for p in cloned {
                if ui.button(&p.name).clicked() {
                    let own = std::mem::take(&mut st.params);
                    st.params = p.params.clone();
                    st.params.keep_image_specific(&own);
                    st.status = format!("Applied preset '{}'.", p.name);
                }
            }
        });
    }

    for (cat, name, preset_params) in builtin_raw_presets() {
        egui::CollapsingHeader::new(cat).default_open(false).show(ui, |ui| {
            if ui.button(name).clicked() {
                let own = std::mem::take(&mut st.params);
                st.params = preset_params.clone();
                st.params.keep_image_specific(&own);
                st.status = format!("Applied '{name}'.");
            }
        });
    }
}

/// The agent's access to the RAW Developer (the `raw_developer` tool). `args.action` is one of:
/// `open`, `set` (`params`: any develop settings by name), `reset`, `upright` (`mode`: off|auto|level|vertical|full),
/// `auto_grade`, `remove_dust`, `remove_blemishes`, `red_eye`, `reduce_reflections` (`amount`), `add_mask`
/// (`kind`, optional `invert`, `a`/`b` points, `color`, `range`, `lum_lo`/`lum_hi` and adjustments `exposure`,
/// `contrast`, `highlights`, `shadows`, `temp`, `tint`, `saturation`), `remove_object_at` (`x`, `y` normalized),
/// `get` and `apply` (develop the selected layer). Any action also takes `"apply": true` to develop at once.
pub fn agent_action(app: &mut NephpicApp, args: &serde_json::Value) -> Result<String, String> {
    use serde_json::Value;
    let action = args.get("action").and_then(Value::as_str).unwrap_or("get");
    if !app.ui.raw_developer.open && action != "get" {
        open(app);
    }
    let analysis = |app: &NephpicApp| layer_rgba(app, 1024);
    let mut msg = match action {
        "open" => "The RAW Developer is open on the selected layer.".to_string(),
        "get" => serde_json::to_string(&app.ui.raw_developer.params).map_err(|e| e.to_string())?,
        "reset" => {
            app.ui.raw_developer.params = RawDevelopParams::default();
            "Reset every setting.".to_string()
        }
        "set" => {
            let patch = args.get("params").and_then(Value::as_object).ok_or("`set` needs a `params` object")?;
            let mut cur = serde_json::to_value(&app.ui.raw_developer.params).map_err(|e| e.to_string())?;
            let mut unknown = Vec::new();
            for (k, v) in patch {
                match cur.get_mut(k) {
                    Some(slot) => *slot = v.clone(),
                    None => unknown.push(k.clone()),
                }
            }
            let mut next: RawDevelopParams = serde_json::from_value(cur).map_err(|e| format!("bad value: {e}"))?;
            next.keep_image_specific(&app.ui.raw_developer.params);
            app.ui.raw_developer.params = next;
            if unknown.is_empty() {
                format!("Set {} setting(s).", patch.len())
            } else {
                format!("Set {} setting(s); unknown, ignored: {}.", patch.len() - unknown.len(), unknown.join(", "))
            }
        }
        "upright" => {
            let mode = match args.get("mode").and_then(Value::as_str).unwrap_or("auto") {
                "off" => UprightMode::Off,
                "level" => UprightMode::Level,
                "vertical" => UprightMode::Vertical,
                "full" => UprightMode::Full,
                "guided" => UprightMode::Guided,
                _ => UprightMode::Auto,
            };
            let (w, h, rgba) = analysis(app)?;
            apply_upright(&mut app.ui.raw_developer.params, mode, &rgba, w, h)
        }
        "auto_grade" => {
            let p = &mut app.ui.raw_developer.params;
            (p.exposure, p.contrast, p.highlights, p.shadows, p.vibrance, p.clarity) = (0.25, 18.0, -20.0, 20.0, 22.0, 12.0);
            "Applied a balanced auto grade.".to_string()
        }
        "remove_dust" | "remove_blemishes" => {
            let blemishes = action == "remove_blemishes";
            let (w, h, rgba) = analysis(app)?;
            let found = raw_tools::detect_spots(&rgba, w, h, blemishes);
            let n = found.len();
            app.ui.raw_developer.params.remove_spots.extend(found);
            format!("Healed {n} {}.", if blemishes { "blemish(es)" } else { "dust spot(s)" })
        }
        "red_eye" => {
            let (w, h, rgba) = analysis(app)?;
            let eyes = raw_tools::detect_red_eyes(&rgba, w, h);
            let n = eyes.len();
            app.ui.raw_developer.params.red_eyes = eyes;
            if n == 0 { "No red eyes were found.".to_string() } else { format!("Corrected {n} red eye(s).") }
        }
        "reduce_reflections" => {
            let amount = args.get("amount").and_then(Value::as_f64).unwrap_or(50.0) as f32;
            app.ui.raw_developer.params.reflections = amount.clamp(0.0, 100.0);
            format!("Reflection reduction set to {amount:.0}.")
        }
        "remove_object_at" => {
            let x = args.get("x").and_then(Value::as_f64).ok_or("`remove_object_at` needs x and y (0..1)")? as f32;
            let y = args.get("y").and_then(Value::as_f64).ok_or("`remove_object_at` needs x and y (0..1)")? as f32;
            let (w, h, rgba) = analysis(app)?;
            let mask = raw_tools::segment_blocking(w, h, rgba, Some((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0))))?;
            app.ui.raw_developer.params.remove_regions.push(MaskHandle(Some(Arc::new(mask))));
            "Removed the object there and filled the area from its surroundings.".to_string()
        }
        "add_mask" => {
            let kind = match args.get("kind").and_then(Value::as_str).unwrap_or("subject").to_lowercase().replace([' ', '-'], "_").as_str() {
                "sky" => MaskKind::Sky,
                "background" => MaskKind::Background,
                "people" | "person" => MaskKind::People,
                "linear" | "linear_gradient" => MaskKind::Linear,
                "radial" | "radial_gradient" => MaskKind::Radial,
                "color" | "color_range" => MaskKind::ColorRange,
                "luminance" | "luminance_range" => MaskKind::LuminanceRange,
                _ => MaskKind::Subject,
            };
            let st = &mut app.ui.raw_developer;
            let id = st.next_mask_id;
            st.next_mask_id += 1;
            let mut m = LocalMask::new(kind, id);
            let num = |k: &str| args.get(k).and_then(Value::as_f64).map(|v| v as f32);
            let point = |k: &str| args.get(k).and_then(Value::as_array).and_then(|a| Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32]));
            m.invert = args.get("invert").and_then(Value::as_bool).unwrap_or(false);
            if let Some(a) = point("a") {
                m.a = a;
            }
            if let Some(b) = point("b") {
                m.b = b;
            }
            if let Some(c) = args.get("color").and_then(Value::as_str).and_then(crate::macos_native::parse_hex_rgb) {
                m.color = c.map(|v| v as f32 / 255.0);
            }
            for (k, slot) in [
                ("range", &mut m.range),
                ("feather", &mut m.feather),
                ("lum_lo", &mut m.lum_lo),
                ("lum_hi", &mut m.lum_hi),
                ("exposure", &mut m.exposure),
                ("contrast", &mut m.contrast),
                ("highlights", &mut m.highlights),
                ("shadows", &mut m.shadows),
                ("temp", &mut m.temp),
                ("tint", &mut m.tint),
                ("saturation", &mut m.saturation),
            ] {
                if let Some(v) = num(k) {
                    *slot = v;
                }
            }
            if matches!(kind, MaskKind::Subject | MaskKind::Background | MaskKind::People | MaskKind::Sky) {
                let (w, h, rgba) = analysis(app)?;
                let seg = if kind == MaskKind::Sky { raw_tools::sky_mask(&rgba, w, h)? } else { raw_tools::segment_blocking(w, h, rgba, None)? };
                m.seg = MaskHandle(Some(Arc::new(seg)));
            }
            let st = &mut app.ui.raw_developer;
            st.params.masks.push(m);
            st.selected_mask = Some(st.params.masks.len() - 1);
            st.rail_tab = RawRailTab::Masking;
            format!("Added a {} mask with its adjustments.", kind.label())
        }
        "apply" => String::new(),
        other => return Err(format!("Unknown RAW Developer action “{other}”.")),
    };
    if action == "apply" || args.get("apply").and_then(Value::as_bool).unwrap_or(false) {
        let done = commit_raw_to_active_doc(app)?;
        app.ui.raw_developer.open = false;
        msg = if msg.is_empty() { done } else { format!("{msg} {done}") };
    }
    app.ui.raw_developer.status = msg.clone();
    Ok(msg)
}
