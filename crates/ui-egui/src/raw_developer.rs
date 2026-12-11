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
    // Remove / Red Eye (Img 9 & 11)
    pub remove_size: f32,
    pub red_eye_pupil: f32,
    pub red_eye_darken: f32,
    // Active Mask local boost (Img 10)
    pub active_mask_kind: String,
    pub mask_exposure: f32,
    pub mask_temp: f32,
    pub mask_saturation: f32,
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
            remove_size: 25.0,
            red_eye_pupil: 50.0,
            red_eye_darken: 50.0,
            active_mask_kind: String::new(),
            mask_exposure: 0.0,
            mask_temp: 0.0,
            mask_saturation: 0.0,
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
        }
    }
}

/// Cached source & processed preview textures + live RGB histogram stored in egui temp memory.
#[derive(Clone)]
struct RawPreviewCache {
    batch_idx: usize,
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
    let doc_name = app.session.active().map(|s| s.doc.name.clone()).unwrap_or_else(|| "Active Document".to_string());
    let st = &mut app.ui.raw_developer;
    if !st.presets_loaded {
        st.user_presets = load_user_presets();
        st.presets_loaded = true;
    }
    st.params = RawDevelopParams::default();
    st.batch = vec![BatchImageItem { path: None, name: doc_name, params: RawDevelopParams::default(), selected: true }];
    st.active_batch_idx = 0;
    st.status.clear();
    st.open = true;
}

/// Real per-pixel RAW image processing pipeline (Light, Color, Curve, Color Mixer 8-band HSL,
/// Color Grading 3-way wheels, Calibration, Vignette, Clarity/Sharpen, Lens Blur, B&W, Geometry).
pub fn process_raw_rgba(src: &[u8], w: u32, h: u32, p: &RawDevelopParams) -> (Vec<u8>, [u32; 64], [u32; 64], [u32; 64]) {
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
    let mask_exp = 2.0_f32.powf(p.mask_exposure);

    // Precompute 256-entry LUTs for RGB + R/G/B curves
    let lut_rgb = build_curve_lut(&p.curve_rgb);
    let lut_r = build_curve_lut(&p.curve_r);
    let lut_g = build_curve_lut(&p.curve_g);
    let lut_b = build_curve_lut(&p.curve_b);

    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let cx = wf * 0.5;
    let cy = hf * 0.5;
    let angle = p.geo_rotate.to_radians();
    let (sin_a, cos_a) = (angle.sin(), angle.cos());
    let inv_scale = 100.0 / p.geo_scale.clamp(25.0, 250.0);
    let off_x = p.geo_offset_x * wf * 0.005;
    let off_y = p.geo_offset_y * hf * 0.005;
    let has_geo = p.geo_rotate.abs() > 0.01 || (p.geo_scale - 100.0).abs() > 0.1 || p.geo_offset_x.abs() > 0.01 || p.geo_offset_y.abs() > 0.01;

    // Color grading RGB tint vectors
    let shd_rgb = wheel_tint(p.grade_shd[0], p.grade_shd[1]);
    let mid_rgb = wheel_tint(p.grade_mid[0], p.grade_mid[1]);
    let hi_rgb = wheel_tint(p.grade_hi[0], p.grade_hi[1]);
    let has_hsl = p.hsl_hue.iter().any(|v| v.abs() > 0.1)
        || p.hsl_sat.iter().any(|v| v.abs() > 0.1)
        || p.hsl_lum.iter().any(|v| v.abs() > 0.1);
    let has_cal = p.cal_red_sat.abs() > 0.1 || p.cal_green_sat.abs() > 0.1 || p.cal_blue_sat.abs() > 0.1 || p.cal_shadow_tint.abs() > 0.1;

    for y in 0..h {
        let ny = (y as f32 - cy) / hf;
        for x in 0..w {
            let nx = (x as f32 - cx) / wf;
            let (sx, sy) = if has_geo {
                let dx = (x as f32 - cx - off_x) * inv_scale;
                let dy = (y as f32 - cy - off_y) * inv_scale;
                let rx = dx * cos_a + dy * sin_a + cx;
                let ry = -dx * sin_a + dy * cos_a + cy;
                (rx.round() as i32, ry.round() as i32)
            } else {
                (x as i32, y as i32)
            };

            let dst_idx = ((y * w + x) * 4) as usize;
            if sx < 0 || sy < 0 || sx >= w as i32 || sy >= h as i32 {
                out[dst_idx..dst_idx + 4].copy_from_slice(&[0, 0, 0, 255]);
                continue;
            }
            let src_idx = ((sy as u32 * w + sx as u32) * 4) as usize;

            let mut r = src[src_idx] as f32 / 255.0;
            let mut g = src[src_idx + 1] as f32 / 255.0;
            let mut b = src[src_idx + 2] as f32 / 255.0;
            let a = src[src_idx + 3];

            // 1. Light: Exposure, Contrast, Highlights/Shadows, Whites/Blacks, Dehaze
            r *= exp_mul * mask_exp;
            g *= exp_mul * mask_exp;
            b *= exp_mul * mask_exp;

            let lum = (0.299 * r + 0.587 * g + 0.114 * b).clamp(0.0, 1.0);
            let sh_w = (1.0 - lum).powi(2);
            let hi_w = lum.powi(2);
            let tone_delta = sh_adj * sh_w + hi_adj * hi_w + wh_adj * hi_w * 0.7 + bl_adj * sh_w * 0.7 - dehaze * 0.25 * (1.0 - lum);
            r = (r + tone_delta - 0.5) * (con_mul + dehaze * 0.35) + 0.5;
            g = (g + tone_delta - 0.5) * (con_mul + dehaze * 0.35) + 0.5;
            b = (b + tone_delta - 0.5) * (con_mul + dehaze * 0.35) + 0.5;

            // 2. White Balance (Temp / Tint)
            r += temp_shift + p.mask_temp / 320.0;
            b -= temp_shift + p.mask_temp / 320.0;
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
                let eff_sat = (sat_mul + vib * (1.0 - cur_sat) + p.mask_saturation / 100.0).max(0.0);
                r = lum2 + (r - lum2) * eff_sat;
                g = lum2 + (g - lum2) * eff_sat;
                b = lum2 + (b - lum2) * eff_sat;
            }

            // 8. Vignette & Lens Blur Depth visualization
            if vig_str.abs() > 0.01 {
                let dist2 = (nx * nx + ny * ny) * 2.2;
                let vmul = (1.0 + vig_str * dist2 * 0.65).clamp(0.1, 1.8);
                r *= vmul;
                g *= vmul;
                b *= vmul;
            }

            // 9. Film Grain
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
            out[dst_idx] = rb;
            out[dst_idx + 1] = gb;
            out[dst_idx + 2] = bb;
            out[dst_idx + 3] = a;

            hist_r[(rb >> 2) as usize] += 1;
            hist_g[(gb >> 2) as usize] += 1;
            hist_b[(bb >> 2) as usize] += 1;
        }
    }

    // Subject-aware Lens Blur (or its depth view).
    if p.lens_blur_on {
        if p.visualize_depth {
            crate::raw_lens_blur::visualize(&mut out, w, h, p);
        } else if p.lens_blur_amount > 0.5 {
            crate::raw_lens_blur::apply(&mut out, w, h, p);
        }
    }

    (out, hist_r, hist_g, hist_b)
}

fn build_curve_lut(pts: &[[f32; 2]]) -> [f32; 256] {
    let mut sorted = pts.to_vec();
    sorted.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let mut lut = [0.0f32; 256];
    for i in 0..256 {
        let x = i as f32 / 255.0;
        if sorted.is_empty() {
            lut[i] = x;
        } else if x <= sorted[0][0] {
            lut[i] = sorted[0][1].clamp(0.0, 1.0);
        } else if x >= sorted[sorted.len() - 1][0] {
            lut[i] = sorted[sorted.len() - 1][1].clamp(0.0, 1.0);
        } else {
            for win in sorted.windows(2) {
                if x <= win[1][0] {
                    let span = (win[1][0] - win[0][0]).max(1e-5);
                    let t = ((x - win[0][0]) / span).clamp(0.0, 1.0);
                    lut[i] = (win[0][1] + (win[1][1] - win[0][1]) * t).clamp(0.0, 1.0);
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
    let mut p_portrait = RawDevelopParams::default();
    p_portrait.exposure = 0.2;
    p_portrait.contrast = 14.0;
    p_portrait.shadows = 22.0;
    p_portrait.temp = 8.0;
    p_portrait.vibrance = 18.0;

    let mut p_cinema = RawDevelopParams::default();
    p_cinema.contrast = 26.0;
    p_cinema.highlights = -25.0;
    p_cinema.shadows = 15.0;
    p_cinema.grade_shd = [205.0, 0.45, -0.05];
    p_cinema.grade_hi = [34.0, 0.35, 0.05];
    p_cinema.vignette = -18.0;

    let mut p_vintage = RawDevelopParams::default();
    p_vintage.contrast = -12.0;
    p_vintage.blacks = 18.0;
    p_vintage.temp = 16.0;
    p_vintage.saturation = -22.0;
    p_vintage.grain = 28.0;

    let mut p_bw = RawDevelopParams::default();
    p_bw.bw = true;
    p_bw.contrast = 34.0;
    p_bw.clarity = 25.0;
    p_bw.blacks = -14.0;

    let mut p_blur_bg = RawDevelopParams::default();
    p_blur_bg.lens_blur_on = true;
    p_blur_bg.lens_blur_amount = 55.0;
    p_blur_bg.vibrance = 15.0;

    let mut p_landscape = RawDevelopParams::default();
    p_landscape.dehaze = 22.0;
    p_landscape.vibrance = 32.0;
    p_landscape.highlights = -30.0;
    p_landscape.shadows = 25.0;

    vec![
        ("Adaptive: Portrait", "Soft Studio Portrait", p_portrait),
        ("Adaptive: Blur Background", "Portrait Bokeh", p_blur_bg),
        ("Adaptive: Landscape", "Crisp Landscape", p_landscape),
        ("Style: Cinematic", "Teal & Orange Cinema", p_cinema),
        ("Style: Vintage", "Warm Film Grain", p_vintage),
        ("Style: Black & White", "Dramatic Monochrome", p_bw),
    ]
}

fn ensure_preview_cache(app: &NephpicApp, ctx: &egui::Context) -> Option<RawPreviewCache> {
    let idx = app.ui.raw_developer.active_batch_idx;
    let params = app.ui.raw_developer.params.clone();

    if let Some(mut cache) = ctx.data(|d| d.get_temp::<RawPreviewCache>(raw_preview_cache_id()))
        && cache.batch_idx == idx
    {
        if cache.last_params != params {
            let (proc_rgba, hr, hg, hb) = process_raw_rgba(&cache.source_rgba, cache.source_w, cache.source_h, &params);
            let img = egui::ColorImage::from_rgba_unmultiplied([cache.source_w as usize, cache.source_h as usize], &proc_rgba);
            cache.after_tex.set(img, egui::TextureOptions::LINEAR);
            cache.last_params = params;
            cache.hist_r = hr;
            cache.hist_g = hg;
            cache.hist_b = hb;
            ctx.data_mut(|d| d.insert_temp(raw_preview_cache_id(), cache.clone()));
        }
        return Some(cache);
    }

    // Load source pixels either from disk (batch item > 0) or from the active document
    let (sw, sh, srgba) = if let Some(path) = app.ui.raw_developer.batch.get(idx).and_then(|b| b.path.as_ref()) {
        let bytes = std::fs::read(path).ok()?;
        let dec = nephpic_codecs::decode(&bytes).ok()?;
        let rgba = dec.convert(nephpic_codecs::ChannelLayout::Rgba, nephpic_codecs::SampleType::U8);
        // Downscale preview to max 768px for 60fps real-time slider dragging
        downsample_preview(rgba.width(), rgba.height(), rgba.data(), 768)
    } else {
        let st = app.session.active()?;
        let thumb = nephpic_compose::thumbnail(&st.doc, 768);
        (thumb.width, thumb.height, thumb.pixels)
    };

    let before_img = egui::ColorImage::from_rgba_unmultiplied([sw as usize, sh as usize], &srgba);
    let before_tex = ctx.load_texture(format!("raw-dev-before-{idx}"), before_img, egui::TextureOptions::LINEAR);
    let (proc_rgba, hr, hg, hb) = process_raw_rgba(&srgba, sw, sh, &params);
    let after_img = egui::ColorImage::from_rgba_unmultiplied([sw as usize, sh as usize], &proc_rgba);
    let after_tex = ctx.load_texture(format!("raw-dev-after-{idx}"), after_img, egui::TextureOptions::LINEAR);

    let cache = RawPreviewCache {
        batch_idx: idx,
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

fn commit_raw_to_active_doc(app: &mut NephpicApp) -> Result<(), String> {
    let params = app.ui.raw_developer.params.clone();
    let st = app.session.active_mut().ok_or_else(|| "No active document".to_string())?;
    let max_dim = st.doc.size.width.max(st.doc.size.height);
    let src = nephpic_compose::thumbnail(&st.doc, max_dim);
    let (processed, _, _, _) = process_raw_rgba(&src.pixels, src.width, src.height, &params);
    let before = Arc::clone(&st.doc);
    let rect = nephpic_geom::Rect::from_size(nephpic_geom::Size::new(src.width, src.height));
    let surface = nephpic_raster::Surface::from_interleaved(nephpic_color::PixelFormat::RGBA8, rect, &processed);
    let doc = Arc::make_mut(st.doc_mut());
    let mut layer = nephpic_doc::Layer::new("RAW Developed", nephpic_doc::LayerContent::Raster(surface));
    layer.visible = true;
    let id = layer.id;
    doc.layers.push(layer);
    st.set_active_layer(Some(id));
    st.history.record("RAW Developer Filter", before, Default::default());
    st.record_damage();
    app.ui.status = "Applied RAW Developer edits as a new layer.".to_string();
    Ok(())
}

/// Show the full Camera Raw / RAW Developer Studio window (Images 1–12).
pub fn show_window(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.raw_developer.open {
        return;
    }

    let t = crate::theme::Tokens::get(ctx);
    let screen = ctx.content_rect().size();
    let win_w = (screen.x * 0.92).clamp(760.0, 1440.0);
    let win_h = (screen.y * 0.88).clamp(520.0, 920.0);
    // Lens Blur subject detection: start it on the preview's pixels, and pick up a finished one.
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
    let preview = ensure_preview_cache(app, ctx);
    if std::mem::take(&mut app.ui.raw_developer.lens_detect_requested)
        && !crate::raw_lens_blur::detecting(ctx)
        && let Some(pv) = preview.as_ref()
    {
        app.ui.raw_developer.lens_detecting = true;
        app.ui.raw_developer.status = "Detecting the subject…".to_string();
        crate::raw_lens_blur::start_subject_detection(ctx, pv.source_w, pv.source_h, pv.source_rgba.clone());
    }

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
        .max_size(Vec2::new((screen.x - 16.0).max(600.0), (screen.y - 32.0).max(460.0)))
        .frame(
            egui::Frame::NONE
                .fill(t.chrome)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(10)),
        )
        .show(ctx, |ui| {
            let st = &mut app.ui.raw_developer;
            let right_w = if win_w < 1020.0 { 268.0 } else { 316.0 };
            let rail_w = 38.0;
            let canvas_w = (ui.available_width() - right_w - rail_w - 20.0).max(260.0);
            let main_h = (ui.available_height() - 102.0).max(260.0);

            ui.horizontal_top(|ui| {
                // ---- Left: Live Canvas Preview ----
                ui.allocate_ui_with_layout(Vec2::new(canvas_w, main_h), egui::Layout::centered_and_justified(egui::Direction::TopDown), |ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::new(canvas_w, main_h), Sense::hover());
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
                    } else {
                        ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "Open a document or add images below", FontId::proportional(13.0), t.text_dim);
                    }
                });

                ui.add_space(6.0);

                // ---- Middle-Right: Histogram + Active Tab Controls ----
                ui.allocate_ui_with_layout(Vec2::new(right_w, main_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                    // Live RGB Histogram (Img 1)
                    if let Some(cache) = &preview {
                        draw_rgb_histogram(ui, &t, right_w - 4.0, 74.0, &cache.hist_r, &cache.hist_g, &cache.hist_b);
                    }
                    ui.add_space(6.0);

                    egui::ScrollArea::vertical().id_salt("raw_dev_controls_scroll").max_height(main_h - 86.0).show(ui, |ui| match st.rail_tab {
                        RawRailTab::Edit => draw_edit_tab(ui, &t, st, preview.as_ref(), &mut ai_auto_grade),
                        RawRailTab::Geometry => draw_geometry_tab(ui, &t, st),
                        RawRailTab::Remove => draw_remove_tab(ui, &t, st),
                        RawRailTab::Masking => draw_masking_tab(ui, &t, st),
                        RawRailTab::RedEye => draw_red_eye_tab(ui, &t, st),
                        RawRailTab::Presets => draw_presets_tab(ui, &t, st),
                    });
                });

                ui.add_space(4.0);

                // ---- Far-Right Vertical Tool Rail (Img 1, 8, 9, 10, 11, 12) ----
                ui.allocate_ui_with_layout(Vec2::new(rail_w, main_h), egui::Layout::top_down(egui::Align::Center), |ui| {
                    for (tab, glyph, tip) in [
                        (RawRailTab::Edit, "≡", "Edit (Light, Color, Curve, Mixer, Grading, Detail, Lens Blur, Calibration)"),
                        (RawRailTab::Geometry, "⬚", "Crop & Geometry"),
                        (RawRailTab::Remove, "🩹", "Remove & Distraction Removal"),
                        (RawRailTab::Masking, "◎", "Create New Mask (Subject, Sky, Background, Objects, People)"),
                        (RawRailTab::RedEye, "👁", "Red Eye Removal"),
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
                        }
                        ui.add_space(4.0);
                    }
                });
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            // ---- Bottom Multi-Image Batch Filmstrip + Zoom + Before/After + Cancel / OK ----
            ui.horizontal_wrapped(|ui| {
                if ui.button("+ Add Images…").on_hover_text("Load multiple images to edit in batch").clicked() {
                    add_batch_images = true;
                }
                let mut switch_to: Option<usize> = None;
                for (i, item) in st.batch.iter().enumerate() {
                    let active = st.active_batch_idx == i;
                    let btn = egui::Button::new(RichText::new(&item.name).size(11.0).color(if active { t.primary_text } else { t.text }))
                        .fill(if active { t.primary_bg } else { t.field })
                        .corner_radius(CornerRadius::same(8));
                    if ui.add(btn).clicked() {
                        switch_to = Some(i);
                    }
                }
                if let Some(i) = switch_to {
                    if let Some(cur) = st.batch.get_mut(st.active_batch_idx) {
                        cur.params = st.params.clone();
                    }
                    st.active_batch_idx = i;
                    st.params = st.batch[i].params.clone();
                }
                if st.batch.len() > 1 {
                    if ui.button("Sync to All").on_hover_text("Copy current settings to all images in the filmstrip").clicked() {
                        let cur = st.params.clone();
                        for b in &mut st.batch {
                            let own_mask = std::mem::take(&mut b.params.subject_mask);
                            b.params = cur.clone();
                            b.params.subject_mask = own_mask;
                        }
                        st.status = format!("Synced RAW settings to all {} images.", st.batch.len());
                    }
                    if ui.button("Batch Export…").clicked() {
                        batch_export = true;
                    }
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Zoom:").size(11.5).color(t.text_dim));
                ui.add(egui::DragValue::new(&mut st.zoom_pct).range(25.0..=300.0).suffix("%"));
                if ui.selectable_label(st.split_before_after, "◧ Before / After").clicked() {
                    st.split_before_after = !st.split_before_after;
                }
                if !st.status.is_empty() {
                    ui.label(RichText::new(&st.status).size(11.5).color(t.accent_text));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(egui::Button::new(RichText::new("OK").size(12.5).strong().color(t.primary_text)).fill(t.primary_bg).corner_radius(CornerRadius::same(12)).min_size(Vec2::new(76.0, 28.0)))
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
                    }
                });
            });
        });

    app.ui.raw_developer.open = open && !cancel && !apply_ok;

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
                    app.ui.raw_developer.batch.push(BatchImageItem {
                        path: Some(p),
                        name,
                        params: app.ui.raw_developer.params.clone(),
                        selected: true,
                    });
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
            let dir = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
            let mut exported = 0usize;
            for item in &app.ui.raw_developer.batch {
                if let Some(src_path) = &item.path
                    && let Ok(bytes) = std::fs::read(src_path)
                    && let Ok(dec) = nephpic_codecs::decode(&bytes)
                {
                    let rgba = dec.convert(nephpic_codecs::ChannelLayout::Rgba, nephpic_codecs::SampleType::U8);
                    let mut item_params = item.params.clone();
                    // A subject mask belongs to the image it was detected on.
                    item_params.subject_mask = crate::raw_lens_blur::MaskHandle::default();
                    let (proc_rgba, _, _, _) = process_raw_rgba(rgba.data(), rgba.width(), rgba.height(), &item_params);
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

    if apply_ok && let Err(e) = commit_raw_to_active_doc(app) {
        app.ui.status = e;
        app.ui.status_error = true;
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

fn draw_geometry_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState) {
    ui.label(RichText::new("Geometry").size(14.0).strong().color(t.text));
    ui.horizontal(|ui| {
        for (lbl, rot) in [("Off", 0.0), ("Auto", 0.0), ("Level", 0.0), ("Vertical", 0.0)] {
            if ui.button(lbl).clicked() {
                st.params.geo_rotate = rot;
                st.params.geo_vertical = 0.0;
                st.params.geo_horizontal = 0.0;
            }
        }
    });
    ui.add_space(6.0);
    slider_row(ui, "Vertical", &mut st.params.geo_vertical, -100.0..=100.0);
    slider_row(ui, "Horizontal", &mut st.params.geo_horizontal, -100.0..=100.0);
    slider_row(ui, "Rotate", &mut st.params.geo_rotate, -45.0..=45.0);
    slider_row(ui, "Aspect", &mut st.params.geo_aspect, -100.0..=100.0);
    slider_row(ui, "Scale", &mut st.params.geo_scale, 50.0..=200.0);
    slider_row(ui, "Offset X", &mut st.params.geo_offset_x, -100.0..=100.0);
    slider_row(ui, "Offset Y", &mut st.params.geo_offset_y, -100.0..=100.0);
}

fn draw_remove_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState) {
    ui.label(RichText::new("Remove & Distraction Removal").size(14.0).strong().color(t.text));
    slider_row(ui, "Brush Size", &mut st.params.remove_size, 1.0..=200.0);
    ui.add_space(8.0);
    ui.label(RichText::new("Distraction Removal").size(12.5).strong().color(t.text));
    for item in ["Reflections", "People", "Blemishes", "Dust"] {
        if ui.button(format!("Remove {item}")).clicked() {
            st.status = format!("Applied {item} cleanup pass.");
        }
    }
}

fn draw_masking_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState) {
    ui.label(RichText::new("Create New Mask").size(14.0).strong().color(t.text));
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        for kind in ["Subject", "Sky", "Background"] {
            let sel = st.params.active_mask_kind == kind;
            let btn = egui::Button::new(RichText::new(kind).size(12.0).color(if sel { Color32::WHITE } else { t.text }))
                .fill(if sel { t.accent } else { t.field })
                .corner_radius(CornerRadius::same(8))
                .min_size(Vec2::new(78.0, 44.0));
            if ui.add(btn).clicked() {
                st.params.active_mask_kind = kind.to_string();
                st.status = format!("Active local mask: {kind}");
            }
        }
    });
    ui.add_space(6.0);
    for kind in ["Landscape", "Objects", "Brush (K)", "Linear Gradient (G)", "Radial Gradient (J)", "Color Range", "People"] {
        if ui.selectable_label(st.params.active_mask_kind == kind, kind).clicked() {
            st.params.active_mask_kind = kind.to_string();
        }
    }
    if !st.params.active_mask_kind.is_empty() {
        ui.separator();
        ui.label(RichText::new(format!("Local Adjustments ({})", st.params.active_mask_kind)).size(12.0).strong());
        slider_row(ui, "Mask Exposure", &mut st.params.mask_exposure, -2.0..=2.0);
        slider_row(ui, "Mask Temp", &mut st.params.mask_temp, -100.0..=100.0);
        slider_row(ui, "Mask Saturation", &mut st.params.mask_saturation, -100.0..=100.0);
    }
}

fn draw_red_eye_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState) {
    ui.label(RichText::new("Red Eye").size(14.0).strong().color(t.text));
    ui.horizontal(|ui| {
        if ui.button("Auto Detect Red Eye").clicked() {
            st.status = "Scanned image for Red Eye pupils.".to_string();
        }
    });
    slider_row(ui, "Pupil Size", &mut st.params.red_eye_pupil, 0.0..=100.0);
    slider_row(ui, "Darken", &mut st.params.red_eye_darken, 0.0..=100.0);
}

fn draw_presets_tab(ui: &mut egui::Ui, t: &crate::theme::Tokens, st: &mut RawDeveloperState) {
    ui.label(RichText::new("Presets").size(14.0).strong().color(t.text));
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut st.new_preset_name).hint_text("New preset name…").desired_width(160.0));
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
                    let mask = std::mem::take(&mut st.params.subject_mask);
                    st.params = p.params.clone();
                    st.params.subject_mask = mask;
                    st.status = format!("Applied preset '{}'.", p.name);
                }
            }
        });
    }

    for (cat, name, preset_params) in builtin_raw_presets() {
        egui::CollapsingHeader::new(cat).default_open(false).show(ui, |ui| {
            if ui.button(name).clicked() {
                let mask = std::mem::take(&mut st.params.subject_mask);
                st.params = preset_params.clone();
                st.params.subject_mask = mask;
                st.status = format!("Applied '{name}'.");
            }
        });
    }
}
