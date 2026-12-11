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
            for chunk in px.chunks_exact_mut(4) {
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

    egui::ScrollArea::vertical().id_salt("adjustments_panel_scroll").show(ui, |ui| match tab {
        AdjustTab::Presets => {
            let live = ensure_live_preset_thumbs(app, &ctx);
            for (ci, cat) in CATEGORIES.iter().enumerate() {
                egui::CollapsingHeader::new(RichText::new(cat.name).size(12.5).strong().color(t.text))
                    .default_open(ci < 2)
                    .show(ui, |ui| {
                        let avail = ui.available_width().max(180.0);
                        let gap = 6.0;
                        let cell_w = ((avail - gap * 2.0) / 3.0).clamp(56.0, 96.0);
                        let cell_h = (cell_w * 0.85).round();

                        let mut i = 0;
                        while i < cat.presets.len() {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = gap;
                                for _ in 0..3 {
                                    if i >= cat.presets.len() {
                                        break;
                                    }
                                    let preset = &cat.presets[i];
                                    let (rect, resp) = ui.allocate_exact_size(Vec2::new(cell_w, cell_h), Sense::click());
                                    ui.painter().rect_filled(rect, CornerRadius::same(8), t.field);
                                    if let Some(tex) = live.as_ref().and_then(|c| c.textures.get(preset.id)) {
                                        ui.painter().image(
                                            tex.id(),
                                            rect,
                                            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                                            Color32::WHITE,
                                        );
                                    }
                                    // Subtle caption bar at bottom of live thumbnail
                                    let cap_rect = Rect::from_min_max(egui::pos2(rect.left(), rect.bottom() - 16.0), rect.max);
                                    ui.painter().rect_filled(cap_rect, CornerRadius { nw: 0, ne: 0, sw: 8, se: 8 }, Color32::from_black_alpha(150));
                                    ui.painter().text(cap_rect.center(), egui::Align2::CENTER_CENTER, preset.name, FontId::proportional(9.5), Color32::WHITE);
                                    let stroke = if resp.hovered() { Stroke::new(1.5, t.accent) } else { Stroke::new(1.0, t.card_border) };
                                    ui.painter().rect_stroke(rect, CornerRadius::same(8), stroke, StrokeKind::Inside);

                                    if resp.on_hover_text(format!("Apply {} preset", preset.name)).clicked() {
                                        pending_cmd = Some((preset.cmd, (preset.params)()));
                                    }
                                    i += 1;
                                }
                            });
                            ui.add_space(gap);
                        }
                    });
            }
        }
        AdjustTab::Single => {
            let avail = ui.available_width().max(180.0);
            let gap = 6.0;
            let cell_w = ((avail - gap * 2.0) / 3.0).clamp(58.0, 96.0);
            let cell_h = 58.0;
            let mut i = 0;
            while i < SINGLE_ADJUSTMENTS.len() {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for _ in 0..3 {
                        if i >= SINGLE_ADJUSTMENTS.len() {
                            break;
                        }
                        let (icon, label, key) = SINGLE_ADJUSTMENTS[i];
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(cell_w, cell_h), Sense::click());
                        let bg = if resp.hovered() { t.hover } else { t.field };
                        let stroke = if resp.hovered() { Stroke::new(1.2, t.accent) } else { Stroke::new(1.0, t.card_border) };
                        ui.painter().rect(rect, CornerRadius::same(8), bg, stroke, StrokeKind::Inside);
                        ui.painter().text(egui::pos2(rect.center().x, rect.top() + 18.0), egui::Align2::CENTER_CENTER, icon, FontId::proportional(16.0), t.icon);
                        ui.painter().text(egui::pos2(rect.center().x, rect.top() + 40.0), egui::Align2::CENTER_CENTER, label, FontId::proportional(10.0), t.text);
                        if resp.clicked() {
                            pending_cmd = Some(("single", json!(key)));
                        }
                        i += 1;
                    }
                });
                ui.add_space(gap);
            }
        }
    });

    ctx.data_mut(|d| d.insert_temp(tab_state_id(), tab));

    if let Some((cmd, params)) = pending_cmd {
        if cmd == "single" {
            if let Some(key) = params.as_str() {
                let _ = app.run(&format!("layer.newAdjustmentLayer.{key}"), json!({}));
            }
        } else {
            let _ = app.run(cmd, params);
        }
    }
}
