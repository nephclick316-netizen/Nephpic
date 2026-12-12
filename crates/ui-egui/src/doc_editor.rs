//! Document & PDF Editor (`Type > Edit PDF…`).
//!
//! Works on PDFs, scanned documents, screenshots, and images of all kinds:
//! 1. **OCR & Text Editor**: converts raster/scanned document text into live editable Nephpic text layers
//!    via macOS Vision OCR + Content-Aware Fill, enhances scans, and lets you inspect & edit every text layer inline.
//! 2. **Table Creator & Editor**: build structured tables (rows, cols, header fill, zebra striping, borders,
//!    cell text, CSV/TSV paste) and place them on canvas as editable vector shapes + text layers.
//! 3. **Font Check & AI Font Matcher**: checks every font in the document against installed system fonts;
//!    for missing fonts, asks Nephclick AI (OpenRouter or installed local CLI agent) to recommend exact / closest
//!    free downloadable lookalike fonts (with direct Google Fonts search/download links) and one-click substitution.

use std::collections::{BTreeMap, HashSet};
use std::sync::{Arc, Mutex, mpsc};

use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};
use nephpic_doc::LayerContent;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::NephpicApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocEditorTab {
    OcrAndText,
    TableBuilder,
    FontCheck,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EditableTextEntry {
    pub layer_id: u64,
    pub layer_name: String,
    pub text: String,
    pub font_family: String,
    pub size_pt: f32,
    pub color_rgb: [u8; 3],
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentFontStatus {
    pub family: String,
    pub installed: bool,
    pub layer_count: usize,
    pub replacement: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiFontSuggestion {
    pub font_name: String,
    pub match_reason: String,
    #[serde(default)]
    pub download_url: String,
    #[serde(default)]
    pub free: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DocEditorState {
    pub open: bool,
    pub tab: DocEditorTab,
    // OCR & Text Inspector
    pub text_entries: Vec<EditableTextEntry>,
    pub selected_entry: Option<usize>,
    // Table Builder
    pub table_rows: usize,
    pub table_cols: usize,
    pub table_cells: Vec<Vec<String>>,
    pub table_col_width: f64,
    pub table_row_height: f64,
    pub table_font: String,
    pub table_font_size: f64,
    pub table_header_row: bool,
    pub table_zebra: bool,
    pub table_header_bg: [u8; 3],
    pub table_header_fg: [u8; 3],
    pub table_body_bg: [u8; 3],
    pub table_zebra_bg: [u8; 3],
    pub table_body_fg: [u8; 3],
    pub table_border_color: [u8; 3],
    pub table_border_width: f64,
    // Font Check & AI Font Matcher
    pub installed_fonts: Vec<String>,
    pub doc_fonts: Vec<DocumentFontStatus>,
    pub ai_busy: bool,
    pub ai_target_font: String,
    pub ai_raw_answer: String,
    pub ai_model_used: String,
    pub ai_suggestions: Vec<AiFontSuggestion>,
    // Status
    pub status: String,
    pub status_error: bool,
}

impl Default for DocEditorState {
    fn default() -> Self {
        let mut s = Self {
            open: false,
            tab: DocEditorTab::OcrAndText,
            text_entries: Vec::new(),
            selected_entry: None,
            table_rows: 4,
            table_cols: 3,
            table_cells: Vec::new(),
            table_col_width: 170.0,
            table_row_height: 38.0,
            table_font: "Helvetica".to_string(),
            table_font_size: 13.0,
            table_header_row: true,
            table_zebra: true,
            table_header_bg: [36, 48, 72],
            table_header_fg: [255, 255, 255],
            table_body_bg: [255, 255, 255],
            table_zebra_bg: [244, 246, 250],
            table_body_fg: [24, 28, 36],
            table_border_color: [204, 210, 222],
            table_border_width: 1.0,
            installed_fonts: Vec::new(),
            doc_fonts: Vec::new(),
            ai_busy: false,
            ai_target_font: String::new(),
            ai_raw_answer: String::new(),
            ai_model_used: String::new(),
            ai_suggestions: Vec::new(),
            status: String::new(),
            status_error: false,
        };
        s.resize_table_grid();
        s.table_cells[0] = vec!["Item".into(), "Description".into(), "Amount".into()];
        s.table_cells[1] = vec!["Row 1".into(), "Sample entry".into(), "$120.00".into()];
        s.table_cells[2] = vec!["Row 2".into(), "Sample entry".into(), "$85.00".into()];
        s.table_cells[3] = vec!["Total".into(), "".into(), "$205.00".into()];
        s
    }
}

impl DocEditorState {
    pub fn open_and_scan(&mut self, app: &NephpicApp) {
        self.open = true;
        self.status.clear();
        self.status_error = false;
        self.refresh_from_document(app);
    }

    pub fn resize_table_grid(&mut self) {
        self.table_rows = self.table_rows.clamp(1, 20);
        self.table_cols = self.table_cols.clamp(1, 12);
        self.table_cells.resize_with(self.table_rows, || vec![String::new(); self.table_cols]);
        for row in &mut self.table_cells {
            row.resize_with(self.table_cols, String::new);
        }
    }

    pub fn refresh_from_document(&mut self, app: &NephpicApp) {
        self.text_entries.clear();
        if self.installed_fonts.is_empty() {
            let mut db = nephpic_text::fonts::FontDb::with_system_fonts();
            let mut fams = db.families();
            fams.sort();
            fams.dedup();
            self.installed_fonts = fams;
        }
        let installed_lower: HashSet<String> = self.installed_fonts.iter().map(|f| f.to_lowercase()).collect();

        let mut font_counts: BTreeMap<String, usize> = BTreeMap::new();
        if let Some(st) = app.session.active() {
            collect_text_layers(&st.doc.layers, &mut self.text_entries, &mut font_counts);
        }

        let default_fallback = self
            .installed_fonts
            .iter()
            .find(|f| f.eq_ignore_ascii_case("Helvetica") || f.eq_ignore_ascii_case("Inter") || f.eq_ignore_ascii_case("Arial"))
            .or_else(|| self.installed_fonts.first())
            .cloned()
            .unwrap_or_else(|| "Helvetica".to_string());

        self.doc_fonts = font_counts
            .into_iter()
            .map(|(family, layer_count)| {
                let installed = installed_lower.contains(&family.to_lowercase());
                DocumentFontStatus {
                    installed,
                    replacement: if installed { family.clone() } else { default_fallback.clone() },
                    family,
                    layer_count,
                }
            })
            .collect();
    }
}

fn collect_text_layers(layers: &[nephpic_doc::Layer], out: &mut Vec<EditableTextEntry>, font_counts: &mut BTreeMap<String, usize>) {
    for layer in layers {
        match &layer.content {
            LayerContent::Text(tl) => {
                let rgb = tl.color.to_rgb();
                let fam = if tl.font_family.trim().is_empty() { "Helvetica".to_string() } else { tl.font_family.clone() };
                *font_counts.entry(fam.clone()).or_insert(0) += 1;
                out.push(EditableTextEntry {
                    layer_id: layer.id.0,
                    layer_name: layer.name.clone(),
                    text: tl.text.clone(),
                    font_family: fam,
                    size_pt: tl.size_pt,
                    color_rgb: [
                        (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                        (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                    ],
                });
            }
            LayerContent::Group(g) => {
                collect_text_layers(&g.children, out, font_counts);
            }
            _ => {}
        }
    }
}

type FontAiReply = Result<(String, String), String>;

#[derive(Clone)]
struct FontAiSlot(Arc<Mutex<Option<mpsc::Receiver<FontAiReply>>>>);

fn font_ai_slot_id() -> egui::Id {
    egui::Id::unique("nephpic_doc_editor_font_ai_slot")
}

fn start_ai_font_match(ctx: &egui::Context, state: &mut DocEditorState, missing_font: &str, canvas_png: Option<Vec<u8>>) {
    let sample_installed: Vec<String> = state.installed_fonts.iter().take(40).cloned().collect();
    let prompt = format!(
        "The document uses a font named \"{missing_font}\" which is not installed on this computer.\n\
         Suggest the closest exact or free downloadable font alternatives (e.g. from Google Fonts or Fontshare), \
         plus the closest match from these installed system fonts: {}.\n\
         Respond ONLY with a JSON array of 3 to 5 objects like:\n\
         [{{\"font_name\": \"Inter\", \"match_reason\": \"Same grotesque proportions and x-height\", \"download_url\": \"https://fonts.google.com/specimen/Inter\", \"free\": true}}]",
        sample_installed.join(", ")
    );
    let (tx, rx) = mpsc::channel();
    let ctx_wake = ctx.clone();
    std::thread::spawn(move || {
        let res = crate::nephclick_ai::ask_ai_simple_blocking(&prompt, canvas_png.as_deref());
        let _ = tx.send(res);
        ctx_wake.request_repaint();
    });
    ctx.data_mut(|d| d.insert_temp(font_ai_slot_id(), FontAiSlot(Arc::new(Mutex::new(Some(rx))))));
    state.ai_busy = true;
    state.ai_target_font = missing_font.to_string();
    state.ai_suggestions.clear();
    state.ai_raw_answer.clear();
    state.status_error = false;
    state.status = format!("Asking AI for fonts similar to \"{missing_font}\"…");
}

fn poll_ai_font_match(ctx: &egui::Context, state: &mut DocEditorState) {
    if !state.ai_busy {
        return;
    }
    let Some(slot) = ctx.data(|d| d.get_temp::<FontAiSlot>(font_ai_slot_id())) else {
        state.ai_busy = false;
        return;
    };
    let Ok(mut guard) = slot.0.lock() else { return };
    if let Some(rx) = guard.as_ref() {
        match rx.try_recv() {
            Ok(Ok((answer, model))) => {
                state.ai_busy = false;
                state.ai_model_used = model;
                state.ai_raw_answer = answer.clone();
                state.ai_suggestions = parse_font_suggestions(&answer);
                state.status_error = false;
                state.status = format!("AI found {} similar font(s) using {}.", state.ai_suggestions.len(), state.ai_model_used);
                *guard = None;
            }
            Ok(Err(e)) => {
                state.ai_busy = false;
                state.status_error = true;
                state.status = e;
                *guard = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.ai_busy = false;
                *guard = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

fn parse_font_suggestions(raw: &str) -> Vec<AiFontSuggestion> {
    if let (Some(a), Some(b)) = (raw.find('['), raw.rfind(']'))
        && b > a
        && let Ok(mut list) = serde_json::from_str::<Vec<AiFontSuggestion>>(&raw[a..=b])
    {
        for item in &mut list {
            if item.download_url.trim().is_empty() {
                let q = item.font_name.replace(' ', "+");
                item.download_url = format!("https://fonts.google.com/?query={q}");
            }
        }
        return list;
    }
    Vec::new()
}

pub fn show_window(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.doc_editor.open {
        return;
    }
    poll_ai_font_match(ctx, &mut app.ui.doc_editor);
    let t = crate::theme::Tokens::get(ctx);
    let mut open = app.ui.doc_editor.open;

    let mut action_open_pdf = false;
    let mut action_run_ocr = false;
    let mut action_enhance_scan = false;
    let mut action_refresh = false;
    let mut action_apply_text: Option<EditableTextEntry> = None;
    let mut action_insert_table = false;
    let mut action_ai_match_font: Option<String> = None;
    let mut action_replace_font: Option<(String, String)> = None;

    egui::Window::new("Document & PDF Editor")
        .id(egui::Id::unique("nephpic_doc_editor_window"))
        .open(&mut open)
        .resizable(true)
        .default_size(Vec2::new(660.0, 560.0))
        .min_size(Vec2::new(540.0, 440.0))
        .frame(
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            let st = &mut app.ui.doc_editor;

            // Tabs
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (DocEditorTab::OcrAndText, "PDF / OCR Text Editor"),
                    (DocEditorTab::TableBuilder, "Table Creator"),
                    (DocEditorTab::FontCheck, "Font Check & AI Finder"),
                ] {
                    let active = st.tab == tab;
                    let btn = egui::Button::new(RichText::new(label).size(12.0).strong().color(if active { t.primary_text } else { t.text }))
                        .fill(if active { t.primary_bg } else { t.field })
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(0.0, 28.0));
                    if ui.add(btn).clicked() {
                        st.tab = tab;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("↻ Rescan").clicked() {
                        action_refresh = true;
                    }
                });
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            match st.tab {
                DocEditorTab::OcrAndText => {
                    ui.label(
                        RichText::new("Edit native PDFs, scanned pages, or screenshots. macOS Vision OCR detects every text block, cleanly removes the original raster lettering, and turns it into live editable text layers.")
                            .size(12.0)
                            .color(t.text_dim),
                    );
                    ui.add_space(8.0);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("Open PDF / Document…").clicked() {
                            action_open_pdf = true;
                        }
                        let ocr_btn = egui::Button::new(RichText::new("Convert Text via macOS OCR").size(12.0).strong().color(t.primary_text))
                            .fill(t.primary_bg)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(0.0, 28.0));
                        if ui.add(ocr_btn).clicked() {
                            action_run_ocr = true;
                        }
                        if ui.button("Enhance Scan (Auto Contrast)").clicked() {
                            action_enhance_scan = true;
                        }
                    });
                    ui.add_space(10.0);

                    ui.label(RichText::new(format!("Editable Text Layers ({})", st.text_entries.len())).size(12.0).strong().color(t.text));
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical().max_height(310.0).show(ui, |ui| {
                        if st.text_entries.is_empty() {
                            ui.label(
                                RichText::new("No editable text layers in this document yet. Click 'Convert Text via macOS OCR' to extract editable text from a scanned PDF or image.")
                                    .size(12.0)
                                    .color(t.text_dim),
                            );
                        }
                        for (idx, entry) in st.text_entries.iter_mut().enumerate() {
                            egui::Frame::NONE
                                .fill(t.field)
                                .stroke(Stroke::new(1.0, t.card_border))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(egui::Margin::same(8))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(format!("#{} · {}", idx + 1, entry.layer_name)).size(11.0).strong().color(t.text_dim));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.small_button("Apply Edit").clicked() {
                                                action_apply_text = Some(entry.clone());
                                            }
                                        });
                                    });
                                    ui.add_space(4.0);
                                    ui.add(egui::TextEdit::multiline(&mut entry.text).desired_rows(2).desired_width(f32::INFINITY));
                                    ui.horizontal(|ui| {
                                        ui.label("Font:");
                                        ui.add(egui::TextEdit::singleline(&mut entry.font_family).desired_width(150.0));
                                        ui.label("Size:");
                                        ui.add(egui::DragValue::new(&mut entry.size_pt).range(6.0..=300.0).speed(0.5));
                                        ui.label("Color:");
                                        ui.color_edit_button_srgb(&mut entry.color_rgb);
                                    });
                                });
                            ui.add_space(6.0);
                        }
                    });
                }
                DocEditorTab::TableBuilder => {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Rows:");
                        if ui.add(egui::DragValue::new(&mut st.table_rows).range(1..=20)).changed() {
                            st.resize_table_grid();
                        }
                        ui.label("Cols:");
                        if ui.add(egui::DragValue::new(&mut st.table_cols).range(1..=12)).changed() {
                            st.resize_table_grid();
                        }
                        ui.label("Col W:");
                        ui.add(egui::DragValue::new(&mut st.table_col_width).range(40.0..=600.0).speed(2.0));
                        ui.label("Row H:");
                        ui.add(egui::DragValue::new(&mut st.table_row_height).range(20.0..=200.0).speed(1.0));
                        if ui.button("Paste CSV / TSV from Clipboard").clicked() {
                            match crate::macos_native::read_clipboard_text() {
                                Ok(clip) if !clip.trim().is_empty() => {
                                    let delim = if clip.contains('\t') { '\t' } else { ',' };
                                    let parsed: Vec<Vec<String>> = clip
                                        .lines()
                                        .filter(|l| !l.trim().is_empty())
                                        .take(20)
                                        .map(|l| l.split(delim).take(12).map(|c| c.trim().trim_matches('"').to_string()).collect())
                                        .collect();
                                    if !parsed.is_empty() {
                                        st.table_rows = parsed.len();
                                        st.table_cols = parsed.iter().map(Vec::len).max().unwrap_or(1).max(1);
                                        st.table_cells = parsed;
                                        st.resize_table_grid();
                                        st.status = format!("Loaded {}×{} table from clipboard.", st.table_rows, st.table_cols);
                                        st.status_error = false;
                                    }
                                }
                                Ok(_) => {
                                    st.status = "Clipboard is empty.".to_string();
                                    st.status_error = true;
                                }
                                Err(e) => {
                                    st.status = e;
                                    st.status_error = true;
                                }
                            }
                        }
                    });
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.checkbox(&mut st.table_header_row, "Header row");
                        ui.checkbox(&mut st.table_zebra, "Alternating rows");
                        ui.label("Header:");
                        ui.color_edit_button_srgb(&mut st.table_header_bg);
                        ui.color_edit_button_srgb(&mut st.table_header_fg);
                        ui.label("Border:");
                        ui.color_edit_button_srgb(&mut st.table_border_color);
                        ui.label("Font:");
                        ui.add(egui::TextEdit::singleline(&mut st.table_font).desired_width(110.0));
                        ui.label("Size:");
                        ui.add(egui::DragValue::new(&mut st.table_font_size).range(6.0..=72.0).speed(0.5));
                    });
                    ui.add_space(8.0);

                    egui::ScrollArea::both().max_height(270.0).show(ui, |ui| {
                        egui::Grid::new("doc_editor_table_grid").spacing([4.0, 4.0]).show(ui, |ui| {
                            for r in 0..st.table_rows {
                                for c in 0..st.table_cols {
                                    let cell = &mut st.table_cells[r][c];
                                    ui.add(egui::TextEdit::singleline(cell).desired_width(120.0).hint_text(format!("R{}C{}", r + 1, c + 1)));
                                }
                                ui.end_row();
                            }
                        });
                    });
                    ui.add_space(10.0);
                    let insert_btn = egui::Button::new(RichText::new("Insert Editable Table onto Canvas").size(12.5).strong().color(t.primary_text))
                        .fill(t.primary_bg)
                        .corner_radius(CornerRadius::same(10))
                        .min_size(Vec2::new(240.0, 32.0));
                    if ui.add(insert_btn).clicked() {
                        action_insert_table = true;
                    }
                }
                DocEditorTab::FontCheck => {
                    ui.label(
                        RichText::new("Checks every font used in this document against your installed system fonts. Missing fonts can be matched with AI to find exact or free downloadable lookalikes and replaced in one click.")
                            .size(12.0)
                            .color(t.text_dim),
                    );
                    ui.add_space(8.0);

                    if st.doc_fonts.is_empty() {
                        ui.label(RichText::new("No text layers found in the active document.").size(12.0).color(t.text_dim));
                    } else {
                        egui::ScrollArea::vertical().max_height(180.0).show(ui, |ui| {
                            for f in &mut st.doc_fonts {
                                egui::Frame::NONE
                                    .fill(t.field)
                                    .stroke(Stroke::new(1.0, t.card_border))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(egui::Margin::same(8))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(&f.family).size(12.5).strong().color(t.text));
                                            let (badge, color) = if f.installed {
                                                ("Installed", Color32::from_rgb(34, 154, 78))
                                            } else {
                                                ("Missing", Color32::from_rgb(217, 119, 6))
                                            };
                                            ui.label(RichText::new(format!("· {badge} ({} layer(s))", f.layer_count)).size(11.5).color(color));
                                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                                if ui.add_enabled(!st.ai_busy, egui::Button::new("Find Similar with AI").small()).clicked() {
                                                    action_ai_match_font = Some(f.family.clone());
                                                }
                                            });
                                        });
                                        if !f.installed {
                                            ui.horizontal(|ui| {
                                                ui.label(RichText::new("Replace with:").size(11.5).color(t.text_dim));
                                                let resp = ui.button(format!("{} ▾", f.replacement));
                                                egui::Popup::from_toggle_button_response(&resp)
                                                    .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                                    .show(|ui| {
                                                        egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                                            for inst in st.installed_fonts.iter().take(120) {
                                                                if ui.selectable_value(&mut f.replacement, inst.clone(), inst).clicked() {
                                                                    ui.close();
                                                                }
                                                            }
                                                        });
                                                    });
                                                if ui.small_button("Replace All").clicked() {
                                                    action_replace_font = Some((f.family.clone(), f.replacement.clone()));
                                                }
                                            });
                                        }
                                    });
                                ui.add_space(5.0);
                            }
                        });
                    }

                    // AI Font Suggestions section
                    if st.ai_busy || !st.ai_suggestions.is_empty() || !st.ai_raw_answer.is_empty() {
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("AI Font Recommendations for \"{}\"", st.ai_target_font))
                                .size(12.0)
                                .strong()
                                .color(t.text),
                        );
                        if st.ai_busy {
                            ui.label(RichText::new("Analyzing font style and finding closest downloadable matches…").size(11.5).color(t.text_dim));
                        } else if !st.ai_suggestions.is_empty() {
                            egui::ScrollArea::vertical().max_height(155.0).show(ui, |ui| {
                                for s in &st.ai_suggestions {
                                    let is_inst = st.installed_fonts.iter().any(|f| f.eq_ignore_ascii_case(&s.font_name));
                                    ui.horizontal(|ui| {
                                        ui.label(RichText::new(&s.font_name).size(12.0).strong().color(t.text));
                                        if s.free {
                                            ui.label(RichText::new("Free").size(10.5).color(Color32::from_rgb(34, 154, 78)));
                                        }
                                        if is_inst {
                                            if ui.small_button("Apply Installed Font").clicked() {
                                                action_replace_font = Some((st.ai_target_font.clone(), s.font_name.clone()));
                                            }
                                        } else if !s.download_url.is_empty() && ui.small_button("Download Font ↗").clicked() {
                                            crate::macos_native::open_url_in_browser(&s.download_url);
                                        }
                                    });
                                    ui.label(RichText::new(&s.match_reason).size(11.0).color(t.text_dim));
                                    ui.add_space(4.0);
                                }
                            });
                        } else {
                            ui.label(RichText::new(&st.ai_raw_answer).size(11.5).color(t.text));
                        }
                    }
                }
            }

            if !st.status.is_empty() {
                ui.add_space(8.0);
                let color = if st.status_error { t.danger } else { t.text_dim };
                ui.label(RichText::new(&st.status).size(11.5).color(color));
            }
        });

    app.ui.doc_editor.open = open;

    if action_open_pdf {
        let req = craft::host::PickRequest::open("document")
            .filter("Documents & Images", &["pdf", "png", "jpg", "jpeg", "tiff", "tif", "webp", "psd"]);
        let _ = app.ask_file(req, |app, picked| {
            if let craft::host::Picked::Paths(paths) = picked
                && let Some(path) = paths.into_iter().next()
            {
                match app.run("file.open", json!({ "path": path.display().to_string() })) {
                    Ok(_) => {
                        let mut st = std::mem::take(&mut app.ui.doc_editor);
                        st.refresh_from_document(app);
                        st.status = format!("Opened {}", path.file_name().and_then(|s| s.to_str()).unwrap_or("document"));
                        st.status_error = false;
                        app.ui.doc_editor = st;
                    }
                    Err(e) => {
                        app.ui.doc_editor.status = e;
                        app.ui.doc_editor.status_error = true;
                    }
                }
            }
            Ok(serde_json::Value::Null)
        });
    }

    if action_run_ocr {
        match crate::ai_design::make_editable(app, false) {
            Ok(msg) => {
                let mut st = std::mem::take(&mut app.ui.doc_editor);
                st.refresh_from_document(app);
                st.status = msg;
                st.status_error = false;
                app.ui.doc_editor = st;
            }
            Err(e) => {
                app.ui.doc_editor.status = e;
                app.ui.doc_editor.status_error = true;
            }
        }
    }

    if action_enhance_scan {
        match app.run("image.autoContrast", json!({})) {
            Ok(_) => {
                app.ui.doc_editor.status = "Enhanced scan contrast.".to_string();
                app.ui.doc_editor.status_error = false;
            }
            Err(e) => {
                app.ui.doc_editor.status = e;
                app.ui.doc_editor.status_error = true;
            }
        }
    }

    if action_refresh {
        let mut st = std::mem::take(&mut app.ui.doc_editor);
        st.refresh_from_document(app);
        app.ui.doc_editor = st;
    }

    if let Some(entry) = action_apply_text {
        let hex = format!("#{:02x}{:02x}{:02x}", entry.color_rgb[0], entry.color_rgb[1], entry.color_rgb[2]);
        let r1 = app.run("type.setText", json!({ "layer": entry.layer_id, "text": entry.text }));
        let r2 = app.run(
            "type.setStyle",
            json!({ "layer": entry.layer_id, "font": entry.font_family, "size": entry.size_pt, "color": hex }),
        );
        match (r1, r2) {
            (Ok(_), Ok(_)) => {
                app.ui.doc_editor.status = format!("Updated text layer \"{}\".", entry.layer_name);
                app.ui.doc_editor.status_error = false;
            }
            (Err(e), _) | (_, Err(e)) => {
                app.ui.doc_editor.status = e;
                app.ui.doc_editor.status_error = true;
            }
        }
    }

    if action_insert_table {
        let st = app.ui.doc_editor.clone();
        match insert_table_layers(app, &st) {
            Ok(msg) => {
                let mut ed = std::mem::take(&mut app.ui.doc_editor);
                ed.refresh_from_document(app);
                ed.status = msg;
                ed.status_error = false;
                app.ui.doc_editor = ed;
            }
            Err(e) => {
                app.ui.doc_editor.status = e;
                app.ui.doc_editor.status_error = true;
            }
        }
    }

    if let Some(font_name) = action_ai_match_font {
        let png = crate::macos_native::active_doc_png_bytes(app, 1024).ok().map(|(b, _, _)| b);
        start_ai_font_match(ctx, &mut app.ui.doc_editor, &font_name, png);
    }

    if let Some((old_font, new_font)) = action_replace_font {
        let ids: Vec<u64> = app
            .ui
            .doc_editor
            .text_entries
            .iter()
            .filter(|e| e.font_family.eq_ignore_ascii_case(&old_font))
            .map(|e| e.layer_id)
            .collect();
        let mut updated = 0usize;
        for id in ids {
            if app.run("type.setStyle", json!({ "layer": id, "font": new_font })).is_ok() {
                updated += 1;
            }
        }
        let mut st = std::mem::take(&mut app.ui.doc_editor);
        st.refresh_from_document(app);
        st.status = format!("Replaced \"{old_font}\" with \"{new_font}\" on {updated} layer(s).");
        st.status_error = false;
        app.ui.doc_editor = st;
    }
}

fn rgb_hex(c: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])
}

/// Inserts an editable table (vector cell rectangles + aligned text layers) onto the active canvas.
fn insert_table_layers(app: &mut NephpicApp, st: &DocEditorState) -> Result<String, String> {
    if app.session.active().is_none() {
        let w = ((st.table_cols as f64 * st.table_col_width) + 120.0).max(800.0) as u32;
        let h = ((st.table_rows as f64 * st.table_row_height) + 120.0).max(600.0) as u32;
        app.run("file.new", json!({ "width": w, "height": h, "name": "Document" }))?;
    }
    let (doc_w, doc_h) = app.session.active().map(|s| (s.doc.size.width as f64, s.doc.size.height as f64)).unwrap_or((800.0, 600.0));
    let total_w = st.table_cols as f64 * st.table_col_width;
    let total_h = st.table_rows as f64 * st.table_row_height;
    let ox = ((doc_w - total_w) * 0.5).max(24.0);
    let oy = ((doc_h - total_h) * 0.5).max(24.0);
    let border_hex = rgb_hex(st.table_border_color);

    for r in 0..st.table_rows {
        let is_header = st.table_header_row && r == 0;
        let fill_rgb = if is_header {
            st.table_header_bg
        } else if st.table_zebra && r % 2 == 0 {
            st.table_zebra_bg
        } else {
            st.table_body_bg
        };
        let text_rgb = if is_header { st.table_header_fg } else { st.table_body_fg };
        let fill_hex = rgb_hex(fill_rgb);
        let text_hex = rgb_hex(text_rgb);

        for c in 0..st.table_cols {
            let cx = ox + c as f64 * st.table_col_width;
            let cy = oy + r as f64 * st.table_row_height;
            app.run(
                "shape.create",
                json!({
                    "kind": "rect",
                    "rect": [cx, cy, st.table_col_width, st.table_row_height],
                    "fill": fill_hex,
                    "stroke": { "color": border_hex, "width": st.table_border_width },
                    "name": format!("Table Cell R{}C{}", r + 1, c + 1)
                }),
            )?;
            let cell_text = st.table_cells.get(r).and_then(|row| row.get(c)).map(String::as_str).unwrap_or("").trim();
            if !cell_text.is_empty() {
                let tx = cx + 10.0;
                let ty = cy + (st.table_row_height * 0.5) + (st.table_font_size * 0.35);
                app.run(
                    "type.create",
                    json!({
                        "text": cell_text,
                        "x": tx,
                        "y": ty,
                        "font": st.table_font,
                        "size": st.table_font_size,
                        "color": text_hex,
                        "name": format!("Cell Text R{}C{}", r + 1, c + 1)
                    }),
                )?;
            }
        }
    }

    Ok(format!("Inserted editable {}×{} table onto canvas.", st.table_rows, st.table_cols))
}
