//! `File > Automate > Multi-Page PDF…` dialog.
//!
//! Exports either:
//! - the active document's layers / layer groups as separate PDF pages (optionally keeping a shared background), OR
//! - all open document tabs as separate PDF pages.
//!
//! Includes page reordering, lossless / visually-lossless compression, PDF metadata editing, page sizing,
//! page numbering, headers/footers, and optional diagonal watermarks.

use egui::{CornerRadius, RichText, Stroke, Vec2};
use nephpic_doc::Document;
use nephpic_io::pdf::multipage::{
    MultiPageInput, MultiPagePdfOptions, PageNumberFormat, PageNumberPosition, PdfCompression, PdfPaperSize, export_multipage,
};

use crate::NephpicApp;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MultiPageSourceMode {
    LayersOfActiveDoc,
    OpenDocumentTabs,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageItem {
    pub id: u64,
    pub label: String,
    pub included: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DialogTab {
    PagesAndCompression,
    NumberingAndWatermark,
    Metadata,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MultiPagePdfState {
    pub open: bool,
    pub source_mode: MultiPageSourceMode,
    pub items: Vec<PageItem>,
    pub include_background_on_every_page: bool,
    pub options: MultiPagePdfOptions,
    pub custom_w_pt: f64,
    pub custom_h_pt: f64,
    tab: DialogTab,
    pub status: String,
    pub status_error: bool,
}

impl Default for MultiPagePdfState {
    fn default() -> Self {
        Self {
            open: false,
            source_mode: MultiPageSourceMode::LayersOfActiveDoc,
            items: Vec::new(),
            include_background_on_every_page: false,
            options: MultiPagePdfOptions::default(),
            custom_w_pt: 595.28,
            custom_h_pt: 841.89,
            tab: DialogTab::PagesAndCompression,
            status: String::new(),
            status_error: false,
        }
    }
}

impl MultiPagePdfState {
    /// Opens the dialog and refreshes the page list from the current session.
    pub fn open_from_session(&mut self, app: &NephpicApp) {
        self.open = true;
        self.status.clear();
        self.status_error = false;
        if app.session.documents().len() > 1 && app.session.active().is_some_and(|s| s.doc.layers.len() <= 1) {
            self.source_mode = MultiPageSourceMode::OpenDocumentTabs;
        }
        if self.options.metadata.title.is_empty()
            && let Some(st) = app.session.active()
        {
            self.options.metadata.title = st.doc.name.clone();
        }
        self.refresh_items(app);
    }

    pub fn refresh_items(&mut self, app: &NephpicApp) {
        self.items.clear();
        match self.source_mode {
            MultiPageSourceMode::LayersOfActiveDoc => {
                if let Some(st) = app.session.active() {
                    // Top-to-bottom visual order (reverse of bottom-to-top layers Vec) so page 1 is the top layer.
                    for layer in st.doc.layers.iter().rev() {
                        self.items.push(PageItem {
                            id: layer.id.0,
                            label: layer.name.clone(),
                            included: layer.visible,
                        });
                    }
                }
            }
            MultiPageSourceMode::OpenDocumentTabs => {
                for doc_st in app.session.documents() {
                    self.items.push(PageItem {
                        id: doc_st.doc.id.0,
                        label: doc_st.doc.name.clone(),
                        included: true,
                    });
                }
            }
        }
    }
}

pub fn show_window(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.multipage_pdf.open {
        return;
    }
    let t = crate::theme::Tokens::get(ctx);
    let mut open = app.ui.multipage_pdf.open;
    let mut mode_changed = false;
    let mut do_export = false;
    let mut refresh_clicked = false;

    egui::Window::new("Multi-Page PDF Export (Automate)")
        .id(egui::Id::unique("nephpic_multipage_pdf_window"))
        .open(&mut open)
        .resizable(true)
        .default_size(Vec2::new(600.0, 560.0))
        .min_size(Vec2::new(500.0, 440.0))
        .frame(
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            let st = &mut app.ui.multipage_pdf;

            // Tabs
            ui.horizontal(|ui| {
                for (tab, label) in [
                    (DialogTab::PagesAndCompression, "Pages & Compression"),
                    (DialogTab::NumberingAndWatermark, "Numbering & Watermark"),
                    (DialogTab::Metadata, "PDF Metadata"),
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
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);

            match st.tab {
                DialogTab::PagesAndCompression => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Page Source:").size(12.0).strong().color(t.text));
                        if ui.radio_value(&mut st.source_mode, MultiPageSourceMode::LayersOfActiveDoc, "Layers as Pages").changed() {
                            mode_changed = true;
                        }
                        if ui.radio_value(&mut st.source_mode, MultiPageSourceMode::OpenDocumentTabs, "Open Document Tabs as Pages").changed() {
                            mode_changed = true;
                        }
                        if ui.button("↻ Refresh").clicked() {
                            refresh_clicked = true;
                        }
                    });
                    if st.source_mode == MultiPageSourceMode::LayersOfActiveDoc {
                        ui.checkbox(&mut st.include_background_on_every_page, "Keep bottom-most layer as shared background on every page");
                    }
                    ui.add_space(6.0);

                    // Page list with checkboxes and Up/Down reorder
                    egui::Frame::NONE
                        .fill(t.field)
                        .stroke(Stroke::new(1.0, t.card_border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::same(8))
                        .show(ui, |ui| {
                            let included_count = st.items.iter().filter(|i| i.included).count();
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(format!("Pages ({included_count} / {} selected)", st.items.len())).size(11.5).strong().color(t.text));
                                if ui.small_button("All").clicked() {
                                    for item in &mut st.items {
                                        item.included = true;
                                    }
                                }
                                if ui.small_button("None").clicked() {
                                    for item in &mut st.items {
                                        item.included = false;
                                    }
                                }
                            });
                            ui.add_space(4.0);
                            let mut swap_pair: Option<(usize, usize)> = None;
                            egui::ScrollArea::vertical().max_height(155.0).show(ui, |ui| {
                                if st.items.is_empty() {
                                    ui.label(RichText::new("No layers or open documents found.").size(11.5).color(t.text_dim));
                                }
                                let len = st.items.len();
                                for (idx, item) in st.items.iter_mut().enumerate() {
                                    ui.horizontal(|ui| {
                                        ui.checkbox(&mut item.included, "");
                                        ui.label(RichText::new(format!("{}. {}", idx + 1, item.label)).size(12.0).color(t.text));
                                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                            if ui.add_enabled(idx + 1 < len, egui::Button::new("↓").small()).clicked() {
                                                swap_pair = Some((idx, idx + 1));
                                            }
                                            if ui.add_enabled(idx > 0, egui::Button::new("↑").small()).clicked() {
                                                swap_pair = Some((idx - 1, idx));
                                            }
                                        });
                                    });
                                }
                            });
                            if let Some((a, b)) = swap_pair {
                                st.items.swap(a, b);
                            }
                        });

                    ui.add_space(10.0);
                    ui.label(RichText::new("Compression & File Size Optimization").size(12.0).strong().color(t.text));
                    ui.radio_value(
                        &mut st.options.compression,
                        PdfCompression::LosslessFlate,
                        "Lossless Flate (Zero quality loss, full resolution + crisp vector text)",
                    );
                    ui.radio_value(
                        &mut st.options.compression,
                        PdfCompression::VisuallyLossless300Dpi,
                        "Visually Lossless Print (300 DPI raster cap, crisp vector text, smaller file)",
                    );
                    ui.radio_value(
                        &mut st.options.compression,
                        PdfCompression::Compact150Dpi,
                        "Compact Web / Email (150 DPI raster cap, crisp vector text, smallest file)",
                    );
                    ui.checkbox(&mut st.options.embed_icc, "Embed ICC Color Profile (unchecked saves file size)");

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Paper Size:").size(12.0).strong().color(t.text));
                        let paper_label = match st.options.paper {
                            PdfPaperSize::MatchDocument => "Match Layer / Document",
                            PdfPaperSize::A4Portrait => "A4 Portrait",
                            PdfPaperSize::A4Landscape => "A4 Landscape",
                            PdfPaperSize::LetterPortrait => "US Letter Portrait",
                            PdfPaperSize::LetterLandscape => "US Letter Landscape",
                            PdfPaperSize::LegalPortrait => "US Legal Portrait",
                            PdfPaperSize::CustomPt(_, _) => "Custom (pt)",
                        };
                        let paper_resp = ui.button(format!("{paper_label} ▾"));
                        egui::Popup::from_toggle_button_response(&paper_resp)
                            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                for (val, lbl) in [
                                    (PdfPaperSize::MatchDocument, "Match Layer / Document"),
                                    (PdfPaperSize::A4Portrait, "A4 Portrait (210×297 mm)"),
                                    (PdfPaperSize::A4Landscape, "A4 Landscape (297×210 mm)"),
                                    (PdfPaperSize::LetterPortrait, "US Letter Portrait"),
                                    (PdfPaperSize::LetterLandscape, "US Letter Landscape"),
                                    (PdfPaperSize::LegalPortrait, "US Legal Portrait"),
                                ] {
                                    if ui.selectable_value(&mut st.options.paper, val, lbl).clicked() {
                                        ui.close();
                                    }
                                }
                                if ui.selectable_label(matches!(st.options.paper, PdfPaperSize::CustomPt(_, _)), "Custom (pt)").clicked() {
                                    st.options.paper = PdfPaperSize::CustomPt(st.custom_w_pt, st.custom_h_pt);
                                    ui.close();
                                }
                            });
                        ui.label("Margin (pt):");
                        ui.add(egui::DragValue::new(&mut st.options.margin_pt).range(0.0..=144.0).speed(1.0));
                    });
                    if matches!(st.options.paper, PdfPaperSize::CustomPt(_, _)) {
                        ui.horizontal(|ui| {
                            ui.label("Width (pt):");
                            ui.add(egui::DragValue::new(&mut st.custom_w_pt).range(72.0..=5000.0));
                            ui.label("Height (pt):");
                            ui.add(egui::DragValue::new(&mut st.custom_h_pt).range(72.0..=5000.0));
                            st.options.paper = PdfPaperSize::CustomPt(st.custom_w_pt, st.custom_h_pt);
                        });
                    }
                }
                DialogTab::NumberingAndWatermark => {
                    ui.label(RichText::new("Page Numbering").size(12.5).strong().color(t.text));
                    ui.checkbox(&mut st.options.page_numbers.enabled, "Add page numbers to exported PDF");
                    ui.add_enabled_ui(st.options.page_numbers.enabled, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Format:");
                            let fmt_label = match st.options.page_numbers.format {
                                PageNumberFormat::NumberOnly => "1, 2, 3",
                                PageNumberFormat::PageN => "Page 1",
                                PageNumberFormat::NOfTotal => "1 / 12",
                                PageNumberFormat::PageNOfTotal => "Page 1 of 12",
                                PageNumberFormat::Roman => "i, ii, iii",
                            };
                            let fmt_resp = ui.button(format!("{fmt_label} ▾"));
                            egui::Popup::from_toggle_button_response(&fmt_resp)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                    for (val, lbl) in [
                                        (PageNumberFormat::NumberOnly, "1, 2, 3"),
                                        (PageNumberFormat::PageN, "Page 1"),
                                        (PageNumberFormat::NOfTotal, "1 / 12"),
                                        (PageNumberFormat::PageNOfTotal, "Page 1 of 12"),
                                        (PageNumberFormat::Roman, "i, ii, iii (Roman)"),
                                    ] {
                                        if ui.selectable_value(&mut st.options.page_numbers.format, val, lbl).clicked() {
                                            ui.close();
                                        }
                                    }
                                });
                            ui.label("Position:");
                            let pos_label = match st.options.page_numbers.position {
                                PageNumberPosition::BottomCenter => "Bottom Center",
                                PageNumberPosition::BottomRight => "Bottom Right",
                                PageNumberPosition::BottomLeft => "Bottom Left",
                                PageNumberPosition::TopCenter => "Top Center",
                                PageNumberPosition::TopRight => "Top Right",
                                PageNumberPosition::TopLeft => "Top Left",
                            };
                            let pos_resp = ui.button(format!("{pos_label} ▾"));
                            egui::Popup::from_toggle_button_response(&pos_resp)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                    for (val, lbl) in [
                                        (PageNumberPosition::BottomCenter, "Bottom Center"),
                                        (PageNumberPosition::BottomRight, "Bottom Right"),
                                        (PageNumberPosition::BottomLeft, "Bottom Left"),
                                        (PageNumberPosition::TopCenter, "Top Center"),
                                        (PageNumberPosition::TopRight, "Top Right"),
                                        (PageNumberPosition::TopLeft, "Top Left"),
                                    ] {
                                        if ui.selectable_value(&mut st.options.page_numbers.position, val, lbl).clicked() {
                                            ui.close();
                                        }
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Start at:");
                            ui.add(egui::DragValue::new(&mut st.options.page_numbers.start_number).range(1..=9999));
                            ui.label("Size (pt):");
                            ui.add(egui::DragValue::new(&mut st.options.page_numbers.font_size_pt).range(6.0..=48.0).speed(0.5));
                            ui.label("Color:");
                            ui.color_edit_button_srgb(&mut st.options.page_numbers.color_rgb);
                            ui.checkbox(&mut st.options.page_numbers.skip_first_page, "Skip cover page (Page 1)");
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Header:");
                        ui.add(egui::TextEdit::singleline(&mut st.options.page_numbers.header_text).hint_text("Optional running header…").desired_width(210.0));
                        ui.label("Footer:");
                        ui.add(egui::TextEdit::singleline(&mut st.options.page_numbers.footer_text).hint_text("Optional running footer…").desired_width(210.0));
                    });

                    ui.add_space(12.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(RichText::new("Diagonal Watermark").size(12.5).strong().color(t.text));
                    ui.checkbox(&mut st.options.watermark.enabled, "Stamp watermark across every page");
                    ui.add_enabled_ui(st.options.watermark.enabled, |ui| {
                        ui.horizontal(|ui| {
                            ui.label("Text:");
                            ui.text_edit_singleline(&mut st.options.watermark.text);
                            ui.label("Color:");
                            ui.color_edit_button_srgb(&mut st.options.watermark.color_rgb);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Opacity:");
                            ui.add(egui::Slider::new(&mut st.options.watermark.opacity, 0.03..=0.8));
                            ui.label("Size:");
                            ui.add(egui::DragValue::new(&mut st.options.watermark.font_size_pt).range(12.0..=160.0));
                            ui.label("Angle:");
                            ui.add(egui::DragValue::new(&mut st.options.watermark.angle_deg).range(-90.0..=90.0));
                        });
                    });
                }
                DialogTab::Metadata => {
                    ui.label(RichText::new("PDF Document Metadata (XMP)").size(12.5).strong().color(t.text));
                    ui.checkbox(&mut st.options.metadata.strip_metadata, "Strip all metadata (best for privacy & minimal file size)");
                    ui.add_space(6.0);
                    ui.add_enabled_ui(!st.options.metadata.strip_metadata, |ui| {
                        egui::Grid::new("mp_pdf_meta_grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                            ui.label("Title:");
                            ui.add(egui::TextEdit::singleline(&mut st.options.metadata.title).desired_width(380.0));
                            ui.end_row();
                            ui.label("Author:");
                            ui.add(egui::TextEdit::singleline(&mut st.options.metadata.author).desired_width(380.0));
                            ui.end_row();
                            ui.label("Subject:");
                            ui.add(egui::TextEdit::singleline(&mut st.options.metadata.subject).desired_width(380.0));
                            ui.end_row();
                            ui.label("Keywords:");
                            ui.add(egui::TextEdit::singleline(&mut st.options.metadata.keywords).hint_text("comma-separated keywords").desired_width(380.0));
                            ui.end_row();
                            ui.label("Creator:");
                            ui.add(egui::TextEdit::singleline(&mut st.options.metadata.creator).desired_width(380.0));
                            ui.end_row();
                            ui.label("Producer:");
                            ui.add(egui::TextEdit::singleline(&mut st.options.metadata.producer).desired_width(380.0));
                            ui.end_row();
                        });
                    });
                }
            }

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let any_selected = st.items.iter().any(|i| i.included);
                let export_btn = egui::Button::new(RichText::new("Export Multi-Page PDF…").size(13.0).strong().color(t.primary_text))
                    .fill(t.primary_bg)
                    .corner_radius(CornerRadius::same(10))
                    .min_size(Vec2::new(200.0, 34.0));
                if ui.add_enabled(any_selected, export_btn).clicked() {
                    do_export = true;
                }
                if !st.status.is_empty() {
                    let color = if st.status_error { t.danger } else { t.text_dim };
                    ui.label(RichText::new(&st.status).size(11.5).color(color));
                }
            });
        });

    app.ui.multipage_pdf.open = open;

    if mode_changed || refresh_clicked {
        let mut st = std::mem::take(&mut app.ui.multipage_pdf);
        st.refresh_items(app);
        app.ui.multipage_pdf = st;
    }

    if do_export {
        let default_name = {
            let title = app.ui.multipage_pdf.options.metadata.title.trim();
            if title.is_empty() {
                "document.pdf".to_string()
            } else if title.to_lowercase().ends_with(".pdf") {
                title.to_string()
            } else {
                format!("{title}.pdf")
            }
        };
        let req = craft::host::PickRequest::save("export")
            .file_name(default_name)
            .suggested_extension("pdf")
            .filter("PDF Document", &["pdf"]);
        let _ = app.ask_file(req, |app, picked| {
            if let craft::host::Picked::Paths(paths) = picked
                && let Some(path) = paths.into_iter().next()
            {
                match run_multipage_export(app, &path) {
                    Ok(msg) => {
                        app.ui.multipage_pdf.status = msg;
                        app.ui.multipage_pdf.status_error = false;
                    }
                    Err(e) => {
                        app.ui.multipage_pdf.status = e;
                        app.ui.multipage_pdf.status_error = true;
                    }
                }
            }
            Ok(serde_json::Value::Null)
        });
    }
}

fn run_multipage_export(app: &NephpicApp, path: &std::path::Path) -> Result<String, String> {
    let st = &app.ui.multipage_pdf;
    let mut opts = st.options.clone();
    if !opts.metadata.strip_metadata {
        opts.metadata.created_iso = Some(chrono::Utc::now().to_rfc3339());
    }

    let mut page_docs: Vec<(Document, Option<String>)> = Vec::new();
    match st.source_mode {
        MultiPageSourceMode::LayersOfActiveDoc => {
            let doc_st = app.session.active().ok_or("No active document to export.")?;
            let bg_layer = if st.include_background_on_every_page {
                doc_st.doc.layers.first().cloned()
            } else {
                None
            };
            for item in st.items.iter().filter(|i| i.included) {
                let Some(layer) = doc_st.doc.layers.iter().find(|l| l.id.0 == item.id) else { continue };
                let mut single = (*doc_st.doc).clone();
                single.layers.clear();
                if let Some(bg) = &bg_layer
                    && bg.id != layer.id
                {
                    let mut bg_copy = bg.clone();
                    bg_copy.visible = true;
                    single.layers.push(bg_copy);
                }
                let mut l_copy = layer.clone();
                l_copy.visible = true;
                single.layers.push(l_copy);
                page_docs.push((single, Some(item.label.clone())));
            }
        }
        MultiPageSourceMode::OpenDocumentTabs => {
            for item in st.items.iter().filter(|i| i.included) {
                if let Some(doc_st) = app.session.documents().iter().find(|d| d.doc.id.0 == item.id) {
                    page_docs.push(((*doc_st.doc).clone(), Some(item.label.clone())));
                }
            }
        }
    }

    if page_docs.is_empty() {
        return Err("No pages selected for export.".to_string());
    }
    let inputs: Vec<MultiPageInput<'_>> = page_docs.iter().map(|(d, lbl)| MultiPageInput { doc: d, page_label: lbl.clone() }).collect();
    let cancel = || false;
    let progress = |_: f32| {};
    let ctl = nephpic_raster::Interrupt::new(&cancel, &progress);
    let res = export_multipage(&inputs, &opts, &ctl).map_err(|e| format!("PDF export failed: {e}"))?;
    std::fs::write(path, &res.bytes).map_err(|e| format!("Could not write PDF: {e}"))?;
    let kb = (res.bytes.len() as f64) / 1024.0;
    let size_str = if kb >= 1024.0 { format!("{:.2} MB", kb / 1024.0) } else { format!("{kb:.1} KB") };
    Ok(format!("Exported {} page(s) ({size_str}) to {}", inputs.len(), path.file_name().and_then(|s| s.to_str()).unwrap_or("PDF")))
}
