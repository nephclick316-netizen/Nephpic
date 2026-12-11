//! Split Before and After (Quick Compare) tool:
//! - Activated from the left-hand Tools panel (3 slots up from the bottom) or `View > Split Before and After`.
//! - Strictly compares History State #0 (Before) against the current active History state (After),
//!   updating immediately on `Cmd+Z` / `Cmd+Shift+Z` so undone future states are never shown.
//! - Any primary drag on the canvas slides the divider (it never moves, cuts, or edits layers);
//!   Space-drag, middle-drag and scrolling still pan, and zoom keeps working.
//! - Includes Save as Layer and Save as Image (PNG/JPG) buttons in the Options bar.

use std::sync::Arc;

use egui::{Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, RichText, Stroke, Vec2};
use nephpic_doc::{DocId, Layer};

use crate::NephpicApp;

/// The three display modes for Split Before & After.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SplitCompareMode {
    /// Vertical dividing line: original (Before) on the left, edited (After) on the right.
    #[default]
    LeftRight,
    /// Horizontal dividing line: original (Before) on top, edited (After) on bottom.
    TopBottom,
    /// No divider: full-canvas toggle between Before and After.
    Single,
}

impl SplitCompareMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::LeftRight => "Left / Right",
            Self::TopBottom => "Top / Bottom",
            Self::Single => "Single View",
        }
    }
}

/// Serializable/comparable UI state stored in `UiState`.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitCompareState {
    pub active: bool,
    pub mode: SplitCompareMode,
    /// Normalized divider position in `[0.0, 1.0]` along the canvas width (LeftRight) or height (TopBottom).
    pub split_ratio: f32,
    /// In Single View mode, whether the canvas currently shows the Before (first history) image.
    pub single_show_before: bool,
    /// Whether the pointer is currently hovering or dragging the dividing line.
    pub dragging: bool,
    pub hovering_divider: bool,
    /// The pointer is over the compared canvas (where a press moves the divider).
    pub over_canvas: bool,
}

impl Default for SplitCompareState {
    fn default() -> Self {
        Self {
            active: false,
            mode: SplitCompareMode::LeftRight,
            split_ratio: 0.5,
            single_show_before: true,
            dragging: false,
            hovering_divider: false,
            over_canvas: false,
        }
    }
}

/// Cached GPU texture of the "Before" composite (History State #0), invalidated automatically
/// whenever the document or history generation changes.
#[derive(Clone)]
struct BeforeCache {
    doc_id: DocId,
    history_gen: u64,
    past_len: usize,
    texture: egui::TextureHandle,
}

fn before_cache_id() -> egui::Id {
    egui::Id::unique("nephclick_split_compare_before_cache_v2")
}

/// Toggle Split Before & After on or off.
pub fn toggle(app: &mut NephpicApp) {
    app.ui.split_compare.active = !app.ui.split_compare.active;
    app.ui.split_compare.dragging = false;
    app.ui.split_compare.hovering_divider = false;
}

/// Returns true while the divider itself owns pointer events (hovering or dragging).
pub fn divider_owns_pointer(app: &NephpicApp) -> bool {
    app.ui.split_compare.active && app.ui.split_compare.dragging
}

/// Always resolve the first history state (History row 0). When at History row 0 (no undo steps),
/// Before equals the current document so an undone future state is never shown.
fn first_history_doc(st: &nephpic_engine::DocState) -> Arc<nephpic_doc::Document> {
    st.history.row_doc(0, &st.doc).unwrap_or_else(|| Arc::clone(&st.doc))
}

/// Ensure we have a fresh Before texture for History State #0.
fn ensure_before_texture(app: &NephpicApp, ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let st = app.session.active()?;
    let doc_id = st.doc.id;
    let history_gen = st.history.generation();
    let past_len = st.history.past_len();

    if let Some(cached) = ctx.data(|d| d.get_temp::<BeforeCache>(before_cache_id()))
        && cached.doc_id == doc_id
        && cached.history_gen == history_gen
        && cached.past_len == past_len
    {
        return Some(cached.texture);
    }

    let before_doc = first_history_doc(st);
    let max_side = before_doc.size.width.max(before_doc.size.height).clamp(1, 2048);
    let rgba = nephpic_compose::thumbnail(&before_doc, max_side);
    let image = egui::ColorImage::from_rgba_unmultiplied([rgba.width as usize, rgba.height as usize], &rgba.pixels);
    let texture = ctx.load_texture(format!("split-compare-before-{doc_id:?}-{history_gen}-{past_len}"), image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| {
        d.insert_temp(before_cache_id(), BeforeCache { doc_id, history_gen, past_len, texture: texture.clone() });
    });
    Some(texture)
}

/// Render a full-resolution RGBA buffer of the current Split Before & After view
/// (combining History State #0 and the current active History state with the dividing line).
fn compose_split_rgba(app: &NephpicApp) -> Result<(u32, u32, Vec<u8>), String> {
    let st = app.session.active().ok_or_else(|| "No active document".to_string())?;
    let w = st.doc.size.width.max(1);
    let h = st.doc.size.height.max(1);
    let max_dim = w.max(h);

    let before_doc = first_history_doc(st);
    let before_thumb = nephpic_compose::thumbnail(&before_doc, max_dim);
    let after_thumb = nephpic_compose::thumbnail(&st.doc, max_dim);
    let out_w = after_thumb.width;
    let out_h = after_thumb.height;
    let mut out = after_thumb.pixels.clone();

    let mode = app.ui.split_compare.mode;
    let ratio = app.ui.split_compare.split_ratio.clamp(0.0, 1.0);
    let bw = before_thumb.width.max(1);
    let bh = before_thumb.height.max(1);

    match mode {
        SplitCompareMode::Single => {
            if app.ui.split_compare.single_show_before {
                for y in 0..out_h {
                    let sy = ((y as u64 * bh as u64) / out_h as u64).min((bh - 1) as u64) as u32;
                    for x in 0..out_w {
                        let sx = ((x as u64 * bw as u64) / out_w as u64).min((bw - 1) as u64) as u32;
                        let dst = ((y * out_w + x) * 4) as usize;
                        let src = ((sy * bw + sx) * 4) as usize;
                        out[dst..dst + 4].copy_from_slice(&before_thumb.pixels[src..src + 4]);
                    }
                }
            }
        }
        SplitCompareMode::LeftRight => {
            let split_x = ((out_w as f32) * ratio).round() as u32;
            let line_half = (out_w / 600).max(1);
            for y in 0..out_h {
                let sy = ((y as u64 * bh as u64) / out_h as u64).min((bh - 1) as u64) as u32;
                for x in 0..out_w {
                    let dst = ((y * out_w + x) * 4) as usize;
                    if x.abs_diff(split_x) <= line_half {
                        out[dst..dst + 4].copy_from_slice(&[255, 255, 255, 255]);
                    } else if x < split_x {
                        let sx = ((x as u64 * bw as u64) / out_w as u64).min((bw - 1) as u64) as u32;
                        let src = ((sy * bw + sx) * 4) as usize;
                        out[dst..dst + 4].copy_from_slice(&before_thumb.pixels[src..src + 4]);
                    }
                }
            }
        }
        SplitCompareMode::TopBottom => {
            let split_y = ((out_h as f32) * ratio).round() as u32;
            let line_half = (out_h / 600).max(1);
            for y in 0..out_h {
                let sy = ((y as u64 * bh as u64) / out_h as u64).min((bh - 1) as u64) as u32;
                for x in 0..out_w {
                    let dst = ((y * out_w + x) * 4) as usize;
                    if y.abs_diff(split_y) <= line_half {
                        out[dst..dst + 4].copy_from_slice(&[255, 255, 255, 255]);
                    } else if y < split_y {
                        let sx = ((x as u64 * bw as u64) / out_w as u64).min((bw - 1) as u64) as u32;
                        let src = ((sy * bw + sx) * 4) as usize;
                        out[dst..dst + 4].copy_from_slice(&before_thumb.pixels[src..src + 4]);
                    }
                }
            }
        }
    }

    Ok((out_w, out_h, out))
}

/// Save the current Split Before & After view as a new top raster layer with full Undo support.
pub fn save_split_as_layer(app: &mut NephpicApp) -> Result<(), String> {
    let (w, h, rgba) = compose_split_rgba(app)?;
    let st = app.session.active_mut().ok_or_else(|| "No active document".to_string())?;
    let before = Arc::clone(&st.doc);
    let rect = nephpic_geom::Rect::from_size(nephpic_geom::Size::new(w, h));
    let surface = nephpic_raster::Surface::from_interleaved(nephpic_color::PixelFormat::RGBA8, rect, &rgba);
    let doc = Arc::make_mut(st.doc_mut());
    let mut layer = Layer::new("Before & After Split", nephpic_doc::LayerContent::Raster(surface));
    layer.visible = true;
    let id = layer.id;
    doc.layers.push(layer);
    st.set_active_layer(Some(id));
    st.history.record("Save Before & After Layer", before, Default::default());
    st.record_damage();
    app.ui.status = "Saved Before & After comparison as a new layer.".to_string();
    app.ui.status_error = false;
    Ok(())
}

/// Save the current Split Before & After view as a PNG or JPEG image file.
pub fn save_split_as_image(app: &mut NephpicApp) -> Result<(), String> {
    let (w, h, rgba) = compose_split_rgba(app)?;
    #[cfg(target_os = "macos")]
    {
        let out = std::process::Command::new("osascript")
            .args([
                "-e",
                "POSIX path of (choose file name with prompt \"Save Before & After Image\" default name \"before-after.png\")",
            ])
            .output()
            .map_err(|e| format!("save dialog failed: {e}"))?;
        if !out.status.success() {
            return Ok(()); // user cancelled
        }
        let path_str = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if path_str.is_empty() {
            return Ok(());
        }
        let path = std::path::PathBuf::from(&path_str);
        let is_jpg = path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("jpg") || e.eq_ignore_ascii_case("jpeg"));
        let image = nephpic_codecs::Image::from_u8(w, h, nephpic_codecs::ChannelLayout::Rgba, rgba)
            .map_err(|e| format!("create image: {e}"))?;
        let fmt = if is_jpg { nephpic_codecs::Format::Jpeg } else { nephpic_codecs::Format::Png };
        let bytes = nephpic_codecs::encode(&image, fmt, &Default::default()).map_err(|e| format!("encode image: {e}"))?;
        std::fs::write(&path, bytes).map_err(|e| format!("write file: {e}"))?;
        app.ui.status = format!("Saved Before & After image to {}", path.display());
        app.ui.status_error = false;
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (w, h, rgba);
        app.ui.status = "Use Save as Layer, then File > Export As on this platform.".to_string();
    }
    Ok(())
}

/// Options bar controls shown at the top of the window while Split Before & After is active.
/// Dynamically compacts labels on narrow 13"/14" screens so nothing overlaps.
pub fn options_bar_ui(app: &mut NephpicApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let t = crate::theme::Tokens::get(&ctx);
    let compact = ctx.content_rect().width() < 1360.0;

    let mut do_save_layer = false;
    let mut do_save_image = false;

    egui::ScrollArea::horizontal().id_salt("split_compare_options_scroll").show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = if compact { 4.0 } else { 6.0 };
            if !compact {
                ui.label(RichText::new("Before & After:").size(12.0).strong().color(t.text));
            }

            for mode in [SplitCompareMode::LeftRight, SplitCompareMode::TopBottom, SplitCompareMode::Single] {
                let selected = app.ui.split_compare.mode == mode;
                let bg = if selected { t.primary_bg } else { t.field };
                let fg = if selected { t.primary_text } else { t.text };
                let lbl = if compact {
                    match mode {
                        SplitCompareMode::LeftRight => "L/R",
                        SplitCompareMode::TopBottom => "T/B",
                        SplitCompareMode::Single => "Single",
                    }
                } else {
                    mode.label()
                };
                let btn = egui::Button::new(RichText::new(lbl).size(11.5).color(fg))
                    .fill(bg)
                    .stroke(Stroke::new(1.0, if selected { t.primary_bg } else { t.card_border }))
                    .corner_radius(CornerRadius::same(10));
                if ui.add(btn).on_hover_text(mode.label()).clicked() {
                    app.ui.split_compare.mode = mode;
                }
            }

            if app.ui.split_compare.mode == SplitCompareMode::Single {
                ui.separator();
                let label = if app.ui.split_compare.single_show_before { "Before" } else { "After" };
                let bg = if app.ui.split_compare.single_show_before { t.accent } else { t.field };
                let fg = if app.ui.split_compare.single_show_before { Color32::WHITE } else { t.text };
                if ui
                    .add(egui::Button::new(RichText::new(format!("Showing: {label}")).size(11.5).color(fg)).fill(bg).corner_radius(CornerRadius::same(10)))
                    .on_hover_text("Toggle between first history (Before) and current history (After)")
                    .clicked()
                {
                    app.ui.split_compare.single_show_before = !app.ui.split_compare.single_show_before;
                }
            }

            ui.separator();
            if ui
                .add(
                    egui::Button::new(RichText::new(if compact { "+ Layer" } else { "Save as Layer" }).size(11.5).color(t.text))
                        .fill(t.field)
                        .stroke(Stroke::new(1.0, t.card_border))
                        .corner_radius(CornerRadius::same(10)),
                )
                .on_hover_text("Save this Before & After split screenshot as a new layer")
                .clicked()
            {
                do_save_layer = true;
            }
            if ui
                .add(
                    egui::Button::new(RichText::new(if compact { "Save Image…" } else { "Save as Image…" }).size(11.5).color(t.text))
                        .fill(t.field)
                        .stroke(Stroke::new(1.0, t.card_border))
                        .corner_radius(CornerRadius::same(10)),
                )
                .on_hover_text("Export this Before & After split screenshot as PNG or JPEG")
                .clicked()
            {
                do_save_image = true;
            }

            ui.separator();
            if ui
                .add(egui::Button::new(RichText::new("✕ Exit").size(11.5).color(t.accent_text)).fill(t.accent_soft).corner_radius(CornerRadius::same(10)))
                .clicked()
            {
                app.ui.split_compare.active = false;
                app.ui.split_compare.dragging = false;
                app.ui.split_compare.hovering_divider = false;
            }
        });
    });

    if do_save_layer && let Err(e) = save_split_as_layer(app) {
        app.ui.status = e;
        app.ui.status_error = true;
    }
    if do_save_image && let Err(e) = save_split_as_image(app) {
        app.ui.status = e;
        app.ui.status_error = true;
    }
}

/// Handle divider hover and drag BEFORE canvas tools run, so dragging the divider NEVER triggers
/// Move, Marquee, Brush, or any other layer-editing tool underneath.
///
/// This reads raw pointer input instead of registering an egui widget: the canvas registers its own
/// full-viewport widget afterwards, and egui gives a drag to the topmost (last) widget, which used to
/// make every drag pan the canvas instead of moving the divider.
///
/// Behaviour (Left/Right and Top/Bottom):
/// - A primary press anywhere on the canvas jumps the divider to the pointer and dragging slides it,
///   so the user can scrub between Before and After.
/// - Holding Space (or using the middle button / trackpad scroll) still pans; Cmd/Ctrl + scroll still zooms.
/// - Arrow keys nudge the divider (Shift for bigger steps).
///
/// In Single View a click on the canvas toggles Before/After.
pub fn handle_divider_input(app: &mut NephpicApp, ui: &mut egui::Ui, viewport_rect: Rect, doc_rect: Rect) {
    if !app.ui.split_compare.active || doc_rect.width() < 2.0 || doc_rect.height() < 2.0 {
        app.ui.split_compare.dragging = false;
        app.ui.split_compare.hovering_divider = false;
        return;
    }
    let ctx = ui.ctx().clone();
    let layer = ui.layer_id();
    let (pointer, pressed, released, primary_down, space_down) = ctx.input(|i| {
        (
            i.pointer.interact_pos().or(i.pointer.hover_pos()),
            i.pointer.primary_pressed(),
            i.pointer.primary_released(),
            i.pointer.primary_down(),
            i.key_down(egui::Key::Space),
        )
    });
    // The pointer is over this canvas only when no floating window, menu or panel sits on top of it.
    let over_canvas = pointer.is_some_and(|p| viewport_rect.contains(p) && ctx.layer_id_at(p).is_none_or(|l| l == layer));
    let state = &mut app.ui.split_compare;
    state.over_canvas = over_canvas;

    if state.mode == SplitCompareMode::Single {
        state.dragging = false;
        state.hovering_divider = over_canvas && !space_down;
        if over_canvas && !space_down {
            ctx.set_cursor_icon(CursorIcon::PointingHand);
            if pressed {
                state.single_show_before = !state.single_show_before;
            }
        }
        return;
    }

    let horizontal = state.mode == SplitCompareMode::LeftRight;
    let ratio_at = |p: Pos2| -> f32 {
        if horizontal {
            ((p.x - doc_rect.left()) / doc_rect.width()).clamp(0.0, 1.0)
        } else {
            ((p.y - doc_rect.top()) / doc_rect.height()).clamp(0.0, 1.0)
        }
    };

    // Start a divider drag on any primary press over the canvas (unless Space is held for panning).
    if pressed && over_canvas && !space_down {
        state.dragging = true;
    }
    if released || !primary_down {
        if released && state.dragging {
            // Final position on release.
            if let Some(p) = pointer {
                state.split_ratio = ratio_at(p);
            }
        }
        state.dragging = state.dragging && primary_down && !released;
    }
    if state.dragging
        && let Some(p) = pointer
    {
        state.split_ratio = ratio_at(p);
    }

    // Keyboard nudge while the compare is active and no text field has focus.
    if !ctx.egui_wants_keyboard_input() {
        let (left, right, up, down, shift) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.modifiers.shift,
            )
        });
        let step = if shift { 0.1 } else { 0.01 };
        let delta = if horizontal {
            (right as i32 - left as i32) as f32 * step
        } else {
            (down as i32 - up as i32) as f32 * step
        };
        if delta != 0.0 {
            state.split_ratio = (state.split_ratio + delta).clamp(0.0, 1.0);
        }
    }

    let near_line = pointer.is_some_and(|p| {
        let line = if horizontal {
            egui::lerp(doc_rect.left()..=doc_rect.right(), state.split_ratio)
        } else {
            egui::lerp(doc_rect.top()..=doc_rect.bottom(), state.split_ratio)
        };
        let d = if horizontal { (p.x - line).abs() } else { (p.y - line).abs() };
        d <= 18.0
    });
    state.hovering_divider = over_canvas && !space_down && near_line;
    if state.dragging || (over_canvas && !space_down) {
        ctx.set_cursor_icon(if horizontal { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
    }
    if state.dragging {
        ctx.request_repaint();
    }
}

/// After the canvas ran (in Hand mode): keep the divider's cursor over the Hand tool's while the divider owns the pointer.
pub fn after_canvas(app: &NephpicApp, ctx: &egui::Context) {
    let st = &app.ui.split_compare;
    if !st.active || st.mode == SplitCompareMode::Single || ctx.input(|i| i.key_down(egui::Key::Space)) {
        return;
    }
    if st.dragging || st.over_canvas {
        ctx.set_cursor_icon(if st.mode == SplitCompareMode::LeftRight { CursorIcon::ResizeHorizontal } else { CursorIcon::ResizeVertical });
    }
}

/// Paint the Split Before & After overlay over the active document's canvas rect.
pub fn paint_overlay(app: &mut NephpicApp, ui: &mut egui::Ui, viewport_rect: Rect, doc_rect: Rect) {
    if !app.ui.split_compare.active || doc_rect.width() < 2.0 || doc_rect.height() < 2.0 {
        return;
    }
    let ctx = ui.ctx().clone();
    let Some(before_tex) = ensure_before_texture(app, &ctx) else { return };
    let t = crate::theme::Tokens::get(&ctx);
    let painter = ui.painter().with_clip_rect(viewport_rect);

    match app.ui.split_compare.mode {
        SplitCompareMode::Single => {
            if app.ui.split_compare.single_show_before {
                painter.image(before_tex.id(), doc_rect, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
                draw_corner_pill(&painter, viewport_rect.left_top() + Vec2::new(14.0, 14.0), "BEFORE", t.accent, Color32::WHITE);
            } else {
                draw_corner_pill(&painter, viewport_rect.left_top() + Vec2::new(14.0, 14.0), "AFTER", t.primary_bg, t.primary_text);
            }
        }
        SplitCompareMode::LeftRight => {
            let ratio = app.ui.split_compare.split_ratio.clamp(0.0, 1.0);
            let line_x = egui::lerp(doc_rect.left()..=doc_rect.right(), ratio);
            let line_top = doc_rect.top().max(viewport_rect.top());
            let line_bot = doc_rect.bottom().min(viewport_rect.bottom());

            let before_rect = Rect::from_min_max(doc_rect.min, Pos2::new(line_x, doc_rect.bottom()));
            let before_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(ratio, 1.0));
            if before_rect.width() > 0.5 {
                painter.image(before_tex.id(), before_rect, before_uv, Color32::WHITE);
            }

            painter.line_segment([Pos2::new(line_x, line_top), Pos2::new(line_x, line_bot)], Stroke::new(4.0, Color32::from_black_alpha(110)));
            painter.line_segment([Pos2::new(line_x, line_top), Pos2::new(line_x, line_bot)], Stroke::new(2.0, Color32::WHITE));

            let handle_center = Pos2::new(line_x, (line_top + line_bot) * 0.5);
            let active_hl = app.ui.split_compare.hovering_divider || app.ui.split_compare.dragging;
            let handle_bg = if active_hl { t.accent } else { Color32::from_rgb(20, 21, 24) };
            painter.circle_filled(handle_center, 15.0, handle_bg);
            painter.circle_stroke(handle_center, 15.0, Stroke::new(2.0, Color32::WHITE));
            painter.text(handle_center, egui::Align2::CENTER_CENTER, "↔", FontId::proportional(13.0), Color32::WHITE);

            draw_corner_pill(&painter, viewport_rect.left_top() + Vec2::new(14.0, 14.0), "BEFORE", Color32::from_black_alpha(165), Color32::WHITE);
            draw_corner_pill(&painter, Pos2::new(viewport_rect.right() - 78.0, viewport_rect.top() + 14.0), "AFTER", Color32::from_black_alpha(165), Color32::WHITE);
        }
        SplitCompareMode::TopBottom => {
            let ratio = app.ui.split_compare.split_ratio.clamp(0.0, 1.0);
            let line_y = egui::lerp(doc_rect.top()..=doc_rect.bottom(), ratio);
            let line_left = doc_rect.left().max(viewport_rect.left());
            let line_right = doc_rect.right().min(viewport_rect.right());

            let before_rect = Rect::from_min_max(doc_rect.min, Pos2::new(doc_rect.right(), line_y));
            let before_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, ratio));
            if before_rect.height() > 0.5 {
                painter.image(before_tex.id(), before_rect, before_uv, Color32::WHITE);
            }

            painter.line_segment([Pos2::new(line_left, line_y), Pos2::new(line_right, line_y)], Stroke::new(4.0, Color32::from_black_alpha(110)));
            painter.line_segment([Pos2::new(line_left, line_y), Pos2::new(line_right, line_y)], Stroke::new(2.0, Color32::WHITE));

            let handle_center = Pos2::new((line_left + line_right) * 0.5, line_y);
            let active_hl = app.ui.split_compare.hovering_divider || app.ui.split_compare.dragging;
            let handle_bg = if active_hl { t.accent } else { Color32::from_rgb(20, 21, 24) };
            painter.circle_filled(handle_center, 15.0, handle_bg);
            painter.circle_stroke(handle_center, 15.0, Stroke::new(2.0, Color32::WHITE));
            painter.text(handle_center, egui::Align2::CENTER_CENTER, "↕", FontId::proportional(13.0), Color32::WHITE);

            draw_corner_pill(&painter, viewport_rect.left_top() + Vec2::new(14.0, 14.0), "BEFORE", Color32::from_black_alpha(165), Color32::WHITE);
            draw_corner_pill(&painter, Pos2::new(viewport_rect.left() + 14.0, viewport_rect.bottom() - 36.0), "AFTER", Color32::from_black_alpha(165), Color32::WHITE);
        }
    }
}

fn draw_corner_pill(painter: &egui::Painter, pos: Pos2, label: &str, bg: Color32, fg: Color32) {
    let galley = painter.layout_no_wrap(label.to_string(), FontId::proportional(11.0), fg);
    let size = galley.size() + Vec2::new(16.0, 8.0);
    let rect = Rect::from_min_size(pos, size);
    painter.rect_filled(rect, CornerRadius::same(10), bg);
    painter.galley(rect.min + Vec2::new(8.0, 4.0), galley, fg);
}
