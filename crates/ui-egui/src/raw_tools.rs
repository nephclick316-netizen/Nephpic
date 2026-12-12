//! The RAW Developer's geometry and retouching, on straight RGBA8 pixels:
//!
//! - **Geometry**: one projective transform (rotation, vertical and horizontal perspective, aspect, scale, offset) plus
//!   lens distortion, and **Upright**: straight lines are found in the photo (gradient-guided Hough transform) and the
//!   rotation and perspective that make them vertical and level are solved for (Auto, Level, Vertical, Full), or the
//!   lines the user draws are used (Guided).
//! - **Remove**: spot healing and cloning (the best matching patch around each spot, colour-matched to its rim),
//!   automatic dust and blemish passes, removing a clicked person or object (content-aware fill), and reflection and
//!   glare reduction.
//! - **Red eye**: red, round pupils found automatically or placed by a click, desaturated and darkened.
//! - **Masks**: local adjustments through subject, background, sky, people, object, brush, linear and radial gradient,
//!   colour range and luminance range masks.
//!
//! Every position is stored relative to the image (`0..1`, radii relative to the longer side), so the preview and the
//! full-resolution result agree.

use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::raw_lens_blur::{MaskHandle, SubjectMask};

// ───────────────────────────── shared helpers ─────────────────────────────

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    if (e1 - e0).abs() < f32::EPSILON {
        return if x < e0 { 0.0 } else { 1.0 };
    }
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lum(r: f32, g: f32, b: f32) -> f32 {
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

/// `rgba` reduced so its longer side is at most `max_side` (box average), as straight RGB floats.
fn analysis_rgb(rgba: &[u8], w: u32, h: u32, max_side: u32) -> (usize, usize, Vec<[f32; 3]>) {
    let (w, h) = (w as usize, h as usize);
    if w == 0 || h == 0 || rgba.len() < w * h * 4 {
        return (0, 0, Vec::new());
    }
    let step = (w.max(h) as f32 / max_side as f32).ceil().max(1.0) as usize;
    let (aw, ah) = (w.div_ceil(step), h.div_ceil(step));
    let mut out = vec![[0.0f32; 3]; aw * ah];
    for (ay, row) in out.chunks_mut(aw).enumerate() {
        for (ax, px) in row.iter_mut().enumerate() {
            let mut acc = [0.0f32; 3];
            let mut n: f32 = 0.0;
            for y in ay * step..((ay + 1) * step).min(h) {
                for x in ax * step..((ax + 1) * step).min(w) {
                    let i = (y * w + x) * 4;
                    acc[0] += rgba[i] as f32;
                    acc[1] += rgba[i + 1] as f32;
                    acc[2] += rgba[i + 2] as f32;
                    n += 1.0;
                }
            }
            let n = n.max(1.0) * 255.0;
            *px = [acc[0] / n, acc[1] / n, acc[2] / n];
        }
    }
    (aw, ah, out)
}

/// Separable box blur of a single channel (two passes ≈ a soft Gaussian).
fn blur1(src: &[f32], w: usize, h: usize, r: usize) -> Vec<f32> {
    if r == 0 || w == 0 || h == 0 {
        return src.to_vec();
    }
    let mut a = src.to_vec();
    let mut b = vec![0.0f32; src.len()];
    for _ in 0..2 {
        for y in 0..h {
            let row = &a[y * w..(y + 1) * w];
            let mut acc: f32 = row[..=r.min(w - 1)].iter().sum();
            for x in 0..w {
                let lo = x.saturating_sub(r);
                let hi = (x + r).min(w - 1);
                b[y * w + x] = acc / (hi - lo + 1) as f32;
                if x + r + 1 < w {
                    acc += row[x + r + 1];
                }
                if x >= r {
                    acc -= row[x - r];
                }
            }
        }
        for x in 0..w {
            let mut acc = 0.0;
            for y in 0..=r.min(h - 1) {
                acc += b[y * w + x];
            }
            for y in 0..h {
                let lo = y.saturating_sub(r);
                let hi = (y + r).min(h - 1);
                a[y * w + x] = acc / (hi - lo + 1) as f32;
                if y + r + 1 < h {
                    acc += b[(y + r + 1) * w + x];
                }
                if y >= r {
                    acc -= b[(y - r) * w + x];
                }
            }
        }
    }
    a
}

/// Connected components (4-neighbour) of `on`: each as its pixel list.
fn components(on: &[bool], w: usize, h: usize, max_area: usize) -> Vec<Vec<(usize, usize)>> {
    let mut seen = vec![false; on.len()];
    let mut out = Vec::new();
    let mut stack = Vec::new();
    for start in 0..on.len() {
        if !on[start] || seen[start] {
            continue;
        }
        let mut comp = Vec::new();
        let mut too_big = false;
        seen[start] = true;
        stack.push(start);
        while let Some(i) = stack.pop() {
            let (x, y) = (i % w, i / w);
            if comp.len() <= max_area {
                comp.push((x, y));
            } else {
                too_big = true;
            }
            let mut visit = |j: usize| {
                if on[j] && !seen[j] {
                    seen[j] = true;
                    stack.push(j);
                }
            };
            if x > 0 {
                visit(i - 1);
            }
            if x + 1 < w {
                visit(i + 1);
            }
            if y > 0 {
                visit(i - w);
            }
            if y + 1 < h {
                visit(i + w);
            }
        }
        if !too_big {
            out.push(comp);
        }
    }
    out
}

fn bbox(comp: &[(usize, usize)]) -> (usize, usize, usize, usize) {
    let (mut x0, mut y0, mut x1, mut y1) = (usize::MAX, usize::MAX, 0, 0);
    for &(x, y) in comp {
        x0 = x0.min(x);
        y0 = y0.min(y);
        x1 = x1.max(x);
        y1 = y1.max(y);
    }
    (x0, y0, x1, y1)
}

/// Bilinear sample of straight RGBA8 at pixel position `(x, y)` (pixel centres at `.5`); `None` outside.
fn sample(src: &[u8], w: usize, h: usize, x: f32, y: f32) -> Option<[f32; 4]> {
    let fx = x - 0.5;
    let fy = y - 0.5;
    if fx < -0.5 || fy < -0.5 || fx > w as f32 - 0.5 || fy > h as f32 - 0.5 {
        return None;
    }
    let x0 = (fx.floor().max(0.0) as usize).min(w - 1);
    let y0 = (fy.floor().max(0.0) as usize).min(h - 1);
    let x1 = (x0 + 1).min(w - 1);
    let y1 = (y0 + 1).min(h - 1);
    let tx = (fx - x0 as f32).clamp(0.0, 1.0);
    let ty = (fy - y0 as f32).clamp(0.0, 1.0);
    let mut out = [0.0; 4];
    for (c, o) in out.iter_mut().enumerate() {
        let at = |xx: usize, yy: usize| src[(yy * w + xx) * 4 + c] as f32;
        let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
        let bot = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
        *o = top * (1.0 - ty) + bot * ty;
    }
    Some(out)
}

// ───────────────────────────── geometry ─────────────────────────────

/// Upright: how perspective is corrected automatically.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum UprightMode {
    #[default]
    Off,
    Auto,
    Level,
    Vertical,
    Full,
    Guided,
}

impl UprightMode {
    pub const ALL: [UprightMode; 6] = [UprightMode::Off, UprightMode::Auto, UprightMode::Level, UprightMode::Vertical, UprightMode::Full, UprightMode::Guided];

    pub fn label(self) -> &'static str {
        match self {
            UprightMode::Off => "Off",
            UprightMode::Auto => "Auto",
            UprightMode::Level => "Level",
            UprightMode::Vertical => "Vertical",
            UprightMode::Full => "Full",
            UprightMode::Guided => "Guided",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            UprightMode::Off => "No automatic correction",
            UprightMode::Auto => "Balanced perspective correction: levels the photo and straightens lines without extreme distortion",
            UprightMode::Level => "Level corrections only: rotates so the horizon and verticals are level",
            UprightMode::Vertical => "Level and vertical perspective: converging verticals become parallel",
            UprightMode::Full => "Level, vertical and horizontal perspective corrections together",
            UprightMode::Guided => "Draw two to four lines on the photo along edges that should be straight; the correction follows them",
        }
    }
}

/// The geometry settings, in slider units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Geo {
    pub rotate: f32,
    pub vertical: f32,
    pub horizontal: f32,
    pub scale: f32,
    pub aspect: f32,
    pub offset_x: f32,
    pub offset_y: f32,
    pub distortion: f32,
}

impl Default for Geo {
    fn default() -> Self {
        Self { rotate: 0.0, vertical: 0.0, horizontal: 0.0, scale: 100.0, aspect: 0.0, offset_x: 0.0, offset_y: 0.0, distortion: 0.0 }
    }
}

impl Geo {
    pub fn is_identity(&self) -> bool {
        self.rotate.abs() < 0.01
            && self.vertical.abs() < 0.01
            && self.horizontal.abs() < 0.01
            && (self.scale - 100.0).abs() < 0.01
            && self.aspect.abs() < 0.01
            && self.offset_x.abs() < 0.01
            && self.offset_y.abs() < 0.01
            && self.distortion.abs() < 0.01
    }
}

type M3 = [[f64; 3]; 3];

fn mul(a: &M3, b: &M3) -> M3 {
    let mut o = [[0.0; 3]; 3];
    for (i, row) in o.iter_mut().enumerate() {
        for (j, v) in row.iter_mut().enumerate() {
            *v = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    o
}

fn inv(m: &M3) -> Option<M3> {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    if det.abs() < 1e-12 {
        return None;
    }
    let d = 1.0 / det;
    Some([
        [(m[1][1] * m[2][2] - m[1][2] * m[2][1]) * d, (m[0][2] * m[2][1] - m[0][1] * m[2][2]) * d, (m[0][1] * m[1][2] - m[0][2] * m[1][1]) * d],
        [(m[1][2] * m[2][0] - m[1][0] * m[2][2]) * d, (m[0][0] * m[2][2] - m[0][2] * m[2][0]) * d, (m[0][2] * m[1][0] - m[0][0] * m[1][2]) * d],
        [(m[1][0] * m[2][1] - m[1][1] * m[2][0]) * d, (m[0][1] * m[2][0] - m[0][0] * m[2][1]) * d, (m[0][0] * m[1][1] - m[0][1] * m[1][0]) * d],
    ])
}

fn project(m: &M3, x: f64, y: f64) -> Option<(f64, f64)> {
    let z = m[2][0] * x + m[2][1] * y + m[2][2];
    if z <= 1e-6 {
        return None;
    }
    Some(((m[0][0] * x + m[0][1] * y + m[0][2]) / z, (m[1][0] * x + m[1][1] * y + m[1][2]) / z))
}

/// Source → output, in the image's unit frame (centred, in units of the longer side).
fn forward(g: &Geo) -> M3 {
    let pv = (g.vertical / 100.0 * 0.9) as f64;
    let ph = (g.horizontal / 100.0 * 0.9) as f64;
    let p = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [ph, pv, 1.0]];
    let a = (g.rotate as f64).to_radians();
    let r = [[a.cos(), -a.sin(), 0.0], [a.sin(), a.cos(), 0.0], [0.0, 0.0, 1.0]];
    let s = (g.scale as f64 / 100.0).clamp(0.25, 4.0);
    let asp = (g.aspect as f64 / 200.0).clamp(-0.45, 0.45);
    let sc = [[s * (1.0 + asp), 0.0, 0.0], [0.0, s * (1.0 - asp), 0.0], [0.0, 0.0, 1.0]];
    let t = [[1.0, 0.0, g.offset_x as f64 / 100.0 * 0.5], [0.0, 1.0, g.offset_y as f64 / 100.0 * 0.5], [0.0, 0.0, 1.0]];
    mul(&t, &mul(&sc, &mul(&r, &p)))
}

/// The unit frame of a `w`×`h` image.
#[derive(Clone, Copy)]
struct Frame {
    w: f64,
    h: f64,
    m: f64,
}

impl Frame {
    fn new(w: u32, h: u32) -> Self {
        Self { w: w as f64, h: h as f64, m: w.max(h).max(1) as f64 }
    }
    fn unit_of_norm(&self, u: f64, v: f64) -> (f64, f64) {
        ((u - 0.5) * self.w / self.m, (v - 0.5) * self.h / self.m)
    }
    fn norm_of_unit(&self, x: f64, y: f64) -> (f64, f64) {
        (x * self.m / self.w + 0.5, y * self.m / self.h + 0.5)
    }
    fn half(&self) -> (f64, f64) {
        (self.w / self.m * 0.5, self.h / self.m * 0.5)
    }
}

fn undistort(g: &Geo, x: f64, y: f64) -> (f64, f64) {
    if g.distortion.abs() < 0.01 {
        return (x, y);
    }
    let k = -(g.distortion as f64) / 100.0 * 0.45;
    let f = 1.0 + k * (x * x + y * y) * 2.0;
    (x * f, y * f)
}

/// Where output point `(u, v)` (normalized) comes from in the source (normalized); `None` when it has no source.
pub fn source_point(g: &Geo, w: u32, h: u32, u: f32, v: f32) -> Option<(f32, f32)> {
    let fr = Frame::new(w, h);
    let back = inv(&forward(g))?;
    let (x, y) = fr.unit_of_norm(u as f64, v as f64);
    let (sx, sy) = project(&back, x, y)?;
    let (sx, sy) = undistort(g, sx, sy);
    let (nu, nv) = fr.norm_of_unit(sx, sy);
    Some((nu as f32, nv as f32))
}

/// Where source point `(u, v)` (normalized) lands in the output (normalized), lens distortion aside.
pub fn output_point(g: &Geo, w: u32, h: u32, u: f32, v: f32) -> Option<(f32, f32)> {
    let fr = Frame::new(w, h);
    let (x, y) = fr.unit_of_norm(u as f64, v as f64);
    let (ox, oy) = project(&forward(g), x, y)?;
    let (nu, nv) = fr.norm_of_unit(ox, oy);
    Some((nu as f32, nv as f32))
}

/// `src` (`w`×`h`, straight RGBA8) through the geometry; pixels with no source are transparent.
pub fn warp(src: &[u8], w: u32, h: u32, g: &Geo) -> Vec<u8> {
    let (wu, hu) = (w as usize, h as usize);
    let mut out = vec![0u8; wu * hu * 4];
    let fr = Frame::new(w, h);
    let Some(back) = inv(&forward(g)) else { return src.to_vec() };
    for y in 0..hu {
        for x in 0..wu {
            let (ux, uy) = fr.unit_of_norm((x as f64 + 0.5) / fr.w, (y as f64 + 0.5) / fr.h);
            let Some((sx, sy)) = project(&back, ux, uy) else { continue };
            let (sx, sy) = undistort(g, sx, sy);
            let (nu, nv) = fr.norm_of_unit(sx, sy);
            if let Some(px) = sample(src, wu, hu, (nu * fr.w) as f32, (nv * fr.h) as f32) {
                let i = (y * wu + x) * 4;
                for c in 0..4 {
                    out[i + c] = px[c].round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
    out
}

/// A straight line segment in the source's unit frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seg {
    pub a: (f64, f64),
    pub b: (f64, f64),
}

impl Seg {
    fn len(&self) -> f64 {
        ((self.b.0 - self.a.0).powi(2) + (self.b.1 - self.a.1).powi(2)).sqrt()
    }
    fn vertical(&self) -> bool {
        (self.b.1 - self.a.1).abs() > (self.b.0 - self.a.0).abs()
    }
}

/// A guide drawn in normalized source coordinates `[x0, y0, x1, y1]` as a segment of the unit frame.
pub fn guide_seg(gd: [f32; 4], w: u32, h: u32) -> Seg {
    let fr = Frame::new(w, h);
    Seg { a: fr.unit_of_norm(gd[0] as f64, gd[1] as f64), b: fr.unit_of_norm(gd[2] as f64, gd[3] as f64) }
}

/// Straight lines of `rgba` that are within 35° of vertical or horizontal, in the unit frame.
pub fn detect_lines(rgba: &[u8], w: u32, h: u32) -> Vec<Seg> {
    let (aw, ah, rgb) = analysis_rgb(rgba, w, h, 512);
    if aw < 16 || ah < 16 {
        return Vec::new();
    }
    let gray: Vec<f32> = rgb.iter().map(|p| lum(p[0], p[1], p[2])).collect();
    let g = blur1(&gray, aw, ah, 1);
    let mut mag = vec![0.0f32; aw * ah];
    let mut phi = vec![0.0f32; aw * ah];
    for y in 1..ah - 1 {
        for x in 1..aw - 1 {
            let at = |dx: isize, dy: isize| g[((y as isize + dy) as usize) * aw + (x as isize + dx) as usize];
            let gx = (at(1, -1) + 2.0 * at(1, 0) + at(1, 1)) - (at(-1, -1) + 2.0 * at(-1, 0) + at(-1, 1));
            let gy = (at(-1, 1) + 2.0 * at(0, 1) + at(1, 1)) - (at(-1, -1) + 2.0 * at(0, -1) + at(1, -1));
            mag[y * aw + x] = (gx * gx + gy * gy).sqrt();
            phi[y * aw + x] = gy.atan2(gx).to_degrees().rem_euclid(180.0);
        }
    }
    let mut sorted: Vec<f32> = mag.iter().copied().filter(|m| *m > 0.0).collect();
    if sorted.is_empty() {
        return Vec::new();
    }
    sorted.sort_by(f32::total_cmp);
    let thr = sorted[(sorted.len() as f32 * 0.88) as usize].max(0.12);
    let edges: Vec<(f32, f32, f32)> = (0..aw * ah).filter(|&i| mag[i] >= thr).map(|i| ((i % aw) as f32, (i / aw) as f32, phi[i])).collect();

    // Hough over normal angles near 0°/180° (vertical lines) and 90° (horizontal lines), 0.5° bins.
    const BINS: usize = 360;
    let diag = ((aw * aw + ah * ah) as f32).sqrt().ceil() as usize;
    let rho_n = diag * 2 + 1;
    let usable = |deg: f32| {
        let d = deg.rem_euclid(180.0);
        d <= 35.0 || d >= 145.0 || (55.0..=125.0).contains(&d)
    };
    let trig: Vec<(f32, f32)> = (0..BINS).map(|t| ((t as f32 * 0.5).to_radians().cos(), (t as f32 * 0.5).to_radians().sin())).collect();
    let mut acc = vec![0u32; BINS * rho_n];
    for &(x, y, p) in &edges {
        if !usable(p) {
            continue;
        }
        for d in -10..=10 {
            let deg = (p + d as f32 * 0.5).rem_euclid(180.0);
            let t = ((deg * 2.0).round() as usize) % BINS;
            let (c, s) = trig[t];
            let rho = (x * c + y * s).round() as isize + diag as isize;
            if rho >= 0 && (rho as usize) < rho_n {
                acc[t * rho_n + rho as usize] += 1;
            }
        }
    }
    let dim = aw.max(ah) as f32;
    let min_votes = (0.07 * aw.min(ah) as f32).max(14.0) as u32;
    let fr = Frame::new(aw as u32, ah as u32);
    let mut lines = Vec::new();
    for _ in 0..48 {
        let Some((best, &votes)) = acc.iter().enumerate().max_by_key(|(_, v)| **v) else { break };
        if votes < min_votes {
            break;
        }
        let (t, r) = (best / rho_n, best % rho_n);
        // Suppress the peak's neighbourhood (wrapping in angle).
        for dt in -6isize..=6 {
            let tt = (t as isize + dt).rem_euclid(BINS as isize) as usize;
            for dr in -8isize..=8 {
                let rr = r as isize + dr;
                if rr >= 0 && (rr as usize) < rho_n {
                    acc[tt * rho_n + rr as usize] = 0;
                }
            }
        }
        let (c, s) = trig[t];
        let rho = r as f32 - diag as f32;
        let deg = t as f32 * 0.5;
        // The supporting edge pixels and their extent along the line: the longest dense run.
        let mut ts: Vec<f32> = edges
            .iter()
            .filter(|(x, y, p)| {
                let d = (p - deg).rem_euclid(180.0);
                (x * c + y * s - rho).abs() < 1.5 && (d < 6.0 || d > 174.0)
            })
            .map(|(x, y, _)| -x * s + y * c)
            .collect();
        if ts.len() < min_votes as usize / 2 {
            continue;
        }
        ts.sort_by(f32::total_cmp);
        let gap = (0.025 * dim).max(4.0);
        let (mut best_run, mut run_start) = ((0usize, 0usize), 0usize);
        for i in 1..=ts.len() {
            if i == ts.len() || ts[i] - ts[i - 1] > gap {
                if ts[i - 1] - ts[run_start] > ts[best_run.1] - ts[best_run.0] {
                    best_run = (run_start, i - 1);
                }
                run_start = i;
            }
        }
        let (t0, t1) = (ts[best_run.0], ts[best_run.1]);
        let count = best_run.1 - best_run.0 + 1;
        if t1 - t0 < 0.09 * dim || (count as f32) < 0.45 * (t1 - t0) {
            continue;
        }
        let pt = |tt: f32| (rho * c - tt * s, rho * s + tt * c);
        let (a, b) = (pt(t0), pt(t1));
        lines.push(Seg {
            a: fr.unit_of_norm((a.0 as f64 + 0.5) / aw as f64, (a.1 as f64 + 0.5) / ah as f64),
            b: fr.unit_of_norm((b.0 as f64 + 0.5) / aw as f64, (b.1 as f64 + 0.5) / ah as f64),
        });
    }
    lines
}

fn upright_cost(lines: &[Seg], x: [f32; 3], wv: f64, wh: f64, reg: f64) -> f64 {
    let m = forward(&Geo { rotate: x[0], vertical: x[1], horizontal: x[2], ..Geo::default() });
    let mut cost = 0.0;
    for l in lines {
        let (Some(a), Some(b)) = (project(&m, l.a.0, l.a.1), project(&m, l.b.0, l.b.1)) else { return f64::MAX };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-9);
        let weight = l.len();
        cost += if l.vertical() { wv * (dx / len).powi(2) * weight } else { wh * (dy / len).powi(2) * weight };
    }
    cost + reg * ((x[1] as f64 / 100.0).powi(2) + (x[2] as f64 / 100.0).powi(2))
}

/// The rotation, vertical and horizontal perspective (slider units) that `mode` gives for `lines`; `None` when there
/// are not enough lines to tell.
pub fn solve_upright(mode: UprightMode, lines: &[Seg]) -> Option<[f32; 3]> {
    let (free, wv, wh, reg): (&[usize], f64, f64, f64) = match mode {
        UprightMode::Off => return Some([0.0; 3]),
        UprightMode::Level => (&[0], 1.0, 1.0, 0.0),
        UprightMode::Vertical => (&[0, 1], 1.0, 0.25, 0.01),
        UprightMode::Full => (&[0, 1, 2], 1.0, 1.0, 0.002),
        UprightMode::Auto => (&[0, 1, 2], 1.0, 1.0, 0.25),
        UprightMode::Guided => (&[0, 1, 2], 1.0, 1.0, 0.01),
    };
    let needed = if mode == UprightMode::Guided { 2 } else { 1 };
    if lines.len() < needed {
        return None;
    }
    let total = lines.iter().map(Seg::len).sum::<f64>().max(1e-9);
    let reg = reg * total;
    let bounds = [45.0f32, 100.0, 100.0];
    let mut x = [0.0f32; 3];
    let mut best = upright_cost(lines, x, wv, wh, reg);
    for step in [12.0f32, 6.0, 3.0, 1.5, 0.75, 0.35, 0.15, 0.06] {
        for _ in 0..40 {
            let mut improved = false;
            for &i in free {
                for d in [-step, step] {
                    let mut y = x;
                    y[i] = (y[i] + d).clamp(-bounds[i], bounds[i]);
                    let c = upright_cost(lines, y, wv, wh, reg);
                    if c < best {
                        best = c;
                        x = y;
                        improved = true;
                    }
                }
            }
            if !improved {
                break;
            }
        }
    }
    Some(x)
}

/// The smallest scale (slider %) at which `g` leaves no empty area along the frame's edges ("Constrain Crop").
pub fn constrain_scale(g: &Geo, w: u32, h: u32) -> f32 {
    let fr = Frame::new(w, h);
    let (hw, hh) = fr.half();
    let covers = |s: f32| {
        let gg = Geo { scale: s, ..*g };
        let Some(back) = inv(&forward(&gg)) else { return false };
        (0..32).all(|i| {
            let t = (i % 8) as f64 / 8.0;
            let (x, y) = match i / 8 {
                0 => (-hw + 2.0 * hw * t, -hh),
                1 => (hw, -hh + 2.0 * hh * t),
                2 => (hw - 2.0 * hw * t, hh),
                _ => (-hw, hh - 2.0 * hh * t),
            };
            project(&back, x, y).is_some_and(|(sx, sy)| {
                let (sx, sy) = undistort(&gg, sx, sy);
                sx.abs() <= hw + 1e-6 && sy.abs() <= hh + 1e-6
            })
        })
    };
    let base = g.scale.max(25.0);
    if covers(base) {
        return base;
    }
    let (mut lo, mut hi) = (base, 400.0f32);
    if !covers(hi) {
        return base;
    }
    for _ in 0..24 {
        let mid = (lo + hi) * 0.5;
        if covers(mid) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi.ceil()
}

// ───────────────────────────── spot healing & distraction removal ─────────────────────────────

/// A healed or cloned spot: centre (normalized) and radius (relative to the longer side).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// Copy the source patch as is, without matching it to the spot's surroundings.
    #[serde(default)]
    pub clone: bool,
}

/// Heals (or clones) every spot of `spots` into `buf` (`w`×`h`, straight RGBA8).
pub fn heal_spots(buf: &mut [u8], w: u32, h: u32, spots: &[Spot]) {
    let (wu, hu) = (w as usize, h as usize);
    if wu < 4 || hu < 4 {
        return;
    }
    let m = wu.max(hu) as f32;
    for sp in spots {
        let orig = buf.to_vec();
        let (cx, cy) = (sp.x * wu as f32, sp.y * hu as f32);
        let r = (sp.r * m).max(1.5);
        // The rim around the spot, sampled at 48 angles.
        const N: usize = 48;
        let rim = |ox: f32, oy: f32| -> Option<Vec<[f32; 3]>> {
            (0..N)
                .map(|i| {
                    let a = i as f32 / N as f32 * std::f32::consts::TAU;
                    let mut acc = [0.0f32; 3];
                    for rr in [1.15f32, 1.4] {
                        let p = sample(&orig, wu, hu, cx + ox + a.cos() * r * rr, cy + oy + a.sin() * r * rr)?;
                        for c in 0..3 {
                            acc[c] += p[c] * 0.5;
                        }
                    }
                    Some(acc)
                })
                .collect()
        };
        let Some(target) = rim(0.0, 0.0) else { continue };
        // The best source patch: the rim that matches most closely, searched on rings around the spot.
        let mut best: Option<(f32, f32, f32)> = None;
        for k in 0..24 {
            let a = k as f32 / 24.0 * std::f32::consts::TAU;
            for dist in [2.3f32, 3.0, 4.0, 5.5] {
                let (ox, oy) = (a.cos() * r * dist, a.sin() * r * dist);
                let (sx, sy) = (cx + ox, cy + oy);
                if sx < r * 1.5 || sy < r * 1.5 || sx > wu as f32 - r * 1.5 || sy > hu as f32 - r * 1.5 {
                    continue;
                }
                let Some(cand) = rim(ox, oy) else { continue };
                let ssd: f32 = cand.iter().zip(&target).map(|(p, q)| (0..3).map(|c| (p[c] - q[c]).powi(2)).sum::<f32>()).sum::<f32>() * (1.0 + 0.04 * dist);
                if best.is_none_or(|b| ssd < b.2) {
                    best = Some((ox, oy, ssd));
                }
            }
        }
        // Per-angle colour offsets between the spot's rim and the source's rim, smoothed: the patch blends in.
        let offsets: Vec<[f32; 3]> = match best {
            Some((ox, oy, _)) if !sp.clone => {
                let src_rim = rim(ox, oy).unwrap_or_else(|| target.clone());
                let raw: Vec<[f32; 3]> = target.iter().zip(&src_rim).map(|(t, s)| [t[0] - s[0], t[1] - s[1], t[2] - s[2]]).collect();
                (0..N)
                    .map(|i| {
                        let mut acc = [0.0f32; 3];
                        for d in -3isize..=3 {
                            let j = (i as isize + d).rem_euclid(N as isize) as usize;
                            for c in 0..3 {
                                acc[c] += raw[j][c] / 7.0;
                            }
                        }
                        acc
                    })
                    .collect()
            }
            _ => vec![[0.0; 3]; N],
        };
        let mean_rim: [f32; 3] = {
            let mut acc = [0.0; 3];
            for t in &target {
                for c in 0..3 {
                    acc[c] += t[c] / N as f32;
                }
            }
            acc
        };
        let reach = r * 1.25;
        let (x0, x1) = ((cx - reach).floor().max(0.0) as usize, ((cx + reach).ceil() as usize).min(wu - 1));
        let (y0, y1) = ((cy - reach).floor().max(0.0) as usize, ((cy + reach).ceil() as usize).min(hu - 1));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let (dx, dy) = (x as f32 + 0.5 - cx, y as f32 + 0.5 - cy);
                let d = (dx * dx + dy * dy).sqrt() / r;
                if d > 1.25 {
                    continue;
                }
                let alpha = 1.0 - smoothstep(0.8, 1.25, d);
                let i = (y * wu + x) * 4;
                let patch: [f32; 3] = match best {
                    Some((ox, oy, _)) => {
                        let Some(p) = sample(&orig, wu, hu, x as f32 + 0.5 + ox, y as f32 + 0.5 + oy) else { continue };
                        let ang = dy.atan2(dx).rem_euclid(std::f32::consts::TAU) / std::f32::consts::TAU * N as f32;
                        let j = (ang as usize) % N;
                        let off = offsets[j];
                        let t = d.min(1.0);
                        let mean_off = offsets.iter().fold([0.0f32; 3], |mut a, o| {
                            for c in 0..3 {
                                a[c] += o[c] / N as f32;
                            }
                            a
                        });
                        [0, 1, 2].map(|c| p[c] + mean_off[c] * (1.0 - t) + off[c] * t)
                    }
                    None => mean_rim,
                };
                for c in 0..3 {
                    let v = orig[i + c] as f32 * (1.0 - alpha) + patch[c] * alpha;
                    buf[i + c] = v.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

fn skin(p: [f32; 3]) -> bool {
    let [r, g, b] = p;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    r > 0.25 && r > g && g > b * 0.85 && (max - min) > 0.06 && (max - min) / max.max(1e-3) < 0.75 && (r - g) < 0.45
}

/// Small isolated specks (dust and sensor spots) or, with `blemishes`, small spots on skin, as spots to heal.
pub fn detect_spots(rgba: &[u8], w: u32, h: u32, blemishes: bool) -> Vec<Spot> {
    let (aw, ah, rgb) = analysis_rgb(rgba, w, h, 1024);
    if aw < 16 || ah < 16 {
        return Vec::new();
    }
    let dim = aw.max(ah) as f32;
    let l: Vec<f32> = rgb.iter().map(|p| lum(p[0], p[1], p[2])).collect();
    let radius = (dim * 0.012).max(3.0) as usize;
    let bl = blur1(&l, aw, ah, radius);
    let red: Vec<f32> = rgb.iter().map(|p| p[0] - p[1]).collect();
    let red_bl = blur1(&red, aw, ah, radius);
    // Texture: local mean of gradient magnitude, to skip detailed areas (hair, foliage, text).
    let mut grad = vec![0.0f32; aw * ah];
    for y in 1..ah - 1 {
        for x in 1..aw - 1 {
            let i = y * aw + x;
            grad[i] = (bl[i + 1] - bl[i - 1]).abs() + (bl[i + aw] - bl[i - aw]).abs();
        }
    }
    let tex = blur1(&grad, aw, ah, radius);
    let mut tsorted = tex.clone();
    tsorted.sort_by(f32::total_cmp);
    let tex_limit = tsorted[tsorted.len() / 2] * 2.5 + 0.004;
    let thr = if blemishes { 0.03 } else { 0.045 };
    let on: Vec<bool> = (0..aw * ah)
        .map(|i| {
            let dark = l[i] - bl[i] < -thr;
            let reddish = blemishes && red[i] - red_bl[i] > 0.05;
            (dark || reddish) && tex[i] < tex_limit && (!blemishes || skin(rgb[i]))
        })
        .collect();
    let max_side = if blemishes { dim * 0.025 } else { dim * 0.012 };
    let max_area = (max_side * max_side) as usize;
    let mut spots = Vec::new();
    for comp in components(&on, aw, ah, max_area) {
        if comp.len() < 2 {
            continue;
        }
        let (x0, y0, x1, y1) = bbox(&comp);
        let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
        if bw.max(bh) > max_side || bw.max(bh) / bw.min(bh) > 3.0 {
            continue;
        }
        let r = (bw.max(bh) * 0.5 + 1.5) * 1.5 / dim;
        spots.push(Spot { x: (x0 as f32 + x1 as f32 + 1.0) * 0.5 / aw as f32, y: (y0 as f32 + y1 as f32 + 1.0) * 0.5 / ah as f32, r, clone: false });
        if spots.len() >= 300 {
            break;
        }
    }
    spots
}

/// Fills the area `mask` covers (a person or object to remove) from its surroundings.
pub fn remove_region(buf: &mut [u8], w: u32, h: u32, mask: &SubjectMask) {
    let (wu, hu) = (w as usize, h as usize);
    if wu < 4 || hu < 4 {
        return;
    }
    let mut hole = vec![false; wu * hu];
    for y in 0..hu {
        for x in 0..wu {
            hole[y * wu + x] = mask.sample((x as f32 + 0.5) / wu as f32, (y as f32 + 0.5) / hu as f32) > 0.3;
        }
    }
    // Grow the hole a little so the object's soft edge and shadow fringe go too.
    let grow = ((wu.max(hu) as f32) * 0.004).ceil().max(2.0) as usize;
    let grown: Vec<f32> = blur1(&hole.iter().map(|&b| if b { 1.0 } else { 0.0 }).collect::<Vec<_>>(), wu, hu, grow);
    let hole: Vec<bool> = grown.iter().map(|&v| v > 0.02).collect();
    let Some((x0, y0, x1, y1)) = hole.iter().enumerate().filter(|(_, b)| **b).fold(None, |acc: Option<(usize, usize, usize, usize)>, (i, _)| {
        let (x, y) = (i % wu, i / wu);
        Some(acc.map_or((x, y, x, y), |(a, b, c, d)| (a.min(x), b.min(y), c.max(x), d.max(y))))
    }) else {
        return;
    };
    let pad = (x1 - x0).max(y1 - y0).max(16);
    let (wx0, wy0) = (x0.saturating_sub(pad), y0.saturating_sub(pad));
    let (wx1, wy1) = ((x1 + pad).min(wu - 1), (y1 + pad).min(hu - 1));
    let (ww, wh) = (wx1 - wx0 + 1, wy1 - wy0 + 1);
    let mut img = Vec::with_capacity(ww * wh * 3);
    let mut hole_w = Vec::with_capacity(ww * wh);
    for y in wy0..=wy1 {
        for x in wx0..=wx1 {
            let i = (y * wu + x) * 4;
            img.extend([buf[i] as f32 / 255.0, buf[i + 1] as f32 / 255.0, buf[i + 2] as f32 / 255.0]);
            hole_w.push(hole[y * wu + x]);
        }
    }
    let source: Vec<bool> = hole_w.iter().map(|h| !h).collect();
    let filled = nephpic_algo::content_aware::fill(ww, wh, 3, &img, &hole_w, &source, &nephpic_algo::content_aware::FillOptions::default());
    for y in 0..wh {
        for x in 0..ww {
            let k = y * ww + x;
            if !hole_w[k] {
                continue;
            }
            let i = ((y + wy0) * wu + x + wx0) * 4;
            for c in 0..3 {
                buf[i + c] = (filled[k * 3 + c] * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

/// Lifts the bright, low-contrast veil of reflections and glare (`amount` 0..100).
pub fn reduce_reflections(buf: &mut [u8], w: u32, h: u32, amount: f32) {
    let (wu, hu) = (w as usize, h as usize);
    if amount <= 0.5 || wu == 0 || hu == 0 {
        return;
    }
    let dark: Vec<f32> = buf.as_chunks::<4>().0.iter().map(|p| p[0].min(p[1]).min(p[2]) as f32 / 255.0).collect();
    let veil = blur1(&dark, wu, hu, ((wu.max(hu) as f32) * 0.03).max(2.0) as usize);
    let k = amount / 100.0 * 0.85;
    for (px, v) in buf.as_chunks_mut::<4>().0.iter_mut().zip(veil) {
        let t = (v * k).min(0.8);
        for c in px.iter_mut().take(3) {
            let x = *c as f32 / 255.0;
            *c = (((x - t) / (1.0 - t)).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

// ───────────────────────────── red eye ─────────────────────────────

/// A pupil to correct: centre (normalized) and radius (relative to the longer side).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Eye {
    pub x: f32,
    pub y: f32,
    pub r: f32,
}

/// Red, round pupils (flash red eye) in `rgba`.
pub fn detect_red_eyes(rgba: &[u8], w: u32, h: u32) -> Vec<Eye> {
    let (aw, ah, rgb) = analysis_rgb(rgba, w, h, 1024);
    if aw < 16 || ah < 16 {
        return Vec::new();
    }
    let dim = aw.max(ah) as f32;
    let on: Vec<bool> = rgb.iter().map(|&[r, g, b]| r > 0.2 && r - g.max(b) > 0.12 && r / (g.max(b) + 0.02) > 1.7).collect();
    let max_side = dim * 0.05;
    let mut found: Vec<(f32, Eye)> = components(&on, aw, ah, (max_side * max_side) as usize)
        .into_iter()
        .filter_map(|comp| {
            let (x0, y0, x1, y1) = bbox(&comp);
            let (bw, bh) = ((x1 - x0 + 1) as f32, (y1 - y0 + 1) as f32);
            let side = bw.max(bh);
            let fill = comp.len() as f32 / (bw * bh);
            (side >= (dim * 0.003).max(2.0) && side <= max_side && side / bw.min(bh) < 1.8 && fill > 0.45).then(|| {
                let eye = Eye { x: (x0 as f32 + x1 as f32 + 1.0) * 0.5 / aw as f32, y: (y0 as f32 + y1 as f32 + 1.0) * 0.5 / ah as f32, r: side * 0.5 * 1.2 / dim };
                (fill * (comp.len() as f32).sqrt(), eye)
            })
        })
        .collect();
    found.sort_by(|a, b| b.0.total_cmp(&a.0));
    found.into_iter().take(8).map(|(_, e)| e).collect()
}

/// Takes the red out of each pupil of `eyes` and darkens it (`pupil` scales the area, `darken` 0..100).
pub fn fix_red_eyes(buf: &mut [u8], w: u32, h: u32, eyes: &[Eye], pupil: f32, darken: f32) {
    let (wu, hu) = (w as usize, h as usize);
    let m = wu.max(hu) as f32;
    for e in eyes {
        let r = (e.r * m * (0.6 + pupil / 100.0 * 0.9)).max(1.5);
        let (cx, cy) = (e.x * wu as f32, e.y * hu as f32);
        let (x0, x1) = ((cx - r * 1.2).floor().max(0.0) as usize, ((cx + r * 1.2).ceil() as usize).min(wu.saturating_sub(1)));
        let (y0, y1) = ((cy - r * 1.2).floor().max(0.0) as usize, ((cy + r * 1.2).ceil() as usize).min(hu.saturating_sub(1)));
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() / r;
                if d > 1.2 {
                    continue;
                }
                let i = (y * wu + x) * 4;
                let (rr, gg, bb) = (buf[i] as f32, buf[i + 1] as f32, buf[i + 2] as f32);
                let redness = ((rr - gg.max(bb)) / 255.0 * 4.0).clamp(0.0, 1.0);
                let wgt = redness * (1.0 - smoothstep(0.85, 1.2, d));
                if wgt <= 0.0 {
                    continue;
                }
                let new_r = (gg + bb) * 0.5;
                let dark = 1.0 - darken / 100.0 * 0.7 * wgt;
                buf[i] = ((rr * (1.0 - wgt) + new_r * wgt) * dark).round().clamp(0.0, 255.0) as u8;
                buf[i + 1] = (gg * dark).round().clamp(0.0, 255.0) as u8;
                buf[i + 2] = (bb * dark).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

// ───────────────────────────── local masks ─────────────────────────────

/// What a local mask selects.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum MaskKind {
    #[default]
    Subject,
    Background,
    Sky,
    People,
    Object,
    Brush,
    Linear,
    Radial,
    ColorRange,
    LuminanceRange,
}

impl MaskKind {
    pub const ALL: [MaskKind; 10] = [
        MaskKind::Subject,
        MaskKind::Sky,
        MaskKind::Background,
        MaskKind::Object,
        MaskKind::People,
        MaskKind::Brush,
        MaskKind::Linear,
        MaskKind::Radial,
        MaskKind::ColorRange,
        MaskKind::LuminanceRange,
    ];

    pub fn label(self) -> &'static str {
        match self {
            MaskKind::Subject => "Subject",
            MaskKind::Background => "Background",
            MaskKind::Sky => "Sky",
            MaskKind::People => "People",
            MaskKind::Object => "Object",
            MaskKind::Brush => "Brush",
            MaskKind::Linear => "Linear Gradient",
            MaskKind::Radial => "Radial Gradient",
            MaskKind::ColorRange => "Color Range",
            MaskKind::LuminanceRange => "Luminance Range",
        }
    }

    pub fn how(self) -> &'static str {
        match self {
            MaskKind::Subject => "The main subject, found on the device.",
            MaskKind::Background => "Everything but the main subject.",
            MaskKind::Sky => "The sky, found from colour, brightness and texture.",
            MaskKind::People => "The people in the photo (the foreground figures).",
            MaskKind::Object => "Click an object in the preview to select it.",
            MaskKind::Brush => "Paint on the preview; hold ⌥ to erase.",
            MaskKind::Linear => "Drag in the preview: full effect where you start, none where you end.",
            MaskKind::Radial => "Drag from the centre outwards in the preview.",
            MaskKind::ColorRange => "Click a colour in the preview; Range widens the match.",
            MaskKind::LuminanceRange => "Pick the brightness range below.",
        }
    }

    /// Whether the mask comes from on-device segmentation.
    pub fn segmented(self) -> bool {
        matches!(self, MaskKind::Subject | MaskKind::Background | MaskKind::People | MaskKind::Object)
    }
}

/// One local mask and the adjustments it applies.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalMask {
    pub id: u64,
    pub kind: MaskKind,
    pub name: String,
    pub invert: bool,
    pub visible: bool,
    /// Gradient start / radial centre / object click (normalized).
    pub a: [f32; 2],
    /// Gradient end / radial corner (normalized).
    pub b: [f32; 2],
    /// Edge softness 0..100.
    pub feather: f32,
    /// Colour Range: the picked colour (0..1) and how wide the match is (0..100).
    pub color: [f32; 3],
    pub range: f32,
    /// Luminance Range: the kept brightness band (0..1).
    pub lum_lo: f32,
    pub lum_hi: f32,
    /// Brush dabs `[x, y, radius, strength]`; a negative strength erases.
    pub brush: Vec<[f32; 4]>,
    pub exposure: f32,
    pub contrast: f32,
    pub highlights: f32,
    pub shadows: f32,
    pub temp: f32,
    pub tint: f32,
    pub saturation: f32,
    /// Segmentation (Subject, Background, People, Object, Sky); not saved.
    #[serde(skip)]
    pub seg: MaskHandle,
}

impl Default for LocalMask {
    fn default() -> Self {
        Self {
            id: 0,
            kind: MaskKind::Subject,
            name: String::new(),
            invert: false,
            visible: true,
            a: [0.5, 0.3],
            b: [0.5, 0.7],
            feather: 50.0,
            color: [0.5, 0.5, 0.5],
            range: 30.0,
            lum_lo: 0.0,
            lum_hi: 0.35,
            brush: Vec::new(),
            exposure: 0.0,
            contrast: 0.0,
            highlights: 0.0,
            shadows: 0.0,
            temp: 0.0,
            tint: 0.0,
            saturation: 0.0,
            seg: MaskHandle::default(),
        }
    }
}

impl LocalMask {
    pub fn new(kind: MaskKind, id: u64) -> Self {
        let mut m = Self { id, kind, name: kind.label().to_string(), ..Self::default() };
        if kind == MaskKind::Radial {
            m.a = [0.5, 0.5];
            m.b = [0.75, 0.75];
        }
        m
    }

    pub fn has_effect(&self) -> bool {
        self.exposure.abs() > 0.001
            || self.contrast.abs() > 0.05
            || self.highlights.abs() > 0.05
            || self.shadows.abs() > 0.05
            || self.temp.abs() > 0.05
            || self.tint.abs() > 0.05
            || self.saturation.abs() > 0.05
    }

    /// Whether the mask can select anything yet (a segmented mask needs its segmentation).
    pub fn ready(&self) -> bool {
        match self.kind {
            MaskKind::Subject | MaskKind::Background | MaskKind::People | MaskKind::Object | MaskKind::Sky => self.seg.0.is_some(),
            MaskKind::Brush => !self.brush.is_empty(),
            _ => true,
        }
    }
}

/// The weights (0..1) of `m` over a `w`×`h` image whose pixels are `rgba`.
pub fn mask_weights(m: &LocalMask, rgba: &[u8], w: u32, h: u32) -> Vec<f32> {
    let (wu, hu) = (w as usize, h as usize);
    let mut out = vec![0.0f32; wu * hu];
    let aspect = w as f32 / h.max(1) as f32;
    let soft = (m.feather / 100.0).clamp(0.0, 1.0);
    match m.kind {
        MaskKind::Brush => {
            let mm = wu.max(hu) as f32;
            for d in &m.brush {
                let (cx, cy, r) = (d[0] * wu as f32, d[1] * hu as f32, (d[2] * mm).max(1.0));
                let (x0, x1) = ((cx - r).floor().max(0.0) as usize, ((cx + r).ceil() as usize).min(wu.saturating_sub(1)));
                let (y0, y1) = ((cy - r).floor().max(0.0) as usize, ((cy + r).ceil() as usize).min(hu.saturating_sub(1)));
                for y in y0..=y1 {
                    for x in x0..=x1 {
                        let dd = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt() / r;
                        let cov = 1.0 - smoothstep(1.0 - soft.max(0.05), 1.0, dd);
                        let o = &mut out[y * wu + x];
                        if d[3] >= 0.0 {
                            *o = o.max(cov * d[3].min(1.0));
                        } else {
                            *o *= 1.0 - cov * (-d[3]).min(1.0);
                        }
                    }
                }
            }
        }
        _ => {
            for y in 0..hu {
                let v = (y as f32 + 0.5) / hu as f32;
                for x in 0..wu {
                    let u = (x as f32 + 0.5) / wu as f32;
                    let i = y * wu + x;
                    let px = [rgba[i * 4] as f32 / 255.0, rgba[i * 4 + 1] as f32 / 255.0, rgba[i * 4 + 2] as f32 / 255.0];
                    out[i] = match m.kind {
                        MaskKind::Subject | MaskKind::People | MaskKind::Object | MaskKind::Sky => m.seg.0.as_ref().map_or(0.0, |s| s.sample(u, v)),
                        MaskKind::Background => m.seg.0.as_ref().map_or(0.0, |s| 1.0 - s.sample(u, v)),
                        MaskKind::Linear => {
                            let (dx, dy) = ((m.b[0] - m.a[0]) * aspect, m.b[1] - m.a[1]);
                            let len2 = (dx * dx + dy * dy).max(1e-6);
                            let t = ((u - m.a[0]) * aspect * dx + (v - m.a[1]) * dy) / len2;
                            1.0 - smoothstep(0.0, 1.0, t)
                        }
                        MaskKind::Radial => {
                            let rx = ((m.b[0] - m.a[0]) * aspect).abs().max(1e-3);
                            let ry = (m.b[1] - m.a[1]).abs().max(1e-3);
                            let d = (((u - m.a[0]) * aspect / rx).powi(2) + ((v - m.a[1]) / ry).powi(2)).sqrt();
                            1.0 - smoothstep(1.0 - soft.max(0.02), 1.0, d)
                        }
                        MaskKind::ColorRange => {
                            let d = ((px[0] - m.color[0]).powi(2) + (px[1] - m.color[1]).powi(2) + (px[2] - m.color[2]).powi(2)).sqrt();
                            let reach = 0.05 + m.range / 100.0 * 0.6;
                            1.0 - smoothstep(reach * 0.55, reach, d)
                        }
                        MaskKind::LuminanceRange => {
                            let l = lum(px[0], px[1], px[2]);
                            let e = 0.02 + soft * 0.12;
                            smoothstep(m.lum_lo - e, m.lum_lo + e, l) * (1.0 - smoothstep(m.lum_hi - e, m.lum_hi + e, l))
                        }
                        MaskKind::Brush => 0.0,
                    };
                }
            }
        }
    }
    if m.invert {
        for o in &mut out {
            *o = 1.0 - *o;
        }
    }
    out
}

/// Applies every visible mask's adjustments to `buf` through its weights.
pub fn apply_local_masks(buf: &mut [u8], w: u32, h: u32, masks: &[LocalMask]) {
    for m in masks.iter().filter(|m| m.visible && m.has_effect() && m.ready()) {
        let weights = mask_weights(m, buf, w, h);
        let exp = 2.0f32.powf(m.exposure);
        let con = 1.0 + m.contrast / 100.0 * 0.85;
        let sat = 1.0 + m.saturation / 100.0;
        for (px, &wgt) in buf.as_chunks_mut::<4>().0.iter_mut().zip(&weights) {
            if wgt <= 0.002 {
                continue;
            }
            let (mut r, mut g, mut b) = (px[0] as f32 / 255.0, px[1] as f32 / 255.0, px[2] as f32 / 255.0);
            let (r0, g0, b0) = (r, g, b);
            r *= exp;
            g *= exp;
            b *= exp;
            let l = lum(r, g, b).clamp(0.0, 1.0);
            let tone = m.shadows / 220.0 * (1.0 - l).powi(2) + m.highlights / 220.0 * l * l;
            r = (r + tone - 0.5) * con + 0.5;
            g = (g + tone - 0.5) * con + 0.5;
            b = (b + tone - 0.5) * con + 0.5;
            r += m.temp / 320.0 + m.tint / 720.0;
            b += -m.temp / 320.0 + m.tint / 720.0;
            g -= m.tint / 360.0;
            let l2 = lum(r, g, b);
            r = l2 + (r - l2) * sat;
            g = l2 + (g - l2) * sat;
            b = l2 + (b - l2) * sat;
            px[0] = ((r0 + (r - r0) * wgt).clamp(0.0, 1.0) * 255.0).round() as u8;
            px[1] = ((g0 + (g - g0) * wgt).clamp(0.0, 1.0) * 255.0).round() as u8;
            px[2] = ((b0 + (b - b0) * wgt).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
}

/// Tints the area `m` selects red, to show the mask.
pub fn overlay_mask(buf: &mut [u8], w: u32, h: u32, m: &LocalMask) {
    let weights = mask_weights(m, buf, w, h);
    for (px, wgt) in buf.as_chunks_mut::<4>().0.iter_mut().zip(weights) {
        let a = wgt * 0.55;
        px[0] = (px[0] as f32 * (1.0 - a) + 255.0 * a) as u8;
        px[1] = (px[1] as f32 * (1.0 - a) + 40.0 * a) as u8;
        px[2] = (px[2] as f32 * (1.0 - a) + 60.0 * a) as u8;
    }
}

/// The sky of `rgba`: bright or blue, smooth areas connected to the top edge, softened.
pub fn sky_mask(rgba: &[u8], w: u32, h: u32) -> Result<SubjectMask, String> {
    let (aw, ah, rgb) = analysis_rgb(rgba, w, h, 384);
    if aw < 8 || ah < 8 {
        return Err("The image is too small to find a sky.".into());
    }
    let l: Vec<f32> = rgb.iter().map(|p| lum(p[0], p[1], p[2])).collect();
    let mut grad = vec![0.0f32; aw * ah];
    for y in 1..ah - 1 {
        for x in 1..aw - 1 {
            let i = y * aw + x;
            grad[i] = (l[i + 1] - l[i - 1]).abs() + (l[i + aw] - l[i - aw]).abs();
        }
    }
    let tex = blur1(&grad, aw, ah, 2);
    let cand: Vec<bool> = (0..aw * ah)
        .map(|i| {
            let [r, g, b] = rgb[i];
            let blue = b > r && b >= g * 0.9 && b > 0.3;
            let bright = l[i] > 0.62 && (r.max(g).max(b) - r.min(g).min(b)) < 0.22;
            (blue || bright) && tex[i] < 0.06
        })
        .collect();
    // Connected to the top edge.
    let mut sky = vec![false; aw * ah];
    let mut stack: Vec<usize> = (0..aw).filter(|&x| cand[x]).collect();
    for &i in &stack {
        sky[i] = true;
    }
    while let Some(i) = stack.pop() {
        let (x, y) = (i % aw, i / aw);
        let mut visit = |j: usize| {
            if cand[j] && !sky[j] {
                sky[j] = true;
                stack.push(j);
            }
        };
        if x > 0 {
            visit(i - 1);
        }
        if x + 1 < aw {
            visit(i + 1);
        }
        if y > 0 {
            visit(i - aw);
        }
        if y + 1 < ah {
            visit(i + aw);
        }
    }
    if sky.iter().filter(|s| **s).count() < aw * ah / 50 {
        return Err("No sky was found in this image.".into());
    }
    let soft = blur1(&sky.iter().map(|&s| if s { 1.0 } else { 0.0 }).collect::<Vec<_>>(), aw, ah, 1);
    Ok(SubjectMask { w: aw as u32, h: ah as u32, alpha: soft.iter().map(|v| (v * 255.0).round() as u8).collect() })
}

// ───────────────────────────── on-device segmentation jobs ─────────────────────────────

/// What a finished segmentation is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum JobTarget {
    /// The local mask with this id.
    Mask(u64),
    /// A person or object to remove.
    Remove,
}

type JobResults = Arc<Mutex<Vec<(JobTarget, Result<SubjectMask, String>)>>>;

#[derive(Clone, Default)]
struct Jobs {
    done: JobResults,
    running: Arc<Mutex<usize>>,
}

fn jobs(ctx: &egui::Context) -> Jobs {
    ctx.data_mut(|d| d.get_temp_mut_or_default::<Jobs>(egui::Id::unique("nephpic.raw-developer.segment-jobs")).clone())
}

/// Segments `rgba` on a worker thread: the main subject, or with `point` (normalized) the object under it.
pub fn spawn_segmentation(ctx: &egui::Context, target: JobTarget, w: u32, h: u32, rgba: Vec<u8>, point: Option<(f32, f32)>) {
    let jobs = jobs(ctx);
    if let Ok(mut n) = jobs.running.lock() {
        *n += 1;
    }
    let wake = ctx.clone();
    std::thread::spawn(move || {
        let res = segment_blocking(w, h, rgba, point);
        if let Ok(mut done) = jobs.done.lock() {
            done.push((target, res));
        }
        if let Ok(mut n) = jobs.running.lock() {
            *n = n.saturating_sub(1);
        }
        wake.request_repaint();
    });
}

/// The segmentations finished since the last call.
pub fn poll_segmentation(ctx: &egui::Context) -> Vec<(JobTarget, Result<SubjectMask, String>)> {
    jobs(ctx).done.lock().map(|mut d| std::mem::take(&mut *d)).unwrap_or_default()
}

/// How many segmentations are running.
pub fn segmentations_running(ctx: &egui::Context) -> usize {
    jobs(ctx).running.lock().map(|n| *n).unwrap_or(0)
}

/// Segments on the calling thread (the agent waits for it).
pub fn segment_blocking(w: u32, h: u32, rgba: Vec<u8>, point: Option<(f32, f32)>) -> Result<SubjectMask, String> {
    let image = nephpic_codecs::Image::from_u8(w, h, nephpic_codecs::ChannelLayout::Rgba, rgba).map_err(|e| format!("build image: {e}"))?;
    let png = nephpic_codecs::encode(&image, nephpic_codecs::Format::Png, &Default::default()).map_err(|e| format!("encode png: {e}"))?;
    let mask_png = match point {
        Some((u, v)) => crate::macos_native::select_object_at_blocking(&png, u as f64, v as f64)?,
        None => crate::macos_native::remove_background_blocking(&png)?,
    };
    crate::raw_lens_blur::decode_mask_png(&mask_png)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 3]) -> Vec<u8> {
        let mut v = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                let [r, g, b] = f(x, y);
                v.extend([r, g, b, 255]);
            }
        }
        v
    }

    /// Converging verticals (a keystoned building) come out more parallel after Vertical Upright.
    #[test]
    fn upright_vertical_makes_converging_lines_more_parallel() {
        let lines = vec![Seg { a: (-0.30, -0.4), b: (-0.22, 0.4) }, Seg { a: (0.30, -0.4), b: (0.22, 0.4) }];
        let x = solve_upright(UprightMode::Vertical, &lines).unwrap();
        let m = forward(&Geo { rotate: x[0], vertical: x[1], horizontal: x[2], ..Geo::default() });
        let tilt = |s: &Seg, m: &M3| {
            let a = project(m, s.a.0, s.a.1).unwrap();
            let b = project(m, s.b.0, s.b.1).unwrap();
            ((b.0 - a.0) / (b.1 - a.1)).abs()
        };
        let id = forward(&Geo::default());
        assert!(tilt(&lines[0], &m) < tilt(&lines[0], &id) * 0.5);
    }

    /// A tilted horizon is levelled by Level Upright.
    #[test]
    fn upright_level_straightens_a_tilted_line() {
        let lines = vec![Seg { a: (-0.4, -0.05), b: (0.4, 0.05) }];
        let x = solve_upright(UprightMode::Level, &lines).unwrap();
        assert!(x[0].abs() > 3.0, "it rotates");
        assert!(x[1] == 0.0 && x[2] == 0.0, "and nothing else");
    }

    #[test]
    fn detects_a_strong_vertical_edge() {
        let px = image(200, 160, |x, _| if x < 90 { [20, 20, 20] } else { [230, 230, 230] });
        let lines = detect_lines(&px, 200, 160);
        assert!(lines.iter().any(Seg::vertical));
    }

    /// A healed dark speck on a flat background ends up close to the background.
    #[test]
    fn healing_removes_a_speck() {
        let mut px = image(120, 120, |x, y| if (x as i32 - 60).pow(2) + (y as i32 - 60).pow(2) < 9 { [0, 0, 0] } else { [180, 160, 140] });
        heal_spots(&mut px, 120, 120, &[Spot { x: 0.5, y: 0.5, r: 0.04, clone: false }]);
        let i = (60 * 120 + 60) * 4;
        assert!(px[i] > 150);
    }

    #[test]
    fn detects_a_red_pupil() {
        let px = image(300, 200, |x, y| if (x as i32 - 100).pow(2) + (y as i32 - 80).pow(2) < 36 { [220, 30, 30] } else { [120, 110, 100] });
        let eyes = detect_red_eyes(&px, 300, 200);
        assert!(eyes.iter().any(|e| (e.x - 100.0 / 300.0).abs() < 0.02 && (e.y - 0.4).abs() < 0.03));
    }

    /// A radial mask is stronger at its centre than outside it.
    #[test]
    fn radial_mask_is_inside_heavy() {
        let px = image(64, 64, |_, _| [100, 100, 100]);
        let m = LocalMask::new(MaskKind::Radial, 1);
        let wts = mask_weights(&m, &px, 64, 64);
        assert!(wts[32 * 64 + 32] > wts[2 * 64 + 2]);
    }
}
