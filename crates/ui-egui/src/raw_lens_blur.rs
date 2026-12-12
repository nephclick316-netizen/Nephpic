//! Subject-aware Lens Blur for the RAW Developer.
//!
//! The subject comes from a grayscale mask (macOS Vision's foreground segmentation, run on a
//! worker thread by [`start_subject_detection`]); without one, a soft centre-weighted ellipse
//! stands in. The background is blurred with a shaped, sparse "gather" kernel (disc, bubble,
//! five-blade, ring or cat-eye), after a small pre-blur that fills the gaps between taps:
//!
//! - subject pixels are excluded from the gather, so the subject's colours never bleed into the
//!   background as a halo;
//! - bright pixels weigh more (Bokeh Boost), so highlights bloom into shaped bokeh balls;
//! - the blend from sharp to blurred follows a feathered mask and a focus ramp (Focus Near/Far,
//!   measured from the subject), so the falloff looks like real depth of field.

use std::sync::{Arc, Mutex};

use rayon::prelude::*;

use crate::raw_developer::{BokehShape, RawDevelopParams};

/// A subject mask: 255 = subject (kept sharp), 0 = background (blurred).
#[derive(Debug)]
pub struct SubjectMask {
    pub w: u32,
    pub h: u32,
    pub alpha: Vec<u8>,
}

impl SubjectMask {
    /// Bilinear sample at normalized coordinates, in `0.0..=1.0`.
    pub(crate) fn sample(&self, u: f32, v: f32) -> f32 {
        if self.w == 0 || self.h == 0 || self.alpha.len() < (self.w * self.h) as usize {
            return 0.0;
        }
        let fx = (u * self.w as f32 - 0.5).clamp(0.0, (self.w - 1) as f32);
        let fy = (v * self.h as f32 - 0.5).clamp(0.0, (self.h - 1) as f32);
        let x0 = fx.floor() as u32;
        let y0 = fy.floor() as u32;
        let x1 = (x0 + 1).min(self.w - 1);
        let y1 = (y0 + 1).min(self.h - 1);
        let tx = fx - x0 as f32;
        let ty = fy - y0 as f32;
        let at = |x: u32, y: u32| self.alpha[(y * self.w + x) as usize] as f32 / 255.0;
        let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
        let bot = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
        top * (1.0 - ty) + bot * ty
    }
}

/// The subject mask carried in [`RawDevelopParams`]. Two handles are equal only when they share the
/// same mask, so comparing params each frame stays cheap.
#[derive(Clone, Debug, Default)]
pub struct MaskHandle(pub Option<Arc<SubjectMask>>);

impl PartialEq for MaskHandle {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// The result slot of a running subject detection.
#[derive(Clone, Default)]
pub struct DetectSlot(pub Arc<Mutex<Option<Result<SubjectMask, String>>>>);

pub fn detect_slot_id() -> egui::Id {
    egui::Id::unique("nephpic.raw-developer.lens-blur.detect")
}

/// Starts detecting the subject of `rgba` (`w`×`h`) on a worker thread. The result lands in the
/// slot under [`detect_slot_id`]; [`poll_subject_detection`] picks it up.
pub fn start_subject_detection(ctx: &egui::Context, w: u32, h: u32, rgba: Vec<u8>) {
    let slot = DetectSlot::default();
    ctx.data_mut(|d| d.insert_temp(detect_slot_id(), slot.clone()));
    let wake = ctx.clone();
    std::thread::spawn(move || {
        let res = detect_blocking(w, h, rgba);
        if let Ok(mut guard) = slot.0.lock() {
            *guard = Some(res);
        }
        wake.request_repaint();
    });
}

/// The finished detection, if one finished since the last call. `None` while it still runs or when none was started.
pub fn poll_subject_detection(ctx: &egui::Context) -> Option<Result<SubjectMask, String>> {
    let slot = ctx.data(|d| d.get_temp::<DetectSlot>(detect_slot_id()))?;
    let done = slot.0.lock().ok()?.take();
    if done.is_some() {
        ctx.data_mut(|d| d.remove::<DetectSlot>(detect_slot_id()));
    }
    done
}

/// Whether a detection is running.
pub fn detecting(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<DetectSlot>(detect_slot_id())).is_some()
}

fn detect_blocking(w: u32, h: u32, rgba: Vec<u8>) -> Result<SubjectMask, String> {
    let image = nephpic_codecs::Image::from_u8(w, h, nephpic_codecs::ChannelLayout::Rgba, rgba).map_err(|e| format!("build image: {e}"))?;
    let png = nephpic_codecs::encode(&image, nephpic_codecs::Format::Png, &Default::default()).map_err(|e| format!("encode png: {e}"))?;
    let mask_png = crate::macos_native::remove_background_blocking(&png)?;
    decode_mask_png(&mask_png)
}

/// A segmentation mask PNG from the on-device helper as a [`SubjectMask`]: a grayscale mask, or a cutout whose alpha
/// is the mask.
pub(crate) fn decode_mask_png(mask_png: &[u8]) -> Result<SubjectMask, String> {
    let decoded = nephpic_codecs::decode(mask_png).map_err(|e| format!("decode mask: {e}"))?;
    let rgba = decoded.convert(nephpic_codecs::ChannelLayout::Rgba, nephpic_codecs::SampleType::U8);
    let (mw, mh) = (rgba.width(), rgba.height());
    let data = rgba.data();
    let opaque = data.as_chunks::<4>().0.iter().all(|p| p[3] == 255);
    let alpha: Vec<u8> = data.as_chunks::<4>().0.iter().map(|p| if opaque { p[0] } else { p[3] }).collect();
    if !alpha.iter().any(|&a| a > 127) {
        return Err("Nothing was found to select there.".into());
    }
    Ok(SubjectMask { w: mw, h: mh, alpha })
}

/// Kernel tap offsets (unit radius) for `shape`, as (dx, dy, weight).
fn kernel(shape: BokehShape, taps: usize) -> Vec<(f32, f32, f32)> {
    const GOLDEN: f32 = 2.399_963;
    let mut out = Vec::with_capacity(taps);
    match shape {
        BokehShape::Ring => {
            // Bright rim, faint centre: the "onion ring" look of mirror and some vintage lenses.
            for i in 0..taps {
                let r = if i % 4 == 0 { 0.55 } else { 0.92 + 0.08 * ((i % 3) as f32 / 2.0) };
                let a = i as f32 * GOLDEN;
                out.push((r * a.cos(), r * a.sin(), if r > 0.9 { 1.0 } else { 0.35 }));
            }
        }
        BokehShape::Bubble => {
            // Soap-bubble bokeh: a disc whose edge is brighter than its centre.
            for i in 0..taps {
                let r = ((i as f32 + 0.5) / taps as f32).sqrt();
                let a = i as f32 * GOLDEN;
                out.push((r * a.cos(), r * a.sin(), 0.55 + 0.9 * r * r));
            }
        }
        BokehShape::FiveBlade => {
            // A pentagonal aperture: a Vogel disc clipped to a regular pentagon.
            let n = taps * 2;
            let sector = std::f32::consts::TAU / 5.0;
            for i in 0..n {
                let r = ((i as f32 + 0.5) / n as f32).sqrt();
                let a = i as f32 * GOLDEN;
                let (x, y) = (r * a.cos(), r * a.sin());
                let ang = y.atan2(x) + std::f32::consts::FRAC_PI_2;
                let local = ang.rem_euclid(sector) - sector / 2.0;
                if r <= (sector / 2.0).cos() / local.cos() {
                    out.push((x, y, 1.0));
                }
            }
        }
        BokehShape::Circle | BokehShape::CatEye => {
            for i in 0..taps {
                let r = ((i as f32 + 0.5) / taps as f32).sqrt();
                let a = i as f32 * GOLDEN;
                out.push((r * a.cos(), r * a.sin(), 1.0));
            }
        }
    }
    out
}

/// One box-blur pass (horizontal then vertical) over premultiplied `[r, g, b, w]` floats.
fn box_blur(buf: &mut [[f32; 4]], w: usize, h: usize, radius: usize) {
    if radius == 0 || w == 0 || h == 0 {
        return;
    }
    let norm = 1.0 / (2 * radius + 1) as f32;
    // Rows.
    buf.par_chunks_mut(w).for_each(|row| {
        let src: Vec<[f32; 4]> = row.to_vec();
        let mut acc = [0.0f32; 4];
        for i in 0..=2 * radius {
            let p = src[i.saturating_sub(radius).min(w - 1)];
            for c in 0..4 {
                acc[c] += p[c];
            }
        }
        for x in 0..w {
            for c in 0..4 {
                row[x][c] = acc[c] * norm;
            }
            let add = src[(x + radius + 1).min(w - 1)];
            let sub = src[x.saturating_sub(radius)];
            for c in 0..4 {
                acc[c] += add[c] - sub[c];
            }
        }
    });
    // Columns.
    let cols: Vec<Vec<[f32; 4]>> = (0..w)
        .into_par_iter()
        .map(|x| {
            let src: Vec<[f32; 4]> = (0..h).map(|y| buf[y * w + x]).collect();
            let mut out = vec![[0.0f32; 4]; h];
            let mut acc = [0.0f32; 4];
            for i in 0..=2 * radius {
                let p = src[i.saturating_sub(radius).min(h - 1)];
                for c in 0..4 {
                    acc[c] += p[c];
                }
            }
            for y in 0..h {
                for c in 0..4 {
                    out[y][c] = acc[c] * norm;
                }
                let add = src[(y + radius + 1).min(h - 1)];
                let sub = src[y.saturating_sub(radius)];
                for c in 0..4 {
                    acc[c] += add[c] - sub[c];
                }
            }
            out
        })
        .collect();
    for (x, col) in cols.into_iter().enumerate() {
        for (y, p) in col.into_iter().enumerate() {
            buf[y * w + x] = p;
        }
    }
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if (e1 - e0).abs() < 1e-5 {
        return if x >= e1 { 1.0 } else { 0.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// The per-pixel subject coverage (0..1) for a `w`×`h` image: the mask resampled, or a soft
/// centre ellipse when there is none.
fn subject_coverage(p: &RawDevelopParams, w: u32, h: u32) -> Vec<f32> {
    let (wf, hf) = (w as f32, h as f32);
    (0..h)
        .into_par_iter()
        .flat_map_iter(|y| {
            let v = (y as f32 + 0.5) / hf;
            (0..w).map(move |x| {
                let u = (x as f32 + 0.5) / wf;
                match &p.subject_mask.0 {
                    Some(m) => m.sample(u, v),
                    None => {
                        let (dx, dy) = ((u - 0.5) / 0.30, (v - 0.52) / 0.38);
                        1.0 - smoothstep(0.75, 1.15, (dx * dx + dy * dy).sqrt())
                    }
                }
            })
        })
        .collect()
}

/// A false-colour view of the depth the blur uses: subject warm, near background amber, far background blue.
pub fn visualize(out: &mut [u8], w: u32, h: u32, p: &RawDevelopParams) {
    let cover = subject_coverage(p, w, h);
    let ramp = focus_ramp(&cover, w as usize, h as usize, p);
    for (i, px) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let s = cover[i];
        let d = ramp[i] * (1.0 - s);
        let (r, g, b) = (0.98 * (1.0 - d) + 0.16 * d, 0.62 * (1.0 - d) + 0.30 * d, 0.18 * (1.0 - d) + 0.86 * d);
        let mix = 0.7;
        px[0] = ((px[0] as f32 / 255.0) * (1.0 - mix) * 255.0 + r * mix * 255.0) as u8;
        px[1] = ((px[1] as f32 / 255.0) * (1.0 - mix) * 255.0 + g * mix * 255.0) as u8;
        px[2] = ((px[2] as f32 / 255.0) * (1.0 - mix) * 255.0 + b * mix * 255.0) as u8;
    }
}

/// How far each pixel is from the subject, mapped through Focus Near/Far to `0..1` blur strength.
/// Distance is approximated by blurring the coverage at growing radii: a pixel next to the subject still sees some of it.
fn focus_ramp(cover: &[f32], w: usize, h: usize, p: &RawDevelopParams) -> Vec<f32> {
    let mut buf: Vec<[f32; 4]> = cover.iter().map(|&c| [c, 0.0, 0.0, 0.0]).collect();
    let r = ((w.max(h) as f32) * 0.06).max(1.0) as usize;
    box_blur(&mut buf, w, h, r);
    box_blur(&mut buf, w, h, r);
    let near = p.focus_near.clamp(0.0, 1.0);
    let far = p.focus_far.clamp(near + 0.01, 1.0);
    buf.iter()
        .map(|v| {
            // 1 next to the subject, falling towards 0 far away.
            let closeness = (v[0] * 2.2).clamp(0.0, 1.0);
            let dist = 1.0 - closeness;
            // Pixels closer than Focus Near stay mostly sharp; past Focus Far they get the full blur.
            0.25 + 0.75 * smoothstep(near * 0.6, far, dist)
        })
        .collect()
}

/// Applies the lens blur to `out` (RGBA8, `w`×`h`), in place.
pub fn apply(out: &mut [u8], w: u32, h: u32, p: &RawDevelopParams) {
    if w < 2 || h < 2 || out.len() < (w * h * 4) as usize {
        return;
    }
    let (wu, hu) = (w as usize, h as usize);
    let amount = (p.lens_blur_amount / 100.0).clamp(0.0, 1.0);
    let radius = amount * 0.045 * w.max(h) as f32;
    if radius < 0.75 {
        return;
    }
    let cover = subject_coverage(p, w, h);
    let ramp = focus_ramp(&cover, wu, hu, p);
    let boost = (p.bokeh_boost / 100.0).clamp(0.0, 1.0);

    // Premultiplied background-only buffer: subject pixels weigh nothing, highlights weigh more.
    let mut pre: Vec<[f32; 4]> = out
        .par_chunks_exact(4)
        .zip(cover.par_iter())
        .map(|(px, &c)| {
            let (r, g, b) = (px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
            // Linear-ish light for natural bokeh brightness.
            let (lr, lg, lb) = (r * r, g * g, b * b);
            let lum = 0.2126 * lr + 0.7152 * lg + 0.0722 * lb;
            let hi = smoothstep(0.55, 1.0, lum);
            let wgt = (1.0 - c).powf(2.0) * (1.0 + boost * 12.0 * hi);
            [lr * wgt, lg * wgt, lb * wgt, wgt]
        })
        .collect();

    // Small pre-blur fills the gaps between the sparse taps.
    let pre_r = (radius / 7.0).round() as usize;
    box_blur(&mut pre, wu, hu, pre_r.max(1));

    let taps = (24.0 + radius * 0.9).clamp(24.0, 72.0) as usize;
    let shape = p.lens_blur_shape;
    let kern = kernel(shape, taps);
    let cat = if shape == BokehShape::CatEye { 0.35 + 0.65 * (p.cat_eye / 100.0).clamp(0.0, 1.0) } else { (p.cat_eye / 100.0).clamp(0.0, 1.0) * 0.6 };
    let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
    let half_diag = (cx * cx + cy * cy).sqrt().max(1.0);

    let blurred: Vec<[f32; 3]> = (0..hu)
        .into_par_iter()
        .flat_map_iter(|y| {
            let pre = &pre;
            let kern = &kern;
            let ramp = &ramp;
            (0..wu).map(move |x| {
                let i = y * wu + x;
                let r = radius * ramp[i];
                // Cat-eye: towards the frame edges the aperture is clipped along the radial direction.
                let (rx, ry) = (x as f32 - cx, y as f32 - cy);
                let edge = (rx * rx + ry * ry).sqrt() / half_diag;
                let squash = 1.0 - cat * edge;
                let (ux, uy) = if edge > 1e-3 { (rx / (edge * half_diag), ry / (edge * half_diag)) } else { (1.0, 0.0) };
                let mut acc = [0.0f32; 4];
                for &(kx, ky, kw) in kern {
                    // Split the tap into radial and tangential parts and squash the radial one.
                    let along = kx * ux + ky * uy;
                    let across = -kx * uy + ky * ux;
                    let along = along * squash;
                    let dx = (along * ux - across * uy) * r;
                    let dy = (along * uy + across * ux) * r;
                    let sx = (x as f32 + dx).round().clamp(0.0, (wu - 1) as f32) as usize;
                    let sy = (y as f32 + dy).round().clamp(0.0, (hu - 1) as f32) as usize;
                    let s = pre[sy * wu + sx];
                    acc[0] += s[0] * kw;
                    acc[1] += s[1] * kw;
                    acc[2] += s[2] * kw;
                    acc[3] += s[3] * kw;
                }
                if acc[3] > 1e-5 { [acc[0] / acc[3], acc[1] / acc[3], acc[2] / acc[3]] } else { [-1.0, 0.0, 0.0] }
            })
        })
        .collect();

    // Feathered blend: a softened mask keeps hair and edges natural.
    let mut feather: Vec<[f32; 4]> = cover.iter().map(|&c| [c, 0.0, 0.0, 0.0]).collect();
    let fr = (radius * 0.18).round().max(1.0) as usize;
    box_blur(&mut feather, wu, hu, fr);

    out.par_chunks_exact_mut(4).enumerate().for_each(|(i, px)| {
        let b = blurred[i];
        if b[0] < 0.0 {
            return;
        }
        // Keep the subject sharp: the hard mask wins inside the subject, the feathered one at its edge.
        let subject = cover[i].max(feather[i][0] * 0.85);
        let s = (1.0 - subject).clamp(0.0, 1.0);
        for c in 0..3 {
            let sharp = px[c] as f32 / 255.0;
            let soft = b[c].max(0.0).sqrt();
            let v = sharp * (1.0 - s) + soft * s;
            px[c] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    });
}
