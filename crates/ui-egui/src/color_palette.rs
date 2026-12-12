//! Window > Color Palette:
//! - Sample any color from anywhere on the screen (native macOS `NSColorSampler` loupe, or picker).
//! - Automatically generates 5 harmonious colors and 5 matching gradients.
//! - Apply any color or gradient via Auto-apply, Fill, Stroke, Layer Effect, Rectangle Tool, or Text.

use std::sync::mpsc;

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, StrokeKind, Vec2};
use serde_json::json;

use crate::NephpicApp;
use crate::macos_native::{format_hex_rgb, parse_hex_rgb};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum HarmonyMode {
    #[default]
    Balanced,
    Analogous,
    Complementary,
    SplitComplementary,
    Triadic,
    Monochromatic,
}

impl HarmonyMode {
    pub const ALL: [Self; 6] = [
        Self::Balanced,
        Self::Analogous,
        Self::Complementary,
        Self::SplitComplementary,
        Self::Triadic,
        Self::Monochromatic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Balanced => "Balanced",
            Self::Analogous => "Analogous",
            Self::Complementary => "Complementary",
            Self::SplitComplementary => "Split-Comp",
            Self::Triadic => "Triadic",
            Self::Monochromatic => "Mono",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PaletteSelection {
    Color(usize),
    Gradient(usize),
}

impl Default for PaletteSelection {
    fn default() -> Self {
        Self::Color(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApplyTarget {
    Auto,
    Fill,
    Stroke,
    LayerEffect,
    RectangleTool,
    Text,
}

/// Persistent UI state for the Color Palette window.
#[derive(Clone, Debug, PartialEq)]
pub struct ColorPaletteState {
    pub open: bool,
    pub base_rgb: [u8; 3],
    pub hex_input: String,
    pub harmony: HarmonyMode,
    pub colors: [[u8; 3]; 5],
    pub locked: [bool; 5],
    pub gradients: [[[u8; 3]; 3]; 5],
    pub selected: PaletteSelection,
    pub picking_screen: bool,
    pub status: String,
}

impl Default for ColorPaletteState {
    fn default() -> Self {
        let base = [232, 77, 36]; // Signature vermilion accent
        let colors = generate_five_colors(base, HarmonyMode::Balanced);
        let gradients = generate_five_gradients(&colors);
        Self {
            open: false,
            base_rgb: base,
            hex_input: format_hex_rgb(base),
            harmony: HarmonyMode::Balanced,
            colors,
            locked: [false; 5],
            gradients,
            selected: PaletteSelection::Color(0),
            picking_screen: false,
            status: String::new(),
        }
    }
}

impl ColorPaletteState {
    pub fn regenerate(&mut self) {
        let fresh = generate_five_colors(self.base_rgb, self.harmony);
        for i in 0..5 {
            if !self.locked[i] {
                self.colors[i] = fresh[i];
            }
        }
        self.gradients = generate_five_gradients(&self.colors);
        self.hex_input = format_hex_rgb(self.base_rgb);
    }

    pub fn set_base(&mut self, rgb: [u8; 3]) {
        self.base_rgb = rgb;
        self.regenerate();
    }
}

/// Background channel for non-blocking screen color picking, stored in egui temp data.
#[derive(Clone)]
struct ScreenPickSlot(std::sync::Arc<std::sync::Mutex<Option<PickReceiver>>>);

/// Where a screen pick's colour arrives.
type PickReceiver = mpsc::Receiver<Result<[u8; 3], String>>;

fn screen_pick_slot_id() -> egui::Id {
    egui::Id::unique("nephclick_color_palette_screen_pick")
}

fn start_screen_pick(ctx: &egui::Context, state: &mut ColorPaletteState) {
    let (tx, rx) = mpsc::channel();
    let ctx_wake = ctx.clone();
    std::thread::spawn(move || {
        let res = crate::macos_native::pick_screen_color_blocking();
        let _ = tx.send(res);
        ctx_wake.request_repaint();
    });
    ctx.data_mut(|d| {
        d.insert_temp(screen_pick_slot_id(), ScreenPickSlot(std::sync::Arc::new(std::sync::Mutex::new(Some(rx)))));
    });
    state.picking_screen = true;
    state.status = "Click anywhere on your screen to pick a color…".to_string();
}

fn poll_screen_pick(ctx: &egui::Context, state: &mut ColorPaletteState) {
    if !state.picking_screen {
        return;
    }
    let Some(slot) = ctx.data(|d| d.get_temp::<ScreenPickSlot>(screen_pick_slot_id())) else {
        state.picking_screen = false;
        return;
    };
    let Ok(mut guard) = slot.0.lock() else { return };
    if let Some(rx) = guard.as_ref() {
        match rx.try_recv() {
            Ok(Ok(rgb)) => {
                state.set_base(rgb);
                state.picking_screen = false;
                state.status = format!("Picked {} from screen — generated 5 colors & 5 gradients.", format_hex_rgb(rgb));
                *guard = None;
            }
            Ok(Err(err)) => {
                state.picking_screen = false;
                state.status = err;
                *guard = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.picking_screen = false;
                *guard = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Show the floating/dockable Color Palette Generator window (`Window > Color Palette`).
pub fn show_window(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.color_palette.open {
        return;
    }
    poll_screen_pick(ctx, &mut app.ui.color_palette);

    let t = crate::theme::Tokens::get(ctx);
    let mut open = app.ui.color_palette.open;
    let mut apply_request: Option<ApplyTarget> = None;
    let mut save_swatches = false;

    let screen = ctx.content_rect().size();
    egui::Window::new("Color Palette Generator")
        .id(egui::Id::unique("nephclick_color_palette_window"))
        .open(&mut open)
        .movable(true)
        .resizable(true)
        .default_size(Vec2::new(440.0_f32.min(screen.x - 40.0), 600.0_f32.min(screen.y - 60.0)))
        .min_size(Vec2::new(340.0, 360.0))
        .max_size(Vec2::new((screen.x - 24.0).max(340.0), (screen.y - 48.0).max(360.0)))
        .frame(
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| crate::input_shield::fixed_body(ui, |ui| egui::ScrollArea::vertical().id_salt("color_palette_body").auto_shrink([false, false]).show(ui, |ui| {
            let st = &mut app.ui.color_palette;

            // ---- Top bar: Pick from anywhere on screen + base color swatch ----
            ui.horizontal(|ui| {
                let pick_label = if st.picking_screen { "Picking from Screen…" } else { "⊕ Pick Anywhere on Screen" };
                let pick_btn = egui::Button::new(RichText::new(pick_label).size(12.5).strong().color(Color32::WHITE))
                    .fill(t.accent)
                    .corner_radius(CornerRadius::same(14))
                    .min_size(Vec2::new(186.0, 32.0));
                if ui.add_enabled(!st.picking_screen, pick_btn).clicked() {
                    start_screen_pick(ctx, st);
                }

                let mut srgb = st.base_rgb;
                if ui.color_edit_button_srgb(&mut srgb).changed() {
                    st.set_base(srgb);
                }

                let hex_resp = crate::input_shield::text_field(ui, egui::TextEdit::singleline(&mut st.hex_input).desired_width(72.0));
                if hex_resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Some(parsed) = parse_hex_rgb(&st.hex_input) {
                        st.set_base(parsed);
                    } else {
                        st.hex_input = format_hex_rgb(st.base_rgb);
                    }
                }
            });

            ui.add_space(10.0);

            // ---- Harmony rule pills ----
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
                for mode in HarmonyMode::ALL {
                    let active = st.harmony == mode;
                    let bg = if active { t.primary_bg } else { t.field };
                    let fg = if active { t.primary_text } else { t.text_dim };
                    let btn = egui::Button::new(RichText::new(mode.label()).size(11.5).color(fg))
                        .fill(bg)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(10));
                    if ui.add(btn).clicked() {
                        st.harmony = mode;
                        st.regenerate();
                    }
                }
            });

            ui.add_space(12.0);

            // ---- 5 Harmonious Colors ----
            ui.horizontal(|ui| {
                ui.label(RichText::new("5 Palette Colors").size(13.0).strong().color(t.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("+ Save to Swatches").size(11.0).color(t.accent_text)).frame(false)).clicked() {
                        save_swatches = true;
                    }
                });
            });
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let swatch_w = ((ui.available_width() - 32.0) / 5.0).max(48.0);
                for i in 0..5 {
                    let rgb = st.colors[i];
                    let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                    let selected = st.selected == PaletteSelection::Color(i);
                    ui.vertical(|ui| {
                        let (rect, resp) = ui.allocate_exact_size(Vec2::new(swatch_w, 56.0), Sense::click());
                        let stroke = if selected { Stroke::new(2.5, t.accent) } else { Stroke::new(1.0, t.card_border) };
                        ui.painter().rect(rect, CornerRadius::same(10), color, stroke, StrokeKind::Inside);
                        if resp.clicked() {
                            st.selected = PaletteSelection::Color(i);
                        }
                        if resp.double_clicked() {
                            st.selected = PaletteSelection::Color(i);
                            apply_request = Some(ApplyTarget::Auto);
                        }
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format_hex_rgb(rgb)).size(9.5).color(t.text_dim));
                            let lock_glyph = if st.locked[i] { "🔒" } else { "○" };
                            if ui.add(egui::Button::new(RichText::new(lock_glyph).size(9.5)).frame(false)).clicked() {
                                st.locked[i] = !st.locked[i];
                            }
                        });
                    });
                }
            });

            ui.add_space(14.0);

            // ---- 5 Matching Gradients ----
            ui.label(RichText::new("5 Matching Gradients").size(13.0).strong().color(t.text));
            ui.add_space(6.0);

            for g in 0..5 {
                let stops = st.gradients[g];
                let selected = st.selected == PaletteSelection::Gradient(g);
                let w = ui.available_width();
                let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), Sense::click());
                paint_horizontal_gradient(ui.painter(), rect, stops);
                let stroke = if selected { Stroke::new(2.5, t.accent) } else { Stroke::new(1.0, t.card_border) };
                ui.painter().rect_stroke(rect, CornerRadius::same(9), stroke, StrokeKind::Inside);
                if resp.clicked() {
                    st.selected = PaletteSelection::Gradient(g);
                }
                if resp.double_clicked() {
                    st.selected = PaletteSelection::Gradient(g);
                    apply_request = Some(ApplyTarget::Auto);
                }
                ui.add_space(5.0);
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            // ---- Apply Actions ----
            let sel_desc = match st.selected {
                PaletteSelection::Color(i) => format!("Selected Color: {}", format_hex_rgb(st.colors[i])),
                PaletteSelection::Gradient(i) => {
                    let g = st.gradients[i];
                    format!("Selected Gradient {}: {} → {}", i + 1, format_hex_rgb(g[0]), format_hex_rgb(g[2]))
                }
            };
            ui.label(RichText::new(sel_desc).size(12.0).strong().color(t.text));
            ui.add_space(6.0);

            // Auto Apply primary pill
            let auto_btn = egui::Button::new(RichText::new("✦ Auto Apply to Active Layer / Tool").size(12.5).strong().color(t.primary_text))
                .fill(t.primary_bg)
                .corner_radius(CornerRadius::same(14))
                .min_size(Vec2::new(ui.available_width(), 34.0));
            if ui.add(auto_btn).clicked() {
                apply_request = Some(ApplyTarget::Auto);
            }

            ui.add_space(6.0);

            // Specific target pills (2 rows)
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for (label, target) in [
                    ("Apply to Fill", ApplyTarget::Fill),
                    ("Apply to Stroke", ApplyTarget::Stroke),
                    ("As Layer Effect", ApplyTarget::LayerEffect),
                    ("Rectangle Tool", ApplyTarget::RectangleTool),
                    ("Apply to Text", ApplyTarget::Text),
                ] {
                    let btn = egui::Button::new(RichText::new(label).size(12.0).color(t.text))
                        .fill(t.field)
                        .stroke(Stroke::new(1.0, t.card_border))
                        .corner_radius(CornerRadius::same(10))
                        .min_size(Vec2::new(104.0, 28.0));
                    if ui.add(btn).clicked() {
                        apply_request = Some(target);
                    }
                }
            });

            if !st.status.is_empty() {
                ui.add_space(8.0);
                ui.label(RichText::new(&st.status).size(11.5).color(t.text_dim));
            }
        })));

    app.ui.color_palette.open = open;

    if save_swatches {
        let colors = app.ui.color_palette.colors;
        for (idx, rgb) in colors.iter().enumerate() {
            let name = format!("Palette {} ({})", idx + 1, format_hex_rgb(*rgb));
            if let Err(e) = app.run("swatches.add", json!({ "name": name, "color": [rgb[0], rgb[1], rgb[2], 255] })) {
                app.ui.color_palette.status = format!("Couldn't add swatches: {e}");
                return;
            }
        }
        app.ui.color_palette.status = "Added all 5 palette colours to Swatches.".to_string();
    }

    if let Some(target) = apply_request {
        apply_selection(app, target);
    }
}

/// Apply the currently selected color or gradient to the requested target using Nephpic's engine commands.
pub fn apply_selection(app: &mut NephpicApp, target: ApplyTarget) {
    let selected = app.ui.color_palette.selected;
    let rgb = match selected {
        PaletteSelection::Color(i) => app.ui.color_palette.colors[i],
        PaletteSelection::Gradient(i) => app.ui.color_palette.gradients[i][0],
    };
    let hex = format_hex_rgb(rgb);

    let effective_target = match target {
        ApplyTarget::Auto => {
            if matches!(app.ui.tool, crate::state::Tool::Type | crate::state::Tool::VerticalType) {
                ApplyTarget::Text
            } else if matches!(app.ui.tool, crate::state::Tool::Rectangle | crate::state::Tool::EllipseShape | crate::state::Tool::Polygon | crate::state::Tool::CustomShape) {
                ApplyTarget::RectangleTool
            } else if matches!(selected, PaletteSelection::Gradient(_)) {
                ApplyTarget::LayerEffect
            } else {
                ApplyTarget::Fill
            }
        }
        other => other,
    };

    let rgba = [rgb[0], rgb[1], rgb[2], 255];
    let has_doc = app.session.active().is_some();
    let result: Result<String, String> = match effective_target {
        ApplyTarget::Fill | ApplyTarget::Auto => (|| {
            app.run("tools.setColors", json!({ "foreground": rgba }))?;
            if !has_doc {
                return Ok(format!("Set Foreground color to {hex}. Open a document to fill."));
            }
            match selected {
                PaletteSelection::Color(_) => {
                    app.run("edit.fill", json!({ "contents": "color", "color": hex }))?;
                    Ok(format!("Filled with {hex}."))
                }
                PaletteSelection::Gradient(gi) => {
                    let g = app.ui.color_palette.gradients[gi];
                    apply_gradient_overlay(app, g)?;
                    Ok(format!("Applied Gradient {} ({} → {}).", gi + 1, format_hex_rgb(g[0]), format_hex_rgb(g[2])))
                }
            }
        })(),
        ApplyTarget::Stroke => (|| {
            app.run("tools.setColors", json!({ "background": rgba }))?;
            if !has_doc {
                return Ok(format!("Set Background color to {hex}. Open a document to add a stroke."));
            }
            app.run("layer.layerStyle.stroke", json!({ "color": hex, "size": 4, "position": "outside", "add": true }))?;
            Ok(format!("Added a {hex} stroke to the layer."))
        })(),
        ApplyTarget::LayerEffect => (|| {
            if !has_doc {
                return Ok(format!("Open a document to apply {hex} as a Layer Effect."));
            }
            match selected {
                PaletteSelection::Color(_) => {
                    app.run("layer.layerStyle.colorOverlay", json!({ "color": hex, "opacity": 100, "add": true }))?;
                    Ok(format!("Applied Color Overlay ({hex}) as a Layer Effect."))
                }
                PaletteSelection::Gradient(gi) => {
                    let g = app.ui.color_palette.gradients[gi];
                    apply_gradient_overlay(app, g)?;
                    Ok(format!("Applied Gradient Overlay {} ({} → {}).", gi + 1, format_hex_rgb(g[0]), format_hex_rgb(g[2])))
                }
            }
        })(),
        ApplyTarget::RectangleTool => (|| {
            app.run("tools.setColors", json!({ "foreground": rgba }))?;
            app.ui.tool = crate::state::Tool::Rectangle;
            Ok(format!("Rectangle Tool ready with {hex} fill."))
        })(),
        ApplyTarget::Text => (|| {
            app.run("tools.setColors", json!({ "foreground": rgba }))?;
            let on_type_layer = app
                .session
                .active()
                .and_then(|st| st.active_layer().and_then(|id| st.doc.layer(id)).map(|l| matches!(l.content, nephpic_doc::LayerContent::Text(_))))
                .unwrap_or(false);
            if on_type_layer {
                app.run("type.setStyle", json!({ "color": hex }))?;
                Ok(format!("Applied {hex} to the selected text."))
            } else {
                app.ui.tool = crate::state::Tool::Type;
                Ok(format!("Type Tool ready with {hex}. Select a text layer to recolour existing text."))
            }
        })(),
    };

    match result {
        Ok(msg) => {
            app.ui.color_palette.status = msg;
        }
        Err(e) => {
            app.ui.color_palette.status = format!("Couldn't apply {hex}: {e}");
            app.ui.status = app.ui.color_palette.status.clone();
            app.ui.status_error = true;
        }
    }
}

fn apply_gradient_overlay(app: &mut NephpicApp, stops: [[u8; 3]; 3]) -> Result<(), String> {
    let c0 = format_hex_rgb(stops[0]);
    let c1 = format_hex_rgb(stops[1]);
    let c2 = format_hex_rgb(stops[2]);
    app.run(
        "layer.layerStyle.gradientOverlay",
        json!({
            "angle": 135.0,
            "opacity": 100,
            "add": true,
            "stops": [[0.0, c0], [0.5, c1], [1.0, c2]]
        }),
    )
    .map(|_| ())
}

fn paint_horizontal_gradient(painter: &egui::Painter, rect: Rect, stops: [[u8; 3]; 3]) {
    let steps = 24usize;
    let step_w = rect.width() / steps as f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let rgb = if t < 0.5 {
            lerp_rgb(stops[0], stops[1], t * 2.0)
        } else {
            lerp_rgb(stops[1], stops[2], (t - 0.5) * 2.0)
        };
        let x0 = rect.left() + i as f32 * step_w;
        let seg = Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new((x0 + step_w + 0.6).min(rect.right()), rect.bottom()));
        let rounding = if i == 0 {
            CornerRadius { nw: 9, sw: 9, ne: 0, se: 0 }
        } else if i == steps - 1 {
            CornerRadius { nw: 0, sw: 0, ne: 9, se: 9 }
        } else {
            CornerRadius::ZERO
        };
        painter.rect_filled(seg, rounding, Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
    }
}

fn lerp_rgb(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let mix = |x: u8, y: u8| ((x as f32) + ((y as f32) - (x as f32)) * t).round().clamp(0.0, 255.0) as u8;
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}

/// Generate 5 harmonious sRGB colors from a base color and harmony rule.
pub fn generate_five_colors(base: [u8; 3], mode: HarmonyMode) -> [[u8; 3]; 5] {
    let (h, s, l) = rgb_to_hsl(base);
    let specs: [(f32, f32, f32); 5] = match mode {
        HarmonyMode::Balanced => [
            (h, s, l),
            ((h + 28.0) % 360.0, (s * 0.92).clamp(0.18, 0.95), (l + 0.14).clamp(0.22, 0.86)),
            ((h + 180.0) % 360.0, (s * 0.78).clamp(0.16, 0.88), (l * 0.85).clamp(0.18, 0.76)),
            ((h + 205.0) % 360.0, (s * 0.35).clamp(0.08, 0.45), 0.16),
            ((h + 15.0) % 360.0, (s * 0.25).clamp(0.06, 0.35), 0.94),
        ],
        HarmonyMode::Analogous => [
            ((h + 330.0) % 360.0, s, (l - 0.08).clamp(0.15, 0.85)),
            ((h + 345.0) % 360.0, s, l),
            (h, s, l),
            ((h + 18.0) % 360.0, s, (l + 0.06).clamp(0.18, 0.88)),
            ((h + 36.0) % 360.0, (s * 0.85).clamp(0.15, 0.95), (l + 0.14).clamp(0.22, 0.90)),
        ],
        HarmonyMode::Complementary => [
            (h, s, (l - 0.14).clamp(0.12, 0.82)),
            (h, s, l),
            (h, (s * 0.75).clamp(0.15, 0.9), (l + 0.20).clamp(0.25, 0.92)),
            ((h + 180.0) % 360.0, s, l),
            ((h + 180.0) % 360.0, (s * 0.85).clamp(0.15, 0.9), (l - 0.14).clamp(0.14, 0.80)),
        ],
        HarmonyMode::SplitComplementary => [
            (h, s, l),
            (h, (s * 0.65).clamp(0.12, 0.85), (l + 0.18).clamp(0.24, 0.90)),
            ((h + 150.0) % 360.0, s, l),
            ((h + 210.0) % 360.0, s, l),
            ((h + 180.0) % 360.0, (s * 0.30).clamp(0.08, 0.42), 0.15),
        ],
        HarmonyMode::Triadic => [
            (h, s, l),
            ((h + 120.0) % 360.0, s, l),
            ((h + 240.0) % 360.0, s, l),
            ((h + 120.0) % 360.0, (s * 0.65).clamp(0.12, 0.85), (l + 0.18).clamp(0.25, 0.90)),
            ((h + 240.0) % 360.0, (s * 0.55).clamp(0.10, 0.75), (l - 0.16).clamp(0.14, 0.75)),
        ],
        HarmonyMode::Monochromatic => [
            (h, (s * 0.85).clamp(0.10, 0.95), 0.16),
            (h, s, 0.34),
            (h, s, l.clamp(0.32, 0.68)),
            (h, (s * 0.80).clamp(0.10, 0.92), 0.74),
            (h, (s * 0.45).clamp(0.06, 0.65), 0.92),
        ],
    };
    [
        hsl_to_rgb(specs[0].0, specs[0].1, specs[0].2),
        hsl_to_rgb(specs[1].0, specs[1].1, specs[1].2),
        hsl_to_rgb(specs[2].0, specs[2].1, specs[2].2),
        hsl_to_rgb(specs[3].0, specs[3].1, specs[3].2),
        hsl_to_rgb(specs[4].0, specs[4].1, specs[4].2),
    ]
}

/// Generate 5 smooth 3-stop gradients from the 5 palette colors.
pub fn generate_five_gradients(c: &[[u8; 3]; 5]) -> [[[u8; 3]; 3]; 5] {
    [
        [c[0], lerp_rgb(c[0], c[1], 0.5), c[1]],
        [c[0], lerp_rgb(c[0], c[2], 0.5), c[2]],
        [c[1], c[2], c[3]],
        [c[3], lerp_rgb(c[3], c[0], 0.55), c[0]],
        [c[4], c[1], c[0]],
    ]
}

fn rgb_to_hsl(rgb: [u8; 3]) -> (f32, f32, f32) {
    let r = rgb[0] as f32 / 255.0;
    let g = rgb[1] as f32 / 255.0;
    let b = rgb[2] as f32 / 255.0;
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

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [u8; 3] {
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
    [
        ((r1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((g1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
        ((b1 + m) * 255.0).round().clamp(0.0, 255.0) as u8,
    ]
}
