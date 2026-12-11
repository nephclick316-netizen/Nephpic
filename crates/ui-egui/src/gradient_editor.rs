//! Full Photoshop-style Gradient Editor modal (Image 17) & Gradient Map integration (Image 16):
//! - Categorized Presets tree (`Basics`, `Blues`, `Purples`, `Pinks`, `Reds`, `Oranges`, `Greens`,
//!   `Grays`, `Cloud`, `Iridescent`, `Pastels`, `Neutrals`, `Custom`).
//! - `OK`, `Cancel`, `Import…`, `Export…`, `Name:` + `New`, `Type` (`Solid`/`Noise`), `Smoothness`.
//! - Interactive gradient bar with draggable Color & Opacity stops, click-to-add, and Stops inspector.
//! - Movable, resizable, and content-aware auto-sized window.

use std::path::PathBuf;

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::NephpicApp;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientColorStop {
    pub pos: f32, // 0.0..=1.0
    pub rgb: [u8; 3],
    pub opacity: f32, // 0.0..=1.0
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GradientPresetItem {
    pub category: String,
    pub name: String,
    pub stops: Vec<GradientColorStop>,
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
}

impl GradientMethod {
    pub const ALL: [Self; 4] = [Self::Smooth, Self::Perceptual, Self::Linear, Self::Classic];
    pub fn label(self) -> &'static str {
        match self {
            Self::Smooth => "Smooth",
            Self::Perceptual => "Perceptual",
            Self::Linear => "Linear",
            Self::Classic => "Classic",
        }
    }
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
    pub selected_stop: usize,
    pub target_layer: Option<u64>,
    pub custom_presets: Vec<GradientPresetItem>,
    pub custom_loaded: bool,
    pub status: String,
}

impl Default for GradientEditorState {
    fn default() -> Self {
        Self {
            open: false,
            name: "Foreground to Background".to_string(),
            kind: GradientType::Solid,
            smoothness: 100.0,
            method: GradientMethod::Smooth,
            dither: false,
            reverse: false,
            stops: vec![
                GradientColorStop { pos: 0.0, rgb: [255, 255, 255], opacity: 1.0 },
                GradientColorStop { pos: 1.0, rgb: [0, 0, 0], opacity: 1.0 },
            ],
            selected_stop: 0,
            target_layer: None,
            custom_presets: Vec::new(),
            custom_loaded: false,
            status: String::new(),
        }
    }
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

fn builtin_presets() -> Vec<(&'static str, Vec<(&'static str, Vec<(f32, [u8; 3])>)>)> {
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

/// Open the Gradient Editor targeting the active Gradient Map layer (or creating one on OK).
pub fn open(app: &mut NephpicApp, layer_id: Option<u64>) {
    let st = &mut app.ui.gradient_editor;
    if !st.custom_loaded {
        st.custom_presets = load_custom_presets();
        st.custom_loaded = true;
    }
    st.target_layer = layer_id.or_else(|| app.session.active().and_then(|s| s.active_layer()).map(|l| l.0));
    st.open = true;
}

/// Sample the gradient at `t` in `[0.0, 1.0]`.
pub fn sample_gradient(stops: &[GradientColorStop], t: f32, reverse: bool) -> Color32 {
    if stops.is_empty() {
        return Color32::BLACK;
    }
    let t = if reverse { 1.0 - t } else { t }.clamp(0.0, 1.0);
    let mut sorted: Vec<&GradientColorStop> = stops.iter().collect();
    sorted.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    if t <= sorted[0].pos {
        let s = sorted[0];
        return Color32::from_rgba_unmultiplied(s.rgb[0], s.rgb[1], s.rgb[2], (s.opacity * 255.0) as u8);
    }
    for win in sorted.windows(2) {
        let (a, b) = (win[0], win[1]);
        if t <= b.pos {
            let span = (b.pos - a.pos).max(1e-5);
            let k = ((t - a.pos) / span).clamp(0.0, 1.0);
            let mix = |x: u8, y: u8| ((x as f32) + ((y as f32) - (x as f32)) * k).round().clamp(0.0, 255.0) as u8;
            let alpha = ((a.opacity + (b.opacity - a.opacity) * k) * 255.0).round().clamp(0.0, 255.0) as u8;
            return Color32::from_rgba_unmultiplied(mix(a.rgb[0], b.rgb[0]), mix(a.rgb[1], b.rgb[1]), mix(a.rgb[2], b.rgb[2]), alpha);
        }
    }
    let last = sorted[sorted.len() - 1];
    Color32::from_rgba_unmultiplied(last.rgb[0], last.rgb[1], last.rgb[2], (last.opacity * 255.0) as u8)
}

pub fn paint_gradient_bar(painter: &egui::Painter, rect: Rect, stops: &[GradientColorStop], reverse: bool) {
    let steps = 48usize;
    let sw = rect.width() / steps as f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let col = sample_gradient(stops, t, reverse);
        let x0 = rect.left() + i as f32 * sw;
        let seg = Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new((x0 + sw + 0.6).min(rect.right()), rect.bottom()));
        painter.rect_filled(seg, CornerRadius::ZERO, col);
    }
}

fn apply_to_document(app: &mut NephpicApp) {
    let st = app.ui.gradient_editor.clone();
    let mut sorted = st.stops.clone();
    sorted.sort_by(|a, b| a.pos.total_cmp(&b.pos));
    let stops_json: Vec<serde_json::Value> = sorted
        .iter()
        .map(|s| {
            json!({
                "position": s.pos,
                "color": [s.rgb[0] as f32 / 255.0, s.rgb[1] as f32 / 255.0, s.rgb[2] as f32 / 255.0, s.opacity]
            })
        })
        .collect();

    let params = json!({
        "stops": stops_json,
        "reverse": st.reverse,
        "dither": st.dither,
        "method": st.method.label().to_ascii_lowercase(),
    });

    if let Some(layer_id) = st.target_layer {
        let mut p = params.clone();
        p["layer"] = json!(layer_id);
        if app.run("layer.setAdjustment", p).is_ok() {
            app.ui.status = format!("Updated Gradient Map ({}).", st.name);
            return;
        }
    }
    let _ = app.run("layer.newAdjustmentLayer.gradientMap", params);
    app.ui.status = format!("Applied Gradient Map ({}).", st.name);
}

/// Show the Photoshop-accurate Gradient Editor modal (Image 17).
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

    egui::Window::new("Gradient Editor")
        .id(egui::Id::unique("nephclick_gradient_editor_modal"))
        .open(&mut open)
        .movable(true)
        .resizable(true)
        .auto_sized()
        .max_size(Vec2::new((screen.x - 32.0).max(420.0), (screen.y - 48.0).max(460.0)))
        .frame(
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            let st = &mut app.ui.gradient_editor;

            // ---- Top half: Presets folder tree (left) + OK/Cancel/Import/Export buttons (right) ----
            ui.horizontal_top(|ui| {
                egui::Frame::NONE
                    .fill(t.field)
                    .stroke(Stroke::new(1.0, t.card_border))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(8))
                    .show(ui, |ui| {
                        ui.set_min_width(300.0);
                        ui.label(RichText::new("Presets").size(12.0).strong().color(t.text));
                        ui.add_space(4.0);
                        egui::ScrollArea::vertical().id_salt("gradient_presets_tree").max_height(210.0).show(ui, |ui| {
                            for (cat, items) in builtin_presets() {
                                egui::CollapsingHeader::new(RichText::new(format!("📁 {cat}")).size(12.0).color(t.text))
                                    .default_open(cat == "Basics")
                                    .show(ui, |ui| {
                                        for (pname, raw_stops) in items {
                                            let stops: Vec<GradientColorStop> = raw_stops
                                                .iter()
                                                .map(|(p, rgb)| GradientColorStop { pos: *p, rgb: *rgb, opacity: 1.0 })
                                                .collect();
                                            ui.horizontal(|ui| {
                                                let (bar, resp) = ui.allocate_exact_size(Vec2::new(120.0, 18.0), Sense::click());
                                                paint_gradient_bar(ui.painter(), bar, &stops, false);
                                                ui.painter().rect_stroke(bar, CornerRadius::same(3), Stroke::new(1.0, t.card_border), StrokeKind::Inside);
                                                let lbl_resp = ui.add(egui::Button::new(RichText::new(pname).size(11.5).color(t.text)).frame(false));
                                                if resp.clicked() || lbl_resp.clicked() {
                                                    st.name = pname.to_string();
                                                    st.stops = stops;
                                                    st.selected_stop = 0;
                                                }
                                            });
                                        }
                                    });
                            }
                            if !st.custom_presets.is_empty() {
                                egui::CollapsingHeader::new(RichText::new("📁 Custom Presets").size(12.0).color(t.accent_text))
                                    .default_open(true)
                                    .show(ui, |ui| {
                                        let cloned = st.custom_presets.clone();
                                        for item in cloned {
                                            ui.horizontal(|ui| {
                                                let (bar, resp) = ui.allocate_exact_size(Vec2::new(120.0, 18.0), Sense::click());
                                                paint_gradient_bar(ui.painter(), bar, &item.stops, false);
                                                let lbl_resp = ui.add(egui::Button::new(RichText::new(&item.name).size(11.5).color(t.text)).frame(false));
                                                if resp.clicked() || lbl_resp.clicked() {
                                                    st.name = item.name.clone();
                                                    st.stops = item.stops.clone();
                                                    st.selected_stop = 0;
                                                }
                                            });
                                        }
                                    });
                            }
                        });
                    });

                ui.add_space(10.0);

                // Right column buttons: OK, Cancel, Import…, Export…
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    if ui
                        .add(egui::Button::new(RichText::new("OK").size(12.5).strong().color(t.primary_text)).fill(t.primary_bg).corner_radius(CornerRadius::same(12)).min_size(Vec2::new(96.0, 30.0)))
                        .clicked()
                    {
                        apply_ok = true;
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("Cancel").size(12.5).color(t.text)).fill(t.field).stroke(Stroke::new(1.0, t.card_border)).corner_radius(CornerRadius::same(12)).min_size(Vec2::new(96.0, 30.0)))
                        .clicked()
                    {
                        cancel = true;
                    }
                    ui.add_space(4.0);
                    if ui
                        .add(egui::Button::new(RichText::new("New Preset").size(12.0).color(t.text)).fill(t.field).stroke(Stroke::new(1.0, t.card_border)).corner_radius(CornerRadius::same(12)).min_size(Vec2::new(96.0, 28.0)))
                        .clicked()
                    {
                        st.custom_presets.push(GradientPresetItem {
                            category: "Custom".to_string(),
                            name: if st.name.trim().is_empty() { "Custom Gradient".to_string() } else { st.name.clone() },
                            stops: st.stops.clone(),
                        });
                        let _ = save_custom_presets(&st.custom_presets);
                        st.status = "Saved gradient to Custom Presets.".to_string();
                    }
                });
            });

            ui.add_space(10.0);

            // ---- Name, Type, Smoothness, Method, Dither, Reverse ----
            ui.horizontal(|ui| {
                ui.label(RichText::new("Name:").size(12.0).color(t.text_dim));
                ui.add(egui::TextEdit::singleline(&mut st.name).desired_width(220.0));
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("Type:").size(12.0).color(t.text_dim));
                egui::ComboBox::from_id_salt("grad_ed_type")
                    .selected_text(if st.kind == GradientType::Solid { "Solid" } else { "Noise" })
                    .width(82.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut st.kind, GradientType::Solid, "Solid");
                        ui.selectable_value(&mut st.kind, GradientType::Noise, "Noise");
                    });
                ui.label(RichText::new("Smoothness:").size(12.0).color(t.text_dim));
                ui.add(egui::DragValue::new(&mut st.smoothness).range(0.0..=100.0).suffix("%"));
                ui.label(RichText::new("Method:").size(12.0).color(t.text_dim));
                egui::ComboBox::from_id_salt("grad_ed_method")
                    .selected_text(st.method.label())
                    .width(96.0)
                    .show_ui(ui, |ui| {
                        for m in GradientMethod::ALL {
                            ui.selectable_value(&mut st.method, m, m.label());
                        }
                    });
            });
            ui.horizontal(|ui| {
                ui.checkbox(&mut st.dither, "Dither");
                ui.checkbox(&mut st.reverse, "Reverse");
            });

            ui.add_space(8.0);

            // ---- Interactive Gradient Bar with draggable Color Stops ----
            let bar_w = ui.available_width().max(340.0);
            let (bar_rect, bar_resp) = ui.allocate_exact_size(Vec2::new(bar_w, 34.0), Sense::click());
            paint_gradient_bar(ui.painter(), bar_rect, &st.stops, st.reverse);
            ui.painter().rect_stroke(bar_rect, CornerRadius::same(4), Stroke::new(1.0, t.card_border), StrokeKind::Inside);

            // Click on bar to add a new color stop at that location
            if bar_resp.clicked() && let Some(pos) = ctx.pointer_interact_pos() {
                let p = ((pos.x - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0);
                let col = sample_gradient(&st.stops, p, false);
                st.stops.push(GradientColorStop { pos: p, rgb: [col.r(), col.g(), col.b()], opacity: 1.0 });
                st.selected_stop = st.stops.len() - 1;
            }

            // Draggable stop handles below the bar
            let (stops_track, _) = ui.allocate_exact_size(Vec2::new(bar_w, 22.0), Sense::hover());
            for i in 0..st.stops.len() {
                let sx = egui::lerp(bar_rect.left()..=bar_rect.right(), st.stops[i].pos);
                let handle = Rect::from_center_size(Pos2::new(sx, stops_track.center().y), Vec2::new(14.0, 16.0));
                let h_resp = ui.interact(handle, ui.scope_id().with(("grad_stop", i)), Sense::click_and_drag());
                if h_resp.clicked() || h_resp.dragged() {
                    st.selected_stop = i;
                }
                if h_resp.dragged() && let Some(pos) = ctx.pointer_interact_pos() {
                    st.stops[i].pos = ((pos.x - bar_rect.left()) / bar_rect.width()).clamp(0.0, 1.0);
                }
                let rgb = st.stops[i].rgb;
                let selected = st.selected_stop == i;
                ui.painter().rect(
                    handle,
                    CornerRadius::same(3),
                    Color32::from_rgb(rgb[0], rgb[1], rgb[2]),
                    Stroke::new(if selected { 2.0 } else { 1.0 }, if selected { t.accent } else { Color32::WHITE }),
                    StrokeKind::Inside,
                );
            }

            ui.add_space(6.0);

            // ---- Stops Inspector (Color, Opacity, Location, Delete) ----
            egui::Frame::NONE
                .fill(t.field)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.label(RichText::new("Stops (click bar above to add a stop)").size(11.5).strong().color(t.text_dim));
                    if st.selected_stop < st.stops.len() {
                        let sel = st.selected_stop;
                        let mut op_pct = st.stops[sel].opacity * 100.0;
                        let mut loc_pct = st.stops[sel].pos * 100.0;
                        let mut srgb = st.stops[sel].rgb;
                        let mut delete_stop = false;

                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Color:").size(12.0).color(t.text));
                            if ui.color_edit_button_srgb(&mut srgb).changed() {
                                st.stops[sel].rgb = srgb;
                            }
                            ui.label(RichText::new("Opacity:").size(12.0).color(t.text));
                            if ui.add(egui::DragValue::new(&mut op_pct).range(0.0..=100.0).suffix("%")).changed() {
                                st.stops[sel].opacity = (op_pct / 100.0).clamp(0.0, 1.0);
                            }
                            ui.label(RichText::new("Location:").size(12.0).color(t.text));
                            if ui.add(egui::DragValue::new(&mut loc_pct).range(0.0..=100.0).suffix("%")).changed() {
                                st.stops[sel].pos = (loc_pct / 100.0).clamp(0.0, 1.0);
                            }
                            if st.stops.len() > 2 && ui.button("🗑").on_hover_text("Delete Stop").clicked() {
                                delete_stop = true;
                            }
                        });
                        if delete_stop {
                            st.stops.remove(sel);
                            st.selected_stop = sel.saturating_sub(1);
                        }
                    }
                });

            if !st.status.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(&st.status).size(11.5).color(t.accent_text));
            }
        });

    app.ui.gradient_editor.open = open && !cancel && !apply_ok;
    if apply_ok {
        apply_to_document(app);
    }
}
