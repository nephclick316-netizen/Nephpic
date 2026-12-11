//! Split Before and After (Quick Compare) tool:
//! - Activated from the left-hand Tools panel (3 slots up from the bottom) or `View > Split Before and After`.
//! - Options bar provides 3 modes: Left/Right Split View, Top/Bottom Split View, and Single View.
//! - Hover anywhere along the dividing line to drag & wipe in real time while still zooming/panning the canvas.

use egui::{Color32, CornerRadius, CursorIcon, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use nephpic_doc::DocId;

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
    /// In Single View mode, whether the canvas currently shows the Before (original) image.
    pub single_show_before: bool,
    /// Whether the user is actively dragging the dividing line.
    pub dragging: bool,
    /// Bumped whenever the user clicks "Set Current as Before" to recapture the Before texture.
    pub capture_generation: u64,
}

impl Default for SplitCompareState {
    fn default() -> Self {
        Self {
            active: false,
            mode: SplitCompareMode::LeftRight,
            split_ratio: 0.5,
            single_show_before: true,
            dragging: false,
            capture_generation: 0,
        }
    }
}

/// Cached GPU texture of the "Before" composite for a document, stored in egui's temp memory.
#[derive(Clone)]
struct BeforeCache {
    doc_id: DocId,
    generation: u64,
    texture: egui::TextureHandle,
}

fn before_cache_id() -> egui::Id {
    egui::Id::unique("nephclick_split_compare_before_cache")
}

/// Toggle Split Before & After on or off.
pub fn toggle(app: &mut NephpicApp) {
    app.ui.split_compare.active = !app.ui.split_compare.active;
    app.ui.split_compare.dragging = false;
}

/// Ensure we have a Before texture for the active document.
/// Uses the document's earliest history snapshot (the original opened state) if available,
/// otherwise captures the current document composite.
fn ensure_before_texture(app: &NephpicApp, ctx: &egui::Context) -> Option<egui::TextureHandle> {
    let st = app.session.active()?;
    let doc_id = st.doc.id;
    let capture_gen = app.ui.split_compare.capture_generation;

    if let Some(cached) = ctx.data(|d| d.get_temp::<BeforeCache>(before_cache_id()))
        && cached.doc_id == doc_id
        && cached.generation == capture_gen
    {
        return Some(cached.texture);
    }

    // Prefer the original (index 0) snapshot when capture_gen == 0; if user clicked "Set Current as Before",
    // use the current document state.
    let source_doc: &nephpic_doc::Document = if capture_gen == 0 {
        st.snapshots().first().map(|s| &*s.doc).unwrap_or(&*st.doc)
    } else {
        &*st.doc
    };

    // Compose a crisp texture (capped at 2048px longest side for instant responsiveness).
    let max_side = source_doc.size.width.max(source_doc.size.height).clamp(1, 2048);
    let rgba = nephpic_compose::thumbnail(source_doc, max_side);
    let image = egui::ColorImage::from_rgba_unmultiplied([rgba.width as usize, rgba.height as usize], &rgba.pixels);
    let texture = ctx.load_texture(format!("split-compare-before-{doc_id:?}-{capture_gen}"), image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| {
        d.insert_temp(before_cache_id(), BeforeCache { doc_id, generation: capture_gen, texture: texture.clone() });
    });
    Some(texture)
}

/// Options bar controls shown at the top of the window while Split Before & After is active.
pub fn options_bar_ui(app: &mut NephpicApp, ui: &mut egui::Ui) {
    let t = crate::theme::Tokens::get(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(RichText::new("Split Before & After:").size(12.0).strong().color(t.text));

        for mode in [SplitCompareMode::LeftRight, SplitCompareMode::TopBottom, SplitCompareMode::Single] {
            let selected = app.ui.split_compare.mode == mode;
            let bg = if selected { t.primary_bg } else { t.field };
            let fg = if selected { t.primary_text } else { t.text };
            let btn = egui::Button::new(RichText::new(mode.label()).size(12.0).color(fg))
                .fill(bg)
                .stroke(Stroke::new(1.0, if selected { t.primary_bg } else { t.card_border }))
                .corner_radius(CornerRadius::same(12));
            if ui.add(btn).clicked() {
                app.ui.split_compare.mode = mode;
            }
        }

        if app.ui.split_compare.mode == SplitCompareMode::Single {
            ui.separator();
            let label = if app.ui.split_compare.single_show_before { "Showing: Before (Click for After)" } else { "Showing: After (Click for Before)" };
            let bg = if app.ui.split_compare.single_show_before { t.accent } else { t.field };
            let fg = if app.ui.split_compare.single_show_before { Color32::WHITE } else { t.text };
            if ui.add(egui::Button::new(RichText::new(label).size(12.0).color(fg)).fill(bg).corner_radius(CornerRadius::same(12))).clicked() {
                app.ui.split_compare.single_show_before = !app.ui.split_compare.single_show_before;
            }
        }

        ui.separator();
        if ui
            .add(egui::Button::new(RichText::new("Set Current as Before").size(11.5).color(t.text_dim)).fill(t.field).corner_radius(CornerRadius::same(10)))
            .on_hover_text("Capture the current canvas as the new 'Before' reference")
            .clicked()
        {
            app.ui.split_compare.capture_generation = app.ui.split_compare.capture_generation.wrapping_add(1).max(1);
        }
        if app.ui.split_compare.capture_generation > 0
            && ui
                .add(egui::Button::new(RichText::new("Reset to Original").size(11.5).color(t.text_dim)).fill(t.field).corner_radius(CornerRadius::same(10)))
                .clicked()
        {
            app.ui.split_compare.capture_generation = 0;
        }

        ui.separator();
        if ui
            .add(egui::Button::new(RichText::new("✕ Close Compare").size(11.5).color(t.accent_text)).fill(t.accent_soft).corner_radius(CornerRadius::same(10)))
            .clicked()
        {
            app.ui.split_compare.active = false;
            app.ui.split_compare.dragging = false;
        }
    });
}

/// Paint the Split Before & After overlay over the active document's canvas rect (`doc_rect` in screen space,
/// clipped to `viewport_rect`) and handle full-line hover + drag interaction without blocking zoom/pan elsewhere.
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
            let split_x = egui::lerp(doc_rect.left()..=doc_rect.right(), ratio);

            // Paint Before image clipped to the left of split_x
            let before_rect = Rect::from_min_max(doc_rect.min, Pos2::new(split_x, doc_rect.bottom()));
            let before_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(ratio, 1.0));
            if before_rect.width() > 0.5 {
                painter.image(before_tex.id(), before_rect, before_uv, Color32::WHITE);
            }

            // Full-line hit zone (±10px along the entire dividing line inside the viewport)
            let line_top = doc_rect.top().max(viewport_rect.top());
            let line_bot = doc_rect.bottom().min(viewport_rect.bottom());
            let hit_rect = Rect::from_min_max(Pos2::new(split_x - 10.0, line_top), Pos2::new(split_x + 10.0, line_bot));
            let resp = ui.interact(hit_rect, ui.scope_id().with("split_compare_lr_divider"), Sense::drag());

            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
            }
            if resp.dragged() {
                app.ui.split_compare.dragging = true;
                if let Some(pos) = ctx.pointer_interact_pos() {
                    app.ui.split_compare.split_ratio = ((pos.x - doc_rect.left()) / doc_rect.width()).clamp(0.0, 1.0);
                }
            } else {
                app.ui.split_compare.dragging = false;
            }

            // Crisp divider line + subtle dark halo + center handle
            let line_x = egui::lerp(doc_rect.left()..=doc_rect.right(), app.ui.split_compare.split_ratio);
            painter.line_segment([Pos2::new(line_x, line_top), Pos2::new(line_x, line_bot)], Stroke::new(4.0, Color32::from_black_alpha(110)));
            painter.line_segment([Pos2::new(line_x, line_top), Pos2::new(line_x, line_bot)], Stroke::new(2.0, Color32::WHITE));

            let handle_center = Pos2::new(line_x, (line_top + line_bot) * 0.5);
            let handle_bg = if resp.hovered() || resp.dragged() { t.accent } else { Color32::from_rgb(20, 21, 24) };
            painter.circle_filled(handle_center, 15.0, handle_bg);
            painter.circle_stroke(handle_center, 15.0, Stroke::new(2.0, Color32::WHITE));
            painter.text(handle_center, egui::Align2::CENTER_CENTER, "↔", FontId::proportional(13.0), Color32::WHITE);

            draw_corner_pill(&painter, viewport_rect.left_top() + Vec2::new(14.0, 14.0), "BEFORE", Color32::from_black_alpha(165), Color32::WHITE);
            draw_corner_pill(&painter, Pos2::new(viewport_rect.right() - 78.0, viewport_rect.top() + 14.0), "AFTER", Color32::from_black_alpha(165), Color32::WHITE);
        }
        SplitCompareMode::TopBottom => {
            let ratio = app.ui.split_compare.split_ratio.clamp(0.0, 1.0);
            let split_y = egui::lerp(doc_rect.top()..=doc_rect.bottom(), ratio);

            // Paint Before image clipped above split_y
            let before_rect = Rect::from_min_max(doc_rect.min, Pos2::new(doc_rect.right(), split_y));
            let before_uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, ratio));
            if before_rect.height() > 0.5 {
                painter.image(before_tex.id(), before_rect, before_uv, Color32::WHITE);
            }

            // Full-line hit zone (±10px along the entire horizontal dividing line)
            let line_left = doc_rect.left().max(viewport_rect.left());
            let line_right = doc_rect.right().min(viewport_rect.right());
            let hit_rect = Rect::from_min_max(Pos2::new(line_left, split_y - 10.0), Pos2::new(line_right, split_y + 10.0));
            let resp = ui.interact(hit_rect, ui.scope_id().with("split_compare_tb_divider"), Sense::drag());

            if resp.hovered() || resp.dragged() {
                ctx.set_cursor_icon(CursorIcon::ResizeVertical);
            }
            if resp.dragged() {
                app.ui.split_compare.dragging = true;
                if let Some(pos) = ctx.pointer_interact_pos() {
                    app.ui.split_compare.split_ratio = ((pos.y - doc_rect.top()) / doc_rect.height()).clamp(0.0, 1.0);
                }
            } else {
                app.ui.split_compare.dragging = false;
            }

            let line_y = egui::lerp(doc_rect.top()..=doc_rect.bottom(), app.ui.split_compare.split_ratio);
            painter.line_segment([Pos2::new(line_left, line_y), Pos2::new(line_right, line_y)], Stroke::new(4.0, Color32::from_black_alpha(110)));
            painter.line_segment([Pos2::new(line_left, line_y), Pos2::new(line_right, line_y)], Stroke::new(2.0, Color32::WHITE));

            let handle_center = Pos2::new((line_left + line_right) * 0.5, line_y);
            let handle_bg = if resp.hovered() || resp.dragged() { t.accent } else { Color32::from_rgb(20, 21, 24) };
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
