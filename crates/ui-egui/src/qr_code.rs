//! QR Code Creator & Screen Scanner (`Type > QR Code…` and `Type > QR Code from Clipboard…`).
//!
//! - **Creator**: generates QR codes from the system clipboard or structured templates (URL/Text, Wi-Fi, Email,
//!   Phone, SMS, vCard) using macOS CoreImage (`CIQRCodeGenerator`), previews live with custom colours, transparent
//!   background, quiet zone, and module styles (Square / Rounded / Dots), inserts onto the canvas as crisp vector
//!   shapes via registered engine commands (`shape.create`), or exports a PNG.
//! - **Scanner**: scans the full screen, an interactively selected screen region, or the active Nephpic canvas
//!   using macOS Vision (`VNDetectBarcodesRequest`) and offers Copy, Open URL, Insert Text Layer, and Edit in Creator.

use std::sync::{Arc, Mutex, mpsc};

use egui::{Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Vec2};
use serde_json::json;

use crate::NephpicApp;
use crate::macos_native::{QrMatrix, ScannedBarcode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrTab {
    Create,
    Scan,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrTemplate {
    TextOrUrl,
    Wifi,
    Email,
    Phone,
    Sms,
    VCard,
}

impl QrTemplate {
    fn label(self) -> &'static str {
        match self {
            Self::TextOrUrl => "Text / URL",
            Self::Wifi => "Wi-Fi",
            Self::Email => "Email",
            Self::Phone => "Phone",
            Self::Sms => "SMS",
            Self::VCard => "vCard",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QrModuleStyle {
    Square,
    Rounded,
    Dots,
}

impl QrModuleStyle {
    fn label(self) -> &'static str {
        match self {
            Self::Square => "Square",
            Self::Rounded => "Rounded",
            Self::Dots => "Dots",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct QrCodeState {
    pub open: bool,
    pub tab: QrTab,
    pub template: QrTemplate,
    pub payload: String,
    // Template helper fields
    pub wifi_ssid: String,
    pub wifi_password: String,
    pub wifi_security: String,
    pub email_to: String,
    pub email_subject: String,
    pub phone_number: String,
    pub sms_body: String,
    pub vcard_name: String,
    pub vcard_phone: String,
    pub vcard_email: String,
    pub vcard_org: String,
    // Style & output
    pub ec_level: String,
    pub output_size: u32,
    pub margin_modules: u32,
    pub fg_color: [u8; 3],
    pub bg_color: [u8; 3],
    pub transparent_bg: bool,
    pub style: QrModuleStyle,
    // Cached matrix
    pub last_encoded_key: String,
    pub matrix: Option<QrMatrix>,
    pub status: String,
    pub status_error: bool,
    // Scanner state
    pub scanning: bool,
    pub scanned: Vec<ScannedBarcode>,
}

impl Default for QrCodeState {
    fn default() -> Self {
        Self {
            open: false,
            tab: QrTab::Create,
            template: QrTemplate::TextOrUrl,
            payload: String::new(),
            wifi_ssid: String::new(),
            wifi_password: String::new(),
            wifi_security: "WPA".to_string(),
            email_to: String::new(),
            email_subject: String::new(),
            phone_number: String::new(),
            sms_body: String::new(),
            vcard_name: String::new(),
            vcard_phone: String::new(),
            vcard_email: String::new(),
            vcard_org: String::new(),
            ec_level: "M".to_string(),
            output_size: 512,
            margin_modules: 2,
            fg_color: [17, 17, 17],
            bg_color: [255, 255, 255],
            transparent_bg: false,
            style: QrModuleStyle::Square,
            last_encoded_key: String::new(),
            matrix: None,
            status: String::new(),
            status_error: false,
            scanning: false,
            scanned: Vec::new(),
        }
    }
}

impl QrCodeState {
    /// Opens the QR Code dialog, optionally pre-loading text from the OS clipboard.
    pub fn open_with_clipboard(&mut self, prefer_clipboard: bool) {
        self.open = true;
        self.tab = QrTab::Create;
        self.status.clear();
        self.status_error = false;
        if prefer_clipboard || self.payload.trim().is_empty() {
            match crate::macos_native::read_clipboard_text() {
                Ok(clip) if !clip.trim().is_empty() => {
                    self.template = QrTemplate::TextOrUrl;
                    self.payload = clip.trim().to_string();
                    self.status = "Loaded content from clipboard.".to_string();
                }
                Ok(_) if prefer_clipboard => {
                    self.status = "Clipboard is empty — enter text or URL below.".to_string();
                }
                Err(e) if prefer_clipboard => {
                    self.status = e;
                    self.status_error = true;
                }
                _ => {}
            }
        }
    }

    pub fn effective_payload(&self) -> String {
        match self.template {
            QrTemplate::TextOrUrl => self.payload.clone(),
            QrTemplate::Wifi => format!(
                "WIFI:T:{};S:{};P:{};;",
                self.wifi_security,
                escape_wifi(&self.wifi_ssid),
                escape_wifi(&self.wifi_password)
            ),
            QrTemplate::Email => {
                if self.email_subject.trim().is_empty() {
                    format!("mailto:{}", self.email_to.trim())
                } else {
                    format!("mailto:{}?subject={}", self.email_to.trim(), self.email_subject.trim())
                }
            }
            QrTemplate::Phone => format!("tel:{}", self.phone_number.trim()),
            QrTemplate::Sms => {
                if self.sms_body.trim().is_empty() {
                    format!("sms:{}", self.phone_number.trim())
                } else {
                    format!("sms:{}?body={}", self.phone_number.trim(), self.sms_body.trim())
                }
            }
            QrTemplate::VCard => format!(
                "BEGIN:VCARD\nVERSION:3.0\nFN:{}\nORG:{}\nTEL:{}\nEMAIL:{}\nEND:VCARD",
                self.vcard_name.trim(),
                self.vcard_org.trim(),
                self.vcard_phone.trim(),
                self.vcard_email.trim()
            ),
        }
    }
}

fn escape_wifi(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace(':', "\\:")
}

type ScanReply = Result<Vec<ScannedBarcode>, String>;

#[derive(Clone)]
struct ScanSlot(Arc<Mutex<Option<mpsc::Receiver<ScanReply>>>>);

fn scan_slot_id() -> egui::Id {
    egui::Id::unique("nephpic_qr_scan_slot")
}

fn start_screen_scan(ctx: &egui::Context, state: &mut QrCodeState, region: bool) {
    let (tx, rx) = mpsc::channel();
    let ctx_wake = ctx.clone();
    std::thread::spawn(move || {
        let res = crate::macos_native::scan_qr_screen_blocking(region);
        let _ = tx.send(res);
        ctx_wake.request_repaint();
    });
    ctx.data_mut(|d| d.insert_temp(scan_slot_id(), ScanSlot(Arc::new(Mutex::new(Some(rx))))));
    state.scanning = true;
    state.status_error = false;
    state.status = if region {
        "Drag to select a screen region containing a QR code…".to_string()
    } else {
        "Scanning entire screen for QR codes…".to_string()
    };
}

fn poll_scan(ctx: &egui::Context, state: &mut QrCodeState) {
    if !state.scanning {
        return;
    }
    let Some(slot) = ctx.data(|d| d.get_temp::<ScanSlot>(scan_slot_id())) else {
        state.scanning = false;
        return;
    };
    let Ok(mut guard) = slot.0.lock() else { return };
    if let Some(rx) = guard.as_ref() {
        match rx.try_recv() {
            Ok(Ok(items)) => {
                state.scanning = false;
                let n = items.len();
                state.scanned = items;
                state.status_error = false;
                state.status = if n == 0 {
                    "No QR code or barcode detected.".to_string()
                } else {
                    format!("Detected {n} code(s).")
                };
                *guard = None;
            }
            Ok(Err(e)) => {
                state.scanning = false;
                state.status_error = true;
                state.status = e;
                *guard = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.scanning = false;
                *guard = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Renders the QR Code Creator & Screen Scanner floating window.
pub fn show_window(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.qr_code.open {
        return;
    }
    poll_scan(ctx, &mut app.ui.qr_code);
    let t = crate::theme::Tokens::get(ctx);
    let mut open = app.ui.qr_code.open;

    let mut insert_qr_on_canvas = false;
    let mut save_qr_png = false;
    let mut scan_canvas = false;
    let mut insert_text_layer: Option<String> = None;

    egui::Window::new("QR Code Creator & Scanner")
        .id(egui::Id::unique("nephpic_qr_code_window"))
        .open(&mut open)
        .resizable(true)
        .default_size(Vec2::new(560.0, 520.0))
        .min_size(Vec2::new(460.0, 400.0))
        .frame(
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            let st = &mut app.ui.qr_code;

            // Mode Tabs
            ui.horizontal(|ui| {
                for (tab, label) in [(QrTab::Create, "Create QR Code"), (QrTab::Scan, "Scan Screen / Canvas")] {
                    let active = st.tab == tab;
                    let btn = egui::Button::new(RichText::new(label).size(12.5).strong().color(if active { t.primary_text } else { t.text }))
                        .fill(if active { t.primary_bg } else { t.field })
                        .corner_radius(CornerRadius::same(8))
                        .min_size(Vec2::new(140.0, 28.0));
                    if ui.add(btn).clicked() {
                        st.tab = tab;
                    }
                }
            });
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);

            match st.tab {
                QrTab::Create => {
                    // Refresh matrix whenever payload or EC changes
                    let payload = st.effective_payload();
                    let key = format!("{}|{}", st.ec_level, payload);
                    if key != st.last_encoded_key {
                        st.last_encoded_key = key;
                        if payload.trim().is_empty() {
                            st.matrix = None;
                        } else {
                            match crate::macos_native::qr_matrix_macos_blocking(&payload, &st.ec_level) {
                                Ok(m) => {
                                    st.matrix = Some(m);
                                    st.status_error = false;
                                }
                                Err(e) => {
                                    st.matrix = None;
                                    st.status_error = true;
                                    st.status = e;
                                }
                            }
                        }
                    }

                    ui.columns(2, |cols| {
                        // Left: content & options
                        cols[0].horizontal(|ui| {
                            ui.label(RichText::new("Type:").size(12.0).color(t.text_dim));
                            let tpl_resp = ui.button(format!("{} ▾", st.template.label()));
                            egui::Popup::from_toggle_button_response(&tpl_resp)
                                .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                                .show(|ui| {
                                    for tpl in [
                                        QrTemplate::TextOrUrl,
                                        QrTemplate::Wifi,
                                        QrTemplate::Email,
                                        QrTemplate::Phone,
                                        QrTemplate::Sms,
                                        QrTemplate::VCard,
                                    ] {
                                        if ui.selectable_value(&mut st.template, tpl, tpl.label()).clicked() {
                                            ui.close();
                                        }
                                    }
                                });
                            if ui.button("From Clipboard").on_hover_text("Read text/URL from system clipboard").clicked() {
                                match crate::macos_native::read_clipboard_text() {
                                    Ok(c) if !c.trim().is_empty() => {
                                        st.template = QrTemplate::TextOrUrl;
                                        st.payload = c.trim().to_string();
                                        st.status = "Loaded from clipboard.".to_string();
                                        st.status_error = false;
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
                        cols[0].add_space(6.0);

                        match st.template {
                            QrTemplate::TextOrUrl => {
                                let id = egui::Id::unique("qr_payload_input");
                                crate::input_shield::guard_text(cols[0].ctx(), id);
                                cols[0].add(
                                    egui::TextEdit::multiline(&mut st.payload)
                                        .id(id)
                                        .hint_text("Paste a URL, text, or click 'From Clipboard'…")
                                        .desired_rows(4)
                                        .desired_width(f32::INFINITY),
                                );
                            }
                            QrTemplate::Wifi => {
                                cols[0].horizontal(|ui| {
                                    ui.label("SSID:");
                                    ui.text_edit_singleline(&mut st.wifi_ssid);
                                });
                                cols[0].horizontal(|ui| {
                                    ui.label("Pass:");
                                    ui.text_edit_singleline(&mut st.wifi_password);
                                });
                                cols[0].horizontal(|ui| {
                                    ui.label("Security:");
                                    for sec in ["WPA", "WEP", "nopass"] {
                                        ui.selectable_value(&mut st.wifi_security, sec.to_string(), sec);
                                    }
                                });
                            }
                            QrTemplate::Email => {
                                cols[0].horizontal(|ui| {
                                    ui.label("To:");
                                    ui.text_edit_singleline(&mut st.email_to);
                                });
                                cols[0].horizontal(|ui| {
                                    ui.label("Subject:");
                                    ui.text_edit_singleline(&mut st.email_subject);
                                });
                            }
                            QrTemplate::Phone => {
                                cols[0].horizontal(|ui| {
                                    ui.label("Phone:");
                                    ui.text_edit_singleline(&mut st.phone_number);
                                });
                            }
                            QrTemplate::Sms => {
                                cols[0].horizontal(|ui| {
                                    ui.label("Phone:");
                                    ui.text_edit_singleline(&mut st.phone_number);
                                });
                                cols[0].horizontal(|ui| {
                                    ui.label("Message:");
                                    ui.text_edit_singleline(&mut st.sms_body);
                                });
                            }
                            QrTemplate::VCard => {
                                cols[0].horizontal(|ui| {
                                    ui.label("Name:");
                                    ui.text_edit_singleline(&mut st.vcard_name);
                                });
                                cols[0].horizontal(|ui| {
                                    ui.label("Org:");
                                    ui.text_edit_singleline(&mut st.vcard_org);
                                });
                                cols[0].horizontal(|ui| {
                                    ui.label("Phone:");
                                    ui.text_edit_singleline(&mut st.vcard_phone);
                                });
                                cols[0].horizontal(|ui| {
                                    ui.label("Email:");
                                    ui.text_edit_singleline(&mut st.vcard_email);
                                });
                            }
                        }

                        cols[0].add_space(10.0);
                        cols[0].label(RichText::new("Style & Export").size(12.0).strong().color(t.text));
                        cols[0].horizontal(|ui| {
                            ui.label("Error Correction:");
                            for ec in ["L", "M", "Q", "H"] {
                                ui.selectable_value(&mut st.ec_level, ec.to_string(), ec);
                            }
                        });
                        cols[0].horizontal(|ui| {
                            ui.label("Style:");
                            for s in [QrModuleStyle::Square, QrModuleStyle::Rounded, QrModuleStyle::Dots] {
                                ui.selectable_value(&mut st.style, s, s.label());
                            }
                        });
                        cols[0].horizontal(|ui| {
                            ui.label("Size (px):");
                            ui.add(egui::DragValue::new(&mut st.output_size).range(128..=4096).speed(8));
                            ui.label("Margin:");
                            ui.add(egui::DragValue::new(&mut st.margin_modules).range(0..=8));
                        });
                        cols[0].horizontal(|ui| {
                            ui.label("FG:");
                            ui.color_edit_button_srgb(&mut st.fg_color);
                            ui.label("BG:");
                            ui.add_enabled_ui(!st.transparent_bg, |ui| {
                                ui.color_edit_button_srgb(&mut st.bg_color);
                            });
                            ui.checkbox(&mut st.transparent_bg, "Transparent");
                        });

                        // Right: live preview
                        cols[1].vertical_centered(|ui| {
                            let preview_side = 210.0;
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(preview_side), egui::Sense::hover());
                            ui.painter().rect_filled(rect, CornerRadius::same(10), t.field);
                            if let Some(mat) = &st.matrix {
                                paint_qr_preview(ui.painter(), rect.shrink(10.0), mat, st);
                            } else {
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Enter content or\npaste from clipboard",
                                    egui::FontId::proportional(12.0),
                                    t.text_dim,
                                );
                            }
                            ui.add_space(10.0);
                            let has_qr = st.matrix.is_some();
                            let place_btn = egui::Button::new(RichText::new("Place on Canvas (Vector)").size(12.5).strong().color(t.primary_text))
                                .fill(t.primary_bg)
                                .corner_radius(CornerRadius::same(10))
                                .min_size(Vec2::new(200.0, 32.0));
                            if ui.add_enabled(has_qr, place_btn).clicked() {
                                insert_qr_on_canvas = true;
                            }
                            ui.add_space(6.0);
                            if ui.add_enabled(has_qr, egui::Button::new("Save PNG…").min_size(Vec2::new(200.0, 28.0))).clicked() {
                                save_qr_png = true;
                            }
                        });
                    });
                }
                QrTab::Scan => {
                    ui.label(
                        RichText::new("Scan any QR code or barcode on your screen (full screen or selected region) or inside the active Nephpic canvas using macOS Vision.")
                            .size(12.0)
                            .color(t.text_dim),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let busy = st.scanning;
                        let full_btn = egui::Button::new(RichText::new("Scan Full Screen").size(12.0).strong().color(t.primary_text))
                            .fill(t.primary_bg)
                            .corner_radius(CornerRadius::same(8))
                            .min_size(Vec2::new(135.0, 30.0));
                        if ui.add_enabled(!busy, full_btn).clicked() {
                            start_screen_scan(ctx, st, false);
                        }
                        if ui.add_enabled(!busy, egui::Button::new("Scan Screen Region…").min_size(Vec2::new(150.0, 30.0))).clicked() {
                            start_screen_scan(ctx, st, true);
                        }
                        if ui.add_enabled(!busy, egui::Button::new("Scan Active Canvas").min_size(Vec2::new(140.0, 30.0))).clicked() {
                            scan_canvas = true;
                        }
                    });
                    ui.add_space(10.0);

                    if st.scanned.is_empty() {
                        ui.label(RichText::new("No scanned results yet.").size(12.0).color(t.text_dim));
                    } else {
                        let mut load_in_creator: Option<String> = None;
                        egui::ScrollArea::vertical().max_height(280.0).show(ui, |ui| {
                            for (idx, item) in st.scanned.iter().enumerate() {
                                egui::Frame::NONE
                                    .fill(t.field)
                                    .stroke(Stroke::new(1.0, t.card_border))
                                    .corner_radius(CornerRadius::same(8))
                                    .inner_margin(egui::Margin::same(10))
                                    .show(ui, |ui| {
                                        let kind = item.symbology.trim_start_matches("VNBarcodeSymbology");
                                        ui.horizontal(|ui| {
                                            ui.label(RichText::new(format!("#{} · {kind}", idx + 1)).size(11.0).strong().color(t.accent_text));
                                        });
                                        ui.add_space(4.0);
                                        ui.label(RichText::new(&item.payload).size(12.5).color(t.text));
                                        ui.add_space(6.0);
                                        ui.horizontal(|ui| {
                                            if ui.button("Copy").clicked() {
                                                let _ = crate::macos_native::write_clipboard_text(&item.payload);
                                                ui.ctx().copy_text(item.payload.clone());
                                            }
                                            if (item.payload.starts_with("http://") || item.payload.starts_with("https://"))
                                                && ui.button("Open Link").clicked()
                                            {
                                                crate::macos_native::open_url_in_browser(&item.payload);
                                            }
                                            if ui.button("Insert Text Layer").clicked() {
                                                insert_text_layer = Some(item.payload.clone());
                                            }
                                            if ui.button("Edit in Creator").clicked() {
                                                load_in_creator = Some(item.payload.clone());
                                            }
                                        });
                                    });
                                ui.add_space(6.0);
                            }
                        });
                        if let Some(p) = load_in_creator {
                            st.template = QrTemplate::TextOrUrl;
                            st.payload = p;
                            st.tab = QrTab::Create;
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

    app.ui.qr_code.open = open;

    if scan_canvas {
        match crate::macos_native::active_doc_png_bytes(app, 2048).and_then(|(png, _, _)| crate::macos_native::scan_qr_image_blocking(&png)) {
            Ok(items) => {
                let n = items.len();
                app.ui.qr_code.scanned = items;
                app.ui.qr_code.status_error = false;
                app.ui.qr_code.status = if n == 0 { "No QR code found in active canvas.".to_string() } else { format!("Found {n} code(s) on canvas.") };
            }
            Err(e) => {
                app.ui.qr_code.status_error = true;
                app.ui.qr_code.status = e;
            }
        }
    }

    if let Some(text) = insert_text_layer {
        let res = app.run("type.create", json!({ "text": text, "x": 60.0, "y": 80.0, "size": 24.0, "name": "Scanned QR Content" }));
        match res {
            Ok(_) => {
                app.ui.qr_code.status = "Inserted scanned content as a Text Layer.".to_string();
                app.ui.qr_code.status_error = false;
            }
            Err(e) => {
                app.ui.qr_code.status = e;
                app.ui.qr_code.status_error = true;
            }
        }
    }

    if insert_qr_on_canvas
        && let Some(mat) = app.ui.qr_code.matrix.clone()
    {
        let st = app.ui.qr_code.clone();
        match place_qr_as_vector_layers(app, &mat, &st) {
            Ok(msg) => {
                app.ui.qr_code.status = msg;
                app.ui.qr_code.status_error = false;
            }
            Err(e) => {
                app.ui.qr_code.status = e;
                app.ui.qr_code.status_error = true;
            }
        }
    }

    if save_qr_png
        && let Some(mat) = app.ui.qr_code.matrix.clone()
    {
        let st_snapshot = app.ui.qr_code.clone();
        let req = craft::host::PickRequest::save("export")
            .file_name("qrcode.png")
            .suggested_extension("png")
            .filter("PNG Image", &["png"]);
        let _ = app.ask_file(req, move |app, picked| {
            if let craft::host::Picked::Paths(paths) = picked
                && let Some(path) = paths.into_iter().next()
            {
                match render_qr_png(&mat, &st_snapshot).and_then(|bytes| std::fs::write(&path, bytes).map_err(|e| format!("write PNG: {e}"))) {
                    Ok(()) => {
                        app.ui.qr_code.status = format!("Saved QR code to {}", path.display());
                        app.ui.qr_code.status_error = false;
                    }
                    Err(e) => {
                        app.ui.qr_code.status = e;
                        app.ui.qr_code.status_error = true;
                    }
                }
            }
            Ok(serde_json::Value::Null)
        });
    }
}

fn paint_qr_preview(painter: &egui::Painter, rect: Rect, mat: &QrMatrix, st: &QrCodeState) {
    let fg = Color32::from_rgb(st.fg_color[0], st.fg_color[1], st.fg_color[2]);
    let bg = Color32::from_rgb(st.bg_color[0], st.bg_color[1], st.bg_color[2]);
    if !st.transparent_bg {
        painter.rect_filled(rect, CornerRadius::same(6), bg);
    }
    let m = st.margin_modules as f32;
    let total_w = mat.width as f32 + m * 2.0;
    let total_h = mat.height as f32 + m * 2.0;
    let cell = (rect.width() / total_w).min(rect.height() / total_h);
    let ox = rect.center().x - total_w * cell * 0.5 + m * cell;
    let oy = rect.center().y - total_h * cell * 0.5 + m * cell;
    let bytes = mat.bits.as_bytes();
    for y in 0..mat.height {
        for x in 0..mat.width {
            if bytes.get(y * mat.width + x) == Some(&b'1') {
                let r = Rect::from_min_size(Pos2::new(ox + x as f32 * cell, oy + y as f32 * cell), Vec2::splat(cell + 0.3));
                match st.style {
                    QrModuleStyle::Square => painter.rect_filled(r, CornerRadius::ZERO, fg),
                    QrModuleStyle::Rounded => painter.rect_filled(r, CornerRadius::same((cell * 0.28).round().max(1.0) as u8), fg),
                    QrModuleStyle::Dots => painter.circle_filled(r.center(), cell * 0.44, fg),
                };
            }
        }
    }
}

/// Inserts the QR code onto the active document (creating one if none is open) using registered `shape.create` commands.
fn place_qr_as_vector_layers(app: &mut NephpicApp, mat: &QrMatrix, st: &QrCodeState) -> Result<String, String> {
    if app.session.active().is_none() {
        let side = st.output_size.max(256);
        app.run("file.new", json!({ "width": side, "height": side, "name": "QR Code" }))?;
    }
    let (doc_w, doc_h) = app.session.active().map(|s| (s.doc.size.width as f64, s.doc.size.height as f64)).unwrap_or((512.0, 512.0));
    let target_side = (st.output_size as f64).min(doc_w.min(doc_h) * 0.92).max(64.0);
    let ox = (doc_w - target_side) * 0.5;
    let oy = (doc_h - target_side) * 0.5;

    let total_mods = (mat.width.max(mat.height) as f64) + (st.margin_modules as f64) * 2.0;
    let cell = target_side / total_mods.max(1.0);
    let pad = (st.margin_modules as f64) * cell;

    // Optional solid background rectangle
    if !st.transparent_bg {
        let bg_hex = format!("#{:02x}{:02x}{:02x}", st.bg_color[0], st.bg_color[1], st.bg_color[2]);
        let _ = app.run(
            "shape.create",
            json!({
                "kind": "rect",
                "rect": [ox, oy, target_side, target_side],
                "fill": bg_hex,
                "name": "QR Background"
            }),
        );
    }

    // Build a single compound SVG-style vector path for all dark modules (coalescing horizontal runs for compactness).
    let mut subpaths: Vec<serde_json::Value> = Vec::new();
    let bytes = mat.bits.as_bytes();
    for y in 0..mat.height {
        let mut x = 0;
        while x < mat.width {
            if bytes.get(y * mat.width + x) == Some(&b'1') {
                let start_x = x;
                while x < mat.width && bytes.get(y * mat.width + x) == Some(&b'1') {
                    x += 1;
                }
                let rx = ox + pad + start_x as f64 * cell;
                let ry = oy + pad + y as f64 * cell;
                let rw = (x - start_x) as f64 * cell;
                let rh = cell;
                subpaths.push(json!({
                    "closed": true,
                    "points": [
                        { "p": [rx, ry] },
                        { "p": [rx + rw, ry] },
                        { "p": [rx + rw, ry + rh] },
                        { "p": [rx, ry + rh] }
                    ]
                }));
            } else {
                x += 1;
            }
        }
    }

    let fg_hex = format!("#{:02x}{:02x}{:02x}", st.fg_color[0], st.fg_color[1], st.fg_color[2]);
    app.run(
        "shape.create",
        json!({
            "kind": "path",
            "path": { "subpaths": subpaths },
            "fill": fg_hex,
            "name": "QR Code"
        }),
    )?;

    Ok("Placed crisp vector QR Code layer on canvas.".to_string())
}

fn render_qr_png(mat: &QrMatrix, st: &QrCodeState) -> Result<Vec<u8>, String> {
    let side = st.output_size.clamp(64, 4096);
    let mut rgba = vec![0u8; (side * side * 4) as usize];
    if !st.transparent_bg {
        for px in rgba.as_chunks_mut::<4>().0 {
            px[0] = st.bg_color[0];
            px[1] = st.bg_color[1];
            px[2] = st.bg_color[2];
            px[3] = 255;
        }
    }
    let m = st.margin_modules as f64;
    let total = mat.width.max(mat.height) as f64 + m * 2.0;
    let cell = side as f64 / total.max(1.0);
    let bytes = mat.bits.as_bytes();
    for y in 0..mat.height {
        for x in 0..mat.width {
            if bytes.get(y * mat.width + x) != Some(&b'1') {
                continue;
            }
            let x0 = ((m + x as f64) * cell).floor() as u32;
            let y0 = ((m + y as f64) * cell).floor() as u32;
            let x1 = ((m + (x + 1) as f64) * cell).ceil().min(side as f64) as u32;
            let y1 = ((m + (y + 1) as f64) * cell).ceil().min(side as f64) as u32;
            let cx = (x0 + x1) as f64 * 0.5;
            let cy = (y0 + y1) as f64 * 0.5;
            let r_sq = (cell * 0.45).powi(2);
            for py in y0..y1 {
                for px_i in x0..x1 {
                    if st.style == QrModuleStyle::Dots {
                        let dx = px_i as f64 + 0.5 - cx;
                        let dy = py as f64 + 0.5 - cy;
                        if dx * dx + dy * dy > r_sq {
                            continue;
                        }
                    }
                    let idx = ((py * side + px_i) * 4) as usize;
                    rgba[idx] = st.fg_color[0];
                    rgba[idx + 1] = st.fg_color[1];
                    rgba[idx + 2] = st.fg_color[2];
                    rgba[idx + 3] = 255;
                }
            }
        }
    }
    let img = nephpic_codecs::Image::from_u8(side, side, nephpic_codecs::ChannelLayout::Rgba, rgba)
        .map_err(|e| format!("build QR image: {e}"))?;
    nephpic_codecs::encode(&img, nephpic_codecs::Format::Png, &Default::default())
        .map_err(|e| format!("encode PNG: {e}"))
}
