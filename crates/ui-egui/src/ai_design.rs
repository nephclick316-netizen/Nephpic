//! Design tools the Nephclick agent (and its quick actions) run on the active document:
//!
//! - [`vectorize`]: turns the visible image into editable vector shape layers, one per colour:
//!   colours are quantized with k-means, each colour's region is traced into closed outlines
//!   (holes included, even-odd fill) and simplified, then sent to `shape.create` as a path.
//! - [`make_editable`]: rebuilds a poster or flat design as an editable document: the text found
//!   by on-device OCR becomes live type layers (with sampled colour and size), the original
//!   lettering is removed from a copy of the artwork with Content-Aware Fill, and optionally the
//!   artwork underneath is vectorized too.
//!
//! Everything goes through registered engine commands, so each step is undoable and the same
//! work is available to the automation interface.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::NephpicApp;

/// What [`vectorize`] did.
pub struct VectorizeReport {
    pub layers: usize,
    pub paths: usize,
}

/// The visible document as RGBA8 at most `max_side` on its longer side, with the scale back to document pixels.
fn snapshot(app: &NephpicApp, max_side: u32) -> Result<(u32, u32, Vec<u8>, f64, f64), String> {
    let st = app.session.active().ok_or("No document is open.")?;
    let (dw, dh) = (st.doc.size.width.max(1), st.doc.size.height.max(1));
    let thumb = nephpic_compose::thumbnail(&st.doc, max_side.min(dw.max(dh)));
    let sx = f64::from(dw) / f64::from(thumb.width.max(1));
    let sy = f64::from(dh) / f64::from(thumb.height.max(1));
    Ok((thumb.width, thumb.height, thumb.pixels, sx, sy))
}

/// K-means over the opaque pixels: `k` centres and each pixel's centre index (`u8::MAX` for transparent pixels).
fn quantize(rgba: &[u8], k: usize) -> (Vec<[f32; 3]>, Vec<u8>) {
    let px: Vec<[f32; 3]> = rgba.as_chunks::<4>().0.iter().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    let opaque: Vec<usize> = rgba.as_chunks::<4>().0.iter().enumerate().filter(|(_, p)| p[3] >= 128).map(|(i, _)| i).collect();
    if opaque.is_empty() {
        return (Vec::new(), vec![u8::MAX; px.len()]);
    }
    let k = k.clamp(2, 24).min(opaque.len());
    // Farthest-point seeding: spreads the first centres over the colours actually present.
    let mut centres: Vec<[f32; 3]> = vec![px[opaque[opaque.len() / 2]]];
    let dist = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
    let step = (opaque.len() / 4096).max(1);
    while centres.len() < k {
        let far = opaque
            .iter()
            .step_by(step)
            .map(|&i| (i, centres.iter().map(|&c| dist(px[i], c)).fold(f32::MAX, f32::min)))
            .max_by(|a, b| a.1.total_cmp(&b.1));
        match far {
            Some((i, d)) if d > 1.0 => centres.push(px[i]),
            _ => break,
        }
    }
    let mut label = vec![u8::MAX; px.len()];
    for _ in 0..10 {
        let mut sum = vec![[0.0f64; 4]; centres.len()];
        for &i in &opaque {
            let (best, _) = centres.iter().enumerate().map(|(j, &c)| (j, dist(px[i], c))).min_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
            label[i] = best as u8;
            let s = &mut sum[best];
            s[0] += px[i][0] as f64;
            s[1] += px[i][1] as f64;
            s[2] += px[i][2] as f64;
            s[3] += 1.0;
        }
        let mut moved = 0.0f32;
        for (c, s) in centres.iter_mut().zip(&sum) {
            if s[3] > 0.0 {
                let n = [(s[0] / s[3]) as f32, (s[1] / s[3]) as f32, (s[2] / s[3]) as f32];
                moved = moved.max(dist(*c, n));
                *c = n;
            }
        }
        if moved < 1.0 {
            break;
        }
    }
    (centres, label)
}

/// Majority filter (3×3) on the label image: removes speckles so outlines stay clean.
fn smooth_labels(label: &mut [u8], w: usize, h: usize) {
    let src = label.to_vec();
    for y in 0..h {
        for x in 0..w {
            let mut counts: [(u8, u8); 9] = [(u8::MAX, 0); 9];
            let mut n = 0usize;
            for dy in -1i32..=1 {
                for dx in -1i32..=1 {
                    let (xx, yy) = (x as i32 + dx, y as i32 + dy);
                    if xx < 0 || yy < 0 || xx >= w as i32 || yy >= h as i32 {
                        continue;
                    }
                    let l = src[yy as usize * w + xx as usize];
                    if let Some(c) = counts[..n].iter_mut().find(|c| c.0 == l) {
                        c.1 += 1;
                    } else {
                        counts[n] = (l, 1);
                        n += 1;
                    }
                }
            }
            if let Some(best) = counts[..n].iter().max_by_key(|c| c.1)
                && best.1 >= 5
            {
                label[y * w + x] = best.0;
            }
        }
    }
}

/// Closed outlines of the pixels where `inside` holds, as vertex loops on the pixel grid (outer loops
/// counter-clockwise, holes clockwise, so an even-odd fill reproduces the region).
fn trace(inside: &dyn Fn(i32, i32) -> bool, w: i32, h: i32) -> Vec<Vec<(i32, i32)>> {
    // Directed boundary edges with the region on their left.
    let mut next: HashMap<(i32, i32), Vec<(i32, i32)>> = HashMap::new();
    for y in 0..h {
        for x in 0..w {
            if !inside(x, y) {
                continue;
            }
            if !inside(x, y - 1) {
                next.entry((x + 1, y)).or_default().push((x, y));
            }
            if !inside(x, y + 1) {
                next.entry((x, y + 1)).or_default().push((x + 1, y + 1));
            }
            if !inside(x - 1, y) {
                next.entry((x, y)).or_default().push((x, y + 1));
            }
            if !inside(x + 1, y) {
                next.entry((x + 1, y + 1)).or_default().push((x + 1, y));
            }
        }
    }
    let mut loops = Vec::new();
    let starts: Vec<(i32, i32)> = next.keys().copied().collect();
    for start in starts {
        while let Some(first) = next.get_mut(&start).and_then(Vec::pop) {
            let mut pts = vec![start];
            let mut cur = first;
            let mut guard = 0usize;
            while cur != start && guard < 4_000_000 {
                pts.push(cur);
                let Some(n) = next.get_mut(&cur).and_then(Vec::pop) else { break };
                cur = n;
                guard += 1;
            }
            if pts.len() >= 4 {
                loops.push(pts);
            }
        }
    }
    loops
}

/// Ramer–Douglas–Peucker simplification of a closed loop.
fn simplify(pts: &[(i32, i32)], eps: f64) -> Vec<(f64, f64)> {
    // Drop collinear grid vertices first.
    let n = pts.len();
    let mut corners: Vec<(f64, f64)> = Vec::with_capacity(n / 2);
    for i in 0..n {
        let a = pts[(i + n - 1) % n];
        let b = pts[i];
        let c = pts[(i + 1) % n];
        if (b.0 - a.0) * (c.1 - b.1) != (b.1 - a.1) * (c.0 - b.0) {
            corners.push((b.0 as f64, b.1 as f64));
        }
    }
    if corners.len() < 3 {
        return corners;
    }
    // Staircase midpoints read as smooth diagonals once simplified.
    let m = corners.len();
    let mids: Vec<(f64, f64)> = (0..m).map(|i| {
        let a = corners[i];
        let b = corners[(i + 1) % m];
        ((a.0 + b.0) * 0.5, (a.1 + b.1) * 0.5)
    }).collect();
    fn rdp(p: &[(f64, f64)], eps: f64, out: &mut Vec<(f64, f64)>) {
        if p.len() < 3 {
            out.extend_from_slice(&p[..p.len().saturating_sub(1)]);
            return;
        }
        let (a, b) = (p[0], p[p.len() - 1]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = (dx * dx + dy * dy).sqrt().max(1e-9);
        let (mut far, mut at) = (0.0, 0);
        for (i, q) in p.iter().enumerate().take(p.len() - 1).skip(1) {
            let d = ((q.0 - a.0) * dy - (q.1 - a.1) * dx).abs() / len;
            if d > far {
                far = d;
                at = i;
            }
        }
        if far > eps {
            rdp(&p[..=at], eps, out);
            rdp(&p[at..], eps, out);
        } else {
            out.push(a);
        }
    }
    let mut closed = mids.clone();
    closed.push(mids[0]);
    let mut out = Vec::new();
    rdp(&closed, eps, &mut out);
    out
}

fn loop_area(pts: &[(f64, f64)]) -> f64 {
    let n = pts.len();
    (0..n).map(|i| {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        a.0 * b.1 - b.0 * a.1
    }).sum::<f64>() * 0.5
}

fn hex(c: [f32; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0].round().clamp(0.0, 255.0) as u8, c[1].round().clamp(0.0, 255.0) as u8, c[2].round().clamp(0.0, 255.0) as u8)
}

/// Turns the visible image into vector shape layers, `colors` of them (2..=24), into a group named "Vectorized".
/// `detail` in 0..=1 trades smoothness for fidelity.
pub fn vectorize(app: &mut NephpicApp, colors: usize, detail: f32) -> Result<VectorizeReport, String> {
    let detail = detail.clamp(0.0, 1.0);
    let max_side = (360.0 + detail * 660.0) as u32;
    let (w, h, rgba, sx, sy) = snapshot(app, max_side)?;
    let (centres, mut label) = quantize(&rgba, colors);
    if centres.is_empty() {
        return Err("The image has no visible pixels to vectorize.".into());
    }
    let (wu, hu) = (w as usize, h as usize);
    smooth_labels(&mut label, wu, hu);
    // Largest colour first: it is the backdrop the others sit on.
    let mut order: Vec<(usize, usize)> = (0..centres.len()).map(|c| (c, label.iter().filter(|&&l| l as usize == c).count())).collect();
    order.sort_by_key(|o| std::cmp::Reverse(o.1));
    let min_area = (wu * hu) as f64 * (0.00012 + (1.0 - detail as f64) * 0.0008);
    let eps = 0.6 + (1.0 - detail as f64) * 1.4;
    let mut made = Vec::new();
    let mut paths = 0usize;
    for (rank, &(c, count)) in order.iter().enumerate() {
        if count == 0 {
            continue;
        }
        let inside = |x: i32, y: i32| x >= 0 && y >= 0 && x < w as i32 && y < h as i32 && label[y as usize * wu + x as usize] as usize == c;
        let subpaths: Vec<Value> = trace(&inside, w as i32, h as i32)
            .iter()
            .map(|l| simplify(l, eps))
            .filter(|l| l.len() >= 3 && loop_area(l).abs() >= min_area)
            .map(|l| {
                let knots: Vec<Value> = l.iter().map(|&(x, y)| json!([x * sx, y * sy])).collect();
                json!({ "closed": true, "knots": knots })
            })
            .collect();
        if subpaths.is_empty() {
            continue;
        }
        paths += subpaths.len();
        let colour = hex(centres[c]);
        let reply = app.run(
            "shape.create",
            json!({
                "kind": "path",
                "path": { "subpaths": subpaths, "fillRule": "evenodd" },
                "fill": colour,
                "name": format!("Vector {} {}", rank + 1, colour),
            }),
        )?;
        made.push(reply.get("layer").or_else(|| reply.get("id")).cloned().unwrap_or(Value::Null));
    }
    if made.is_empty() {
        return Err("No shapes were large enough to keep; try more detail.".into());
    }
    Ok(VectorizeReport { layers: made.len(), paths })
}

/// One OCR'd text block turned into a type layer: where, what and how it looks.
struct TextPlan {
    text: String,
    rect: [f64; 4],
    color: String,
    size_pt: f64,
}

/// The text colour and background colour inside `r` (document pixels) of the snapshot: the two
/// main colours of the box, the rarer one being the ink.
fn sample_ink(rgba: &[u8], w: u32, h: u32, r: [f64; 4], sx: f64, sy: f64) -> ([u8; 3], [u8; 3]) {
    let x0 = ((r[0] / sx).floor().max(0.0) as u32).min(w.saturating_sub(1));
    let y0 = ((r[1] / sy).floor().max(0.0) as u32).min(h.saturating_sub(1));
    let x1 = (((r[0] + r[2]) / sx).ceil() as u32).clamp(x0 + 1, w);
    let y1 = (((r[1] + r[3]) / sy).ceil() as u32).clamp(y0 + 1, h);
    let mut box_px = Vec::new();
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * w + x) * 4) as usize;
            box_px.extend_from_slice(&rgba[i..i + 4]);
        }
    }
    let (c, l) = quantize(&box_px, 2);
    if c.len() < 2 {
        let v = c.first().copied().unwrap_or([0.0; 3]);
        let v = [v[0] as u8, v[1] as u8, v[2] as u8];
        return (v, v);
    }
    let n0 = l.iter().filter(|&&v| v == 0).count();
    let n1 = l.iter().filter(|&&v| v == 1).count();
    let (ink, bg) = if n0 < n1 { (c[0], c[1]) } else { (c[1], c[0]) };
    let u = |v: [f32; 3]| [v[0].round() as u8, v[1].round() as u8, v[2].round() as u8];
    (u(ink), u(bg))
}

/// Rebuilds the active design as editable layers. `vector_art`: also vectorize the artwork under the text.
/// Returns a summary of what was made.
pub fn make_editable(app: &mut NephpicApp, vector_art: bool) -> Result<String, String> {
    let (png, _, _) = crate::macos_native::active_doc_png_bytes(app, 2048)?;
    let blocks = crate::macos_native::ocr_image_blocking(&png)?;
    let (dw, dh, dpi) = {
        let st = app.session.active().ok_or("No document is open.")?;
        (f64::from(st.doc.size.width), f64::from(st.doc.size.height), f64::from(st.doc.resolution_dpi.max(1.0)))
    };
    let (sw, sh, rgba, sx, sy) = snapshot(app, 1600)?;
    let plans: Vec<TextPlan> = blocks
        .iter()
        .filter(|b| !b.text.trim().is_empty() && b.w > 0.0 && b.h > 0.0)
        .map(|b| {
            let rect = [b.x * dw, b.y * dh, b.w * dw, b.h * dh];
            let (ink, _) = sample_ink(&rgba, sw, sh, rect, sx, sy);
            // Vision's box spans roughly the font's ascender to descender.
            let size_px = rect[3] * 0.92;
            TextPlan {
                text: b.text.trim().to_string(),
                rect,
                color: format!("#{:02x}{:02x}{:02x}", ink[0], ink[1], ink[2]),
                size_pt: (size_px * 72.0 / dpi).max(1.0),
            }
        })
        .collect();

    // 1. A copy of the artwork with the lettering removed.
    let source_layer = app.session.active().and_then(|st| st.active_layer());
    app.run("layer.duplicate", json!({}))?;
    let art = app.session.active().and_then(|st| st.active_layer());
    if let Some(id) = art {
        let _ = app.run("layer.setProps", json!({ "layer": id, "name": "Artwork (text removed)" }));
    }
    let mut cleaned = 0usize;
    for p in &plans {
        let pad = (p.rect[3] * 0.18).max(2.0);
        let r = [(p.rect[0] - pad).max(0.0), (p.rect[1] - pad).max(0.0), p.rect[2] + pad * 2.0, p.rect[3] + pad * 2.0];
        app.run("select.rect", json!({ "x": r[0].round(), "y": r[1].round(), "width": r[2].round(), "height": r[3].round() }))?;
        let filled = app.run("edit.fill", json!({ "contents": "contentAware" }));
        if filled.is_err() {
            // Content-Aware Fill can refuse (tiny or edge boxes): the box's own background colour stands in.
            let (_, bg) = sample_ink(&rgba, sw, sh, p.rect, sx, sy);
            app.run("edit.fill", json!({ "contents": "color", "color": format!("#{:02x}{:02x}{:02x}", bg[0], bg[1], bg[2]) }))?;
        }
        cleaned += 1;
    }
    let _ = app.run("select.deselect", json!({}));
    if let Some(id) = source_layer {
        let _ = app.run("layer.setProps", json!({ "layer": id, "visible": false }));
    }

    // 2. Optional vector artwork from the cleaned copy.
    let mut vector_note = String::new();
    if vector_art {
        match vectorize(app, 12, 0.6) {
            Ok(r) => {
                if let Some(id) = art {
                    let _ = app.run("layer.setProps", json!({ "layer": id, "visible": false }));
                }
                vector_note = format!(" Vectorized the artwork into {} colour layers.", r.layers);
            }
            Err(e) => vector_note = format!(" (Vectorizing skipped: {e})"),
        }
    }

    // 3. Live type layers on top.
    let mut made = 0usize;
    for p in &plans {
        let baseline = p.rect[1] + p.rect[3] * 0.80;
        let res = app.run(
            "type.create",
            json!({
                "x": p.rect[0].round(),
                "y": baseline.round(),
                "text": p.text,
                "size": (p.size_pt * 10.0).round() / 10.0,
                "color": p.color,
                "name": p.text.chars().take(40).collect::<String>(),
            }),
        );
        if res.is_ok() {
            made += 1;
        }
    }
    if plans.is_empty() {
        return Ok(format!("No text was found, so the artwork was copied as-is.{vector_note}"));
    }
    Ok(format!(
        "Rebuilt the design as editable layers: {made} live text layer(s) with matched colour and size, lettering removed from {cleaned} area(s) of an artwork copy (the original is hidden).{vector_note} Ask me to match fonts or restyle any element."
    ))
}
