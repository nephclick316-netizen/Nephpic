//! The Adjustments panel:
//! - **Presets** tab (Image 13): collapsible preset categories (`Portraits`, `Landscape`, `Photo Repair`,
//!   `Creative`, `Black & White`) rendering LIVE preview thumbnails of the active canvas with each preset's
//!   adjustment look applied. Clicking any preset applies it as a real non-destructive adjustment layer!
//! - **Single adjustments** tab (Image 14): clean 3-column icon grid of all 18 single adjustment layers.

use egui::{Color32, CornerRadius, FontId, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use nephpic_doc::DocId;
use serde_json::{Value, json};

use crate::NephpicApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
enum AdjustTab {
    #[default]
    Presets,
    Single,
}

#[derive(Clone)]
struct PresetDef {
    id: &'static str,
    name: &'static str,
    /// Preview tint/contrast/sat/bw parameters: (brightness, contrast, saturation, r_mul, g_mul, b_mul, bw)
    preview: (f32, f32, f32, f32, f32, f32, bool),
    /// Real Nephpic adjustment command + params applied when clicked.
    cmd: &'static str,
    params: fn() -> Value,
}

#[derive(Clone)]
struct PresetCategory {
    name: &'static str,
    presets: &'static [PresetDef],
}

const PORTRAIT_PRESETS: &[PresetDef] = &[
    PresetDef {
        id: "portrait_warm",
        name: "Warm Glow",
        preview: (0.04, 1.06, 1.12, 1.08, 1.02, 0.92, false),
        cmd: "layer.newAdjustmentLayer.photoFilter",
        params: || json!({ "color": "#EC8A00", "density": 22.0, "preserveLuminosity": true }),
    },
    PresetDef {
        id: "portrait_vivid",
        name: "Vivid Skin",
        preview: (0.03, 1.12, 1.24, 1.03, 1.01, 0.98, false),
        cmd: "layer.newAdjustmentLayer.vibrance",
        params: || json!({ "vibrance": 35, "saturation": 10 }),
    },
    PresetDef {
        id: "portrait_soft",
        name: "Soft Pastel",
        preview: (0.08, 0.90, 0.85, 1.04, 1.00, 1.03, false),
        cmd: "layer.newAdjustmentLayer.brightnessContrast",
        params: || json!({ "brightness": 16, "contrast": -12 }),
    },
    PresetDef {
        id: "portrait_dramatic",
        name: "Studio Pop",
        preview: (-0.02, 1.26, 1.08, 1.00, 1.00, 1.00, false),
        cmd: "layer.newAdjustmentLayer.brightnessContrast",
        params: || json!({ "brightness": -4, "contrast": 34 }),
    },
    PresetDef {
        id: "portrait_cool",
        name: "Cool Editorial",
        preview: (0.02, 1.08, 0.92, 0.93, 0.99, 1.09, false),
        cmd: "layer.newAdjustmentLayer.photoFilter",
        params: || json!({ "color": "#006DFF", "density": 18.0, "preserveLuminosity": true }),
    },
    PresetDef {
        id: "portrait_bw",
        name: "Classic B&W",
        preview: (0.02, 1.20, 0.0, 1.0, 1.0, 1.0, true),
        cmd: "layer.newAdjustmentLayer.blackWhite",
        params: || json!({ "reds": 45, "yellows": 65, "greens": 35, "cyans": 55, "blues": 20, "magentas": 80 }),
    },
];

const LANDSCAPE_PRESETS: &[PresetDef] = &[
    PresetDef {
        id: "land_golden",
        name: "Golden Hour",
        preview: (0.03, 1.14, 1.28, 1.10, 1.02, 0.86, false),
        cmd: "layer.newAdjustmentLayer.vibrance",
        params: || json!({ "vibrance": 45, "saturation": 14 }),
    },
    PresetDef {
        id: "land_crisp",
        name: "Crisp Sky",
        preview: (0.01, 1.22, 1.18, 0.94, 1.00, 1.12, false),
        cmd: "layer.newAdjustmentLayer.colorBalance",
        params: || json!({ "midtones": [-8, 4, 18] }),
    },
    PresetDef {
        id: "land_moody",
        name: "Moody Forest",
        preview: (-0.06, 1.24, 0.78, 0.92, 1.04, 0.96, false),
        cmd: "layer.newAdjustmentLayer.exposure",
        params: || json!({ "exposure": -0.35, "offset": 0.0, "gamma": 0.92 }),
    },
    PresetDef {
        id: "land_airy",
        name: "Bright & Airy",
        preview: (0.10, 0.95, 1.05, 1.02, 1.02, 1.04, false),
        cmd: "layer.newAdjustmentLayer.exposure",
        params: || json!({ "exposure": 0.45, "offset": 0.01, "gamma": 1.06 }),
    },
    PresetDef {
        id: "land_bw",
        name: "Dramatic B&W",
        preview: (-0.03, 1.35, 0.0, 1.0, 1.0, 1.0, true),
        cmd: "layer.newAdjustmentLayer.blackWhite",
        params: || json!({ "reds": 55, "yellows": 70, "greens": 40, "cyans": 20, "blues": 10, "magentas": 60 }),
    },
];

const REPAIR_PRESETS: &[PresetDef] = &[
    PresetDef {
        id: "repair_lift",
        name: "Lift Exposure",
        preview: (0.12, 1.04, 1.02, 1.0, 1.0, 1.0, false),
        cmd: "layer.newAdjustmentLayer.exposure",
        params: || json!({ "exposure": 0.65, "offset": 0.0, "gamma": 1.08 }),
    },
    PresetDef {
        id: "repair_contrast",
        name: "Auto Punch",
        preview: (0.0, 1.24, 1.12, 1.0, 1.0, 1.0, false),
        cmd: "layer.newAdjustmentLayer.brightnessContrast",
        params: || json!({ "brightness": 4, "contrast": 28 }),
    },
    PresetDef {
        id: "repair_warmth",
        name: "Fix Cool Cast",
        preview: (0.02, 1.04, 1.06, 1.08, 1.02, 0.90, false),
        cmd: "layer.newAdjustmentLayer.photoFilter",
        params: || json!({ "color": "#EC8A00", "density": 25.0, "preserveLuminosity": true }),
    },
];

const CREATIVE_PRESETS: &[PresetDef] = &[
    PresetDef {
        id: "creative_cinema",
        name: "Teal & Orange",
        preview: (-0.01, 1.20, 1.18, 1.08, 0.98, 1.10, false),
        cmd: "layer.newAdjustmentLayer.colorBalance",
        params: || json!({ "shadows": [-18, 8, 16], "highlights": [18, 6, -12] }),
    },
    PresetDef {
        id: "creative_vintage",
        name: "Vintage Film",
        preview: (0.03, 0.92, 0.78, 1.08, 1.03, 0.88, false),
        cmd: "layer.newAdjustmentLayer.hueSaturation",
        params: || json!({ "hue": 4, "saturation": -22, "lightness": 4 }),
    },
    PresetDef {
        id: "creative_noir",
        name: "High-Key Noir",
        preview: (0.0, 1.48, 0.0, 1.0, 1.0, 1.0, true),
        cmd: "layer.newAdjustmentLayer.gradientMap",
        params: || json!({}),
    },
];

const CATEGORIES: &[PresetCategory] = &[
    PresetCategory { name: "Portraits", presets: PORTRAIT_PRESETS },
    PresetCategory { name: "Landscape", presets: LANDSCAPE_PRESETS },
    PresetCategory { name: "Photo Repair", presets: REPAIR_PRESETS },
    PresetCategory { name: "Creative", presets: CREATIVE_PRESETS },
];

/// Single adjustments 3-column grid (matching Image 14).
const SINGLE_ADJUSTMENTS: &[(&str, &str, &str)] = &[
    ("◈", "Color and\nvibrance", "vibrance"),
    ("☼", "Brightness/\nContrast", "brightnessContrast"),
    ("▤", "Levels", "levels"),
    ("〰", "Curves", "curves"),
    ("±", "Exposure", "exposure"),
    ("◐", "Hue/\nSaturation", "hueSaturation"),
    ("⚖", "Color\nBalance", "colorBalance"),
    ("◧", "Black &\nWhite", "blackWhite"),
    ("📷", "Photo Filter", "photoFilter"),
    ("◎", "Channel\nMixer", "channelMixer"),
    ("▦", "Color\nLookup", "colorLookup"),
    ("◩", "Selective\nColor", "selectiveColor"),
    ("◑", "Invert", "invert"),
    ("▤", "Posterize", "posterize"),
    ("◪", "Threshold", "threshold"),
    ("▥", "Gradient\nMap", "gradientMap"),
];

#[derive(Clone)]
struct CachedPresetThumbs {
    doc_id: DocId,
    revision: u64,
    textures: std::collections::HashMap<String, egui::TextureHandle>,
}

fn tab_state_id() -> egui::Id {
    egui::Id::unique("nephclick_adjustments_tab_state")
}

fn thumbs_cache_id() -> egui::Id {
    egui::Id::unique("nephclick_adjustments_live_thumbs")
}

fn ensure_live_preset_thumbs(app: &NephpicApp, ctx: &egui::Context) -> Option<CachedPresetThumbs> {
    let st = app.session.active()?;
    let doc_id = st.doc.id;
    let rev = st.revision;

    if let Some(existing) = ctx.data(|d| d.get_temp::<CachedPresetThumbs>(thumbs_cache_id()))
        && existing.doc_id == doc_id
        && existing.revision == rev
    {
        return Some(existing);
    }

    // Generate a small 96px thumbnail of the actual active canvas once, then apply each preset's look to it!
    let base = nephpic_compose::thumbnail(&st.doc, 96);
    let w = base.width as usize;
    let h = base.height as usize;
    let mut textures = std::collections::HashMap::new();

    for cat in CATEGORIES {
        for preset in cat.presets {
            let (bri, con, sat, rm, gm, bm, bw) = preset.preview;
            let mut px = base.pixels.clone();
            for chunk in px.as_chunks_mut::<4>().0.iter_mut() {
                let mut r = chunk[0] as f32 / 255.0;
                let mut g = chunk[1] as f32 / 255.0;
                let mut b = chunk[2] as f32 / 255.0;

                r = ((r - 0.5) * con + 0.5 + bri) * rm;
                g = ((g - 0.5) * con + 0.5 + bri) * gm;
                b = ((b - 0.5) * con + 0.5 + bri) * bm;

                let lum = 0.299 * r + 0.587 * g + 0.114 * b;
                if bw {
                    r = lum;
                    g = lum;
                    b = lum;
                } else {
                    r = lum + (r - lum) * sat;
                    g = lum + (g - lum) * sat;
                    b = lum + (b - lum) * sat;
                }
                chunk[0] = (r.clamp(0.0, 1.0) * 255.0) as u8;
                chunk[1] = (g.clamp(0.0, 1.0) * 255.0) as u8;
                chunk[2] = (b.clamp(0.0, 1.0) * 255.0) as u8;
            }
            let img = egui::ColorImage::from_rgba_unmultiplied([w, h], &px);
            let tex = ctx.load_texture(format!("adj-preset-{}-{doc_id:?}-{rev}", preset.id), img, egui::TextureOptions::LINEAR);
            textures.insert(preset.id.to_string(), tex);
        }
    }

    let cache = CachedPresetThumbs { doc_id, revision: rev, textures };
    ctx.data_mut(|d| d.insert_temp(thumbs_cache_id(), cache.clone()));
    Some(cache)
}

/// The Adjustments panel body with Presets (live canvas previews) + Single adjustments grid.
pub(crate) fn panel(app: &mut NephpicApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let t = crate::theme::Tokens::get(&ctx);
    let mut tab = ctx.data_mut(|d| d.get_temp::<AdjustTab>(tab_state_id()).unwrap_or(AdjustTab::Presets));

    // ---- Tab bar: Presets | Single adjustments (matching Images 13 & 14) ----
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 14.0;
        for (item, label) in [(AdjustTab::Presets, "Presets"), (AdjustTab::Single, "Single adjustments")] {
            let active = tab == item;
            let color = if active { t.text } else { t.text_dim };
            let resp = ui.add(egui::Button::new(RichText::new(label).size(12.5).strong().color(color)).frame(false));
            if active {
                let y = resp.rect.bottom() + 2.0;
                ui.painter().line_segment([egui::pos2(resp.rect.left(), y), egui::pos2(resp.rect.right(), y)], Stroke::new(2.0, t.accent));
            }
            if resp.clicked() {
                tab = item;
            }
        }
    });
    ui.add_space(6.0);
    ui.separator();
    ui.add_space(6.0);

    let mut pending_cmd: Option<(&'static str, Value)> = None;

    egui::ScrollArea::vertical().id_salt("adjustments_panel_scroll").auto_shrink([false, false]).show(ui, |ui| match tab {
        AdjustTab::Presets => {
            let live = ensure_live_preset_thumbs(app, &ctx);
            for (ci, cat) in CATEGORIES.iter().enumerate() {
                egui::CollapsingHeader::new(RichText::new(cat.name).size(12.5).strong().color(t.text))
                    .id_salt(("adj_preset_cat", ci))
                    .default_open(ci < 2)
                    .show(ui, |ui| {
                        let (cols, cell_w) = grid_metrics(ui.available_width(), 84.0, 6.0);
                        let cell_h = (cell_w * 0.78).round() + 18.0;
                        for row in cat.presets.chunks(cols) {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                for preset in row {
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(cell_w, cell_h), Sense::click());
                                    let img_rect = Rect::from_min_max(rect.min, egui::pos2(rect.right(), rect.bottom() - 18.0));
                                    ui.painter().rect_filled(img_rect, CornerRadius::same(8), t.field);
                                    if let Some(tex) = live.as_ref().and_then(|c| c.textures.get(preset.id)) {
                                        // Centre-crop the thumbnail to the cell so nothing is stretched.
                                        let uv = cover_uv(tex.size_vec2(), img_rect.size());
                                        ui.painter().with_clip_rect(img_rect).image(tex.id(), img_rect, uv, Color32::WHITE);
                                    }
                                    let selected_look = resp.hovered() || resp.has_focus();
                                    let stroke = if selected_look { Stroke::new(2.0, t.accent) } else { Stroke::new(1.0, t.card_border) };
                                    ui.painter().rect_stroke(img_rect, CornerRadius::same(8), stroke, StrokeKind::Inside);
                                    let cap = Rect::from_min_max(egui::pos2(rect.left(), img_rect.bottom()), rect.max);
                                    let galley = elided(ui, preset.name, 10.5, if selected_look { t.text } else { t.text_dim }, cap.width() - 4.0);
                                    ui.painter().galley(egui::pos2(cap.center().x - galley.size().x * 0.5, cap.top() + 3.0), galley, t.text);
                                    if resp.on_hover_text(format!("Add “{}” as an adjustment layer", preset.name)).clicked() {
                                        pending_cmd = Some((preset.cmd, (preset.params)()));
                                    }
                                }
                            });
                            ui.add_space(6.0);
                        }
                    });
            }
        }
        AdjustTab::Single => {
            let (cols, cell_w) = grid_metrics(ui.available_width(), 78.0, 6.0);
            let cell_h = 64.0;
            for row in SINGLE_ADJUSTMENTS.chunks(cols) {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for &(icon, label, key) in row {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(cell_w, cell_h), Sense::click());
                        let hot = resp.hovered() || resp.has_focus();
                        let bg = if hot { t.hover } else { t.field };
                        let stroke = if hot { Stroke::new(1.5, t.accent) } else { Stroke::new(1.0, t.card_border) };
                        ui.painter().rect(rect, CornerRadius::same(10), bg, stroke, StrokeKind::Inside);
                        ui.painter().text(egui::pos2(rect.center().x, rect.top() + 18.0), egui::Align2::CENTER_CENTER, icon, FontId::proportional(17.0), if hot { t.accent } else { t.icon });
                        let text = label.replace('\n', " ");
                        let job = egui::text::LayoutJob {
                            wrap: egui::text::TextWrapping { max_width: cell_w - 8.0, max_rows: 2, break_anywhere: false, overflow_character: Some('…') },
                            halign: egui::Align::Center,
                            ..egui::text::LayoutJob::simple(text.clone(), FontId::proportional(10.5), t.text, cell_w - 8.0)
                        };
                        let galley = ui.fonts_mut(|f| f.layout_job(job));
                        ui.painter().galley(egui::pos2(rect.center().x, rect.top() + 32.0), galley, t.text);
                        if resp.on_hover_text(format!("Add a {text} adjustment layer")).clicked() {
                            pending_cmd = Some(("single", json!(key)));
                        }
                    }
                });
                ui.add_space(6.0);
            }
        }
    });

    ctx.data_mut(|d| d.insert_temp(tab_state_id(), tab));

    if let Some((cmd, params)) = pending_cmd {
        let result = if cmd == "single" {
            match params.as_str() {
                Some(key) => app.run(&format!("layer.newAdjustmentLayer.{key}"), json!({})),
                None => Ok(Value::Null),
            }
        } else {
            // A preset whose look the command can't take still adds its layer with the defaults.
            app.run(cmd, params).or_else(|_| app.run(cmd, json!({})))
        };
        if let Err(e) = result {
            app.ui.status = e;
            app.ui.status_error = true;
        }
    }
}

/// Columns and cell width for a grid that fills `avail`: as many columns of at least `min_cell` as fit, at least two.
fn grid_metrics(avail: f32, min_cell: f32, gap: f32) -> (usize, f32) {
    let avail = avail.max(min_cell * 2.0 + gap);
    let cols = (((avail + gap) / (min_cell + gap)).floor() as usize).clamp(2, 6);
    let cell = ((avail - gap * (cols - 1) as f32) / cols as f32).floor();
    (cols, cell)
}

/// The UV rectangle that fills `dst` with an image of size `src` without stretching it (centre crop).
fn cover_uv(src: Vec2, dst: Vec2) -> Rect {
    if src.x <= 0.0 || src.y <= 0.0 || dst.x <= 0.0 || dst.y <= 0.0 {
        return Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    }
    let (sa, da) = (src.x / src.y, dst.x / dst.y);
    if sa > da {
        let w = da / sa;
        Rect::from_min_max(egui::pos2((1.0 - w) * 0.5, 0.0), egui::pos2((1.0 + w) * 0.5, 1.0))
    } else {
        let h = sa / da;
        Rect::from_min_max(egui::pos2(0.0, (1.0 - h) * 0.5), egui::pos2(1.0, (1.0 + h) * 0.5))
    }
}

/// One line of text, cut with an ellipsis to `max_w`.
fn elided(ui: &egui::Ui, text: &str, size: f32, color: Color32, max_w: f32) -> std::sync::Arc<egui::Galley> {
    let job = egui::text::LayoutJob {
        wrap: egui::text::TextWrapping { max_width: max_w.max(10.0), max_rows: 1, break_anywhere: true, overflow_character: Some('…') },
        ..egui::text::LayoutJob::simple_singleline(text.to_string(), FontId::proportional(size), color)
    };
    ui.fonts_mut(|f| f.layout_job(job))
}
