//! Nephclick AI Agent + OpenRouter API Key Preferences:
//! - Preferences (`Edit > Preferences > AI (OpenRouter)`): save & test an OpenRouter API key and choose a model.
//! - Action-Taking AI Agent (`Window > Nephclick AI`): prompts execute real tools and engine commands
//!   across Nephpic's entire codebase (layers, adjustments, filters, text, shapes, palettes, macOS Vision
//!   background removal & OCR) with optional canvas vision and live step-by-step action log.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

static CONFIG_REVISION: AtomicU64 = AtomicU64::new(1);

use egui::{Color32, CornerRadius, RichText, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::NephpicApp;

pub const DEFAULT_OPENROUTER_MODEL: &str = "anthropic/claude-sonnet-4";

pub const PRESET_MODELS: &[(&str, &str)] = &[
    ("Claude Sonnet 4 (Recommended · Vision)", "anthropic/claude-sonnet-4"),
    ("Claude Opus 4 (Deep Reasoning · Vision)", "anthropic/claude-opus-4"),
    ("Claude 3.7 Sonnet (Vision)", "anthropic/claude-3.7-sonnet"),
    ("Gemini 2.5 Pro (Vision)", "google/gemini-2.5-pro"),
    ("Gemini 2.5 Flash (Fast · Vision)", "google/gemini-2.5-flash"),
    ("GPT-4o (Vision)", "openai/gpt-4o"),
    ("GPT-4.1 (Coding & Tools · Vision)", "openai/gpt-4.1"),
    ("OpenAI o3 (Reasoning · Vision)", "openai/o3"),
    ("Qwen 2.5 VL 72B (Open Vision)", "qwen/qwen2.5-vl-72b-instruct"),
    ("Llama 4 Maverick (Open Vision)", "meta-llama/llama-4-maverick"),
    ("DeepSeek R1 (Reasoning)", "deepseek/deepseek-r1"),
    ("Mistral Large 2", "mistralai/mistral-large-2411"),
];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OpenRouterConfig {
    pub api_key: String,
    pub model: String,
    pub include_canvas_vision: bool,
}

impl Default for OpenRouterConfig {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            model: DEFAULT_OPENROUTER_MODEL.to_string(),
            include_canvas_vision: true,
        }
    }
}

fn config_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"))?;
    Some(PathBuf::from(home).join(".config").join("nephpic").join("openrouter.json"))
}

pub fn load_config() -> OpenRouterConfig {
    let Some(path) = config_path() else { return OpenRouterConfig::default() };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn save_config(cfg: &OpenRouterConfig) -> Result<(), String> {
    let path = config_path().ok_or_else(|| "Could not determine config directory".to_string())?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create config dir: {e}"))?;
    }
    let data = serde_json::to_string_pretty(cfg).map_err(|e| format!("serialize config: {e}"))?;
    std::fs::write(&path, data).map_err(|e| format!("write config: {e}"))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    }
    CONFIG_REVISION.fetch_add(1, Ordering::Relaxed);
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiActionStep {
    pub tool_name: String,
    pub summary: String,
    pub ok: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AiChatEntry {
    pub role: String, // "user" | "assistant" | "system"
    pub text: String,
    pub actions: Vec<AiActionStep>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedAiPreset {
    pub name: String,
    pub prompt: String,
}

/// UI state for the Nephclick AI Agent & OpenRouter Preferences dialog.
#[derive(Clone, Debug, PartialEq)]
pub struct NephclickAiState {
    pub open: bool,
    pub settings_open: bool,
    pub config: OpenRouterConfig,
    pub config_loaded: bool,
    pub config_revision: u64,
    pub show_key: bool,
    pub testing_key: bool,
    pub key_test_status: String,
    pub key_test_ok: Option<bool>,
    pub prompt_input: String,
    pub busy: bool,
    pub status: String,
    pub chat: Vec<AiChatEntry>,
    pub api_messages: Vec<Value>,
    pub presets: Vec<SavedAiPreset>,
    pub steps_taken_this_turn: usize,
    /// Inline contextual prompt bar opened via right-click "Edit with Nephclick AI…".
    pub inline_bar_open: bool,
    pub inline_bar_pos: [f32; 2],
    pub inline_prompt: String,
    /// Live-fetched OpenRouter model catalog + search filter.
    pub fetched_models: Vec<String>,
    pub fetching_models: bool,
    pub model_filter: String,
}

impl Default for NephclickAiState {
    fn default() -> Self {
        Self {
            open: false,
            settings_open: false,
            config: OpenRouterConfig::default(),
            config_loaded: false,
            config_revision: 0,
            show_key: false,
            testing_key: false,
            key_test_status: String::new(),
            key_test_ok: None,
            prompt_input: String::new(),
            busy: false,
            status: String::new(),
            chat: vec![AiChatEntry {
                role: "assistant".to_string(),
                text: "Hi! I'm Nephclick AI. Tell me what to edit — I can run any tool, filter, layer effect, color palette, or macOS Vision background removal right on your canvas.".to_string(),
                actions: Vec::new(),
            }],
            api_messages: Vec::new(),
            presets: vec![
                SavedAiPreset { name: "Remove Background".to_string(), prompt: "Remove the background cleanly using macOS Vision".to_string() },
                SavedAiPreset { name: "Punchy Contrast".to_string(), prompt: "Auto-enhance contrast and slightly boost vibrance".to_string() },
                SavedAiPreset { name: "Extract Text (OCR)".to_string(), prompt: "Extract all text from this image using macOS Vision OCR".to_string() },
            ],
            steps_taken_this_turn: 0,
            inline_bar_open: false,
            inline_bar_pos: [260.0, 180.0],
            inline_prompt: String::new(),
            fetched_models: Vec::new(),
            fetching_models: false,
            model_filter: String::new(),
        }
    }
}

impl NephclickAiState {
    pub fn open_inline_bar(&mut self, pos: [f32; 2]) {
        self.ensure_loaded();
        self.inline_bar_open = true;
        self.inline_bar_pos = pos;
        self.inline_prompt.clear();
    }
    pub fn ensure_loaded(&mut self) {
        let rev = CONFIG_REVISION.load(Ordering::Relaxed);
        if !self.config_loaded || self.config_revision != rev {
            self.config = load_config();
            self.config_loaded = true;
            self.config_revision = rev;
        }
    }
}

fn prefs_embedded_state_id() -> egui::Id {
    egui::Id::unique("nephclick_ai_prefs_embedded_state")
}

/// Embedded OpenRouter AI settings card rendered directly inside `Edit > Preferences > AI Integrations`.
pub fn openrouter_prefs_embedded_ui(ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let t = crate::theme::Tokens::get(&ctx);
    let mut state = ctx.data_mut(|d| d.get_temp::<NephclickAiState>(prefs_embedded_state_id()).unwrap_or_default());
    state.ensure_loaded();

    egui::Frame::NONE
        .fill(t.card)
        .stroke(Stroke::new(1.0, t.card_border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::same(14))
        .show(ui, |ui| {
            openrouter_settings_ui(&mut state, ui);
        });

    ctx.data_mut(|d| d.insert_temp(prefs_embedded_state_id(), state));
}

/// Async result from OpenRouter key test.
#[derive(Clone)]
struct KeyTestSlot(Arc<Mutex<Option<mpsc::Receiver<Result<String, String>>>>>);

fn key_test_slot_id() -> egui::Id {
    egui::Id::unique("nephclick_ai_key_test_slot")
}

/// Async result from OpenRouter chat completion request.
#[derive(Clone)]
struct AgentResponseSlot(Arc<Mutex<Option<mpsc::Receiver<Result<Value, String>>>>>);

fn agent_response_slot_id() -> egui::Id {
    egui::Id::unique("nephclick_ai_agent_response_slot")
}

/// Start an asynchronous test of the OpenRouter API key against `/api/v1/auth/key`.
pub fn start_test_openrouter_key(ctx: &egui::Context, state: &mut NephclickAiState) {
    let key = state.config.api_key.trim().to_string();
    if key.is_empty() {
        state.key_test_ok = Some(false);
        state.key_test_status = "Please enter an OpenRouter API key first.".to_string();
        return;
    }
    let (tx, rx) = mpsc::channel();
    let ctx_wake = ctx.clone();
    std::thread::spawn(move || {
        let res = curl_openrouter_get(&key, "https://openrouter.ai/api/v1/auth/key");
        let msg = match res {
            Ok(v) => {
                let label = v.pointer("/data/label").and_then(Value::as_str).unwrap_or("Valid key");
                let usage = v.pointer("/data/usage").and_then(Value::as_f64);
                match usage {
                    Some(u) => Ok(format!("Connected! Key: {label} (usage: ${u:.4})")),
                    None => Ok(format!("Connected! Key verified ({label}).")),
                }
            }
            Err(e) => Err(e),
        };
        let _ = tx.send(msg);
        ctx_wake.request_repaint();
    });
    ctx.data_mut(|d| d.insert_temp(key_test_slot_id(), KeyTestSlot(Arc::new(Mutex::new(Some(rx))))));
    state.testing_key = true;
    state.key_test_ok = None;
    state.key_test_status = "Testing connection to OpenRouter…".to_string();
}

fn poll_key_test(ctx: &egui::Context, state: &mut NephclickAiState) {
    if !state.testing_key {
        return;
    }
    let Some(slot) = ctx.data(|d| d.get_temp::<KeyTestSlot>(key_test_slot_id())) else {
        state.testing_key = false;
        return;
    };
    let Ok(mut guard) = slot.0.lock() else { return };
    if let Some(rx) = guard.as_ref() {
        match rx.try_recv() {
            Ok(Ok(msg)) => {
                state.testing_key = false;
                state.key_test_ok = Some(true);
                state.key_test_status = msg;
                *guard = None;
            }
            Ok(Err(err)) => {
                state.testing_key = false;
                state.key_test_ok = Some(false);
                state.key_test_status = format!("Test failed: {err}");
                *guard = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.testing_key = false;
                *guard = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Async result from fetching the live OpenRouter model catalog.
#[derive(Clone)]
struct ModelsFetchSlot(Arc<Mutex<Option<mpsc::Receiver<Result<Vec<String>, String>>>>>);

fn models_fetch_slot_id() -> egui::Id {
    egui::Id::unique("nephclick_ai_models_fetch_slot")
}

pub fn start_fetch_openrouter_models(ctx: &egui::Context, state: &mut NephclickAiState) {
    let key = state.config.api_key.trim().to_string();
    let (tx, rx) = mpsc::channel();
    let ctx_wake = ctx.clone();
    std::thread::spawn(move || {
        let res = curl_openrouter_get(&key, "https://openrouter.ai/api/v1/models").map(|v| {
            let mut ids: Vec<String> = v
                .get("data")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|m| m.get("id").and_then(Value::as_str).map(String::from))
                        .collect()
                })
                .unwrap_or_default();
            ids.sort();
            ids
        });
        let _ = tx.send(res);
        ctx_wake.request_repaint();
    });
    ctx.data_mut(|d| d.insert_temp(models_fetch_slot_id(), ModelsFetchSlot(Arc::new(Mutex::new(Some(rx))))));
    state.fetching_models = true;
}

fn poll_models_fetch(ctx: &egui::Context, state: &mut NephclickAiState) {
    if !state.fetching_models {
        return;
    }
    let Some(slot) = ctx.data(|d| d.get_temp::<ModelsFetchSlot>(models_fetch_slot_id())) else {
        state.fetching_models = false;
        return;
    };
    let Ok(mut guard) = slot.0.lock() else { return };
    if let Some(rx) = guard.as_ref() {
        match rx.try_recv() {
            Ok(Ok(ids)) => {
                let n = ids.len();
                state.fetched_models = ids;
                state.fetching_models = false;
                state.key_test_ok = Some(true);
                state.key_test_status = format!("Loaded {n} models from OpenRouter.");
                *guard = None;
            }
            Ok(Err(e)) => {
                state.fetching_models = false;
                state.key_test_ok = Some(false);
                state.key_test_status = format!("Could not fetch models: {e}");
                *guard = None;
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                state.fetching_models = false;
                *guard = None;
            }
            Err(mpsc::TryRecvError::Empty) => {}
        }
    }
}

/// Reusable OpenRouter Preferences UI (shown in `Edit > Preferences > AI (OpenRouter)` AND in the standalone settings window).
pub fn openrouter_settings_ui(state: &mut NephclickAiState, ui: &mut egui::Ui) {
    state.ensure_loaded();
    let ctx = ui.ctx().clone();
    poll_key_test(&ctx, state);
    poll_models_fetch(&ctx, state);
    let t = crate::theme::Tokens::get(&ctx);

    ui.label(RichText::new("OpenRouter AI Configuration").size(16.0).strong().color(t.text));
    ui.label(
        RichText::new("Nephclick AI uses your OpenRouter API key to access Claude, Gemini, GPT-4o/4.1, Qwen, Llama, DeepSeek, and 300+ models directly inside Nephpic.")
            .size(12.0)
            .color(t.text_dim),
    );
    ui.add_space(12.0);

    ui.label(RichText::new("OpenRouter API Key").size(12.5).strong().color(t.text));
    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut state.config.api_key)
                .password(!state.show_key)
                .hint_text("sk-or-v1-…")
                .desired_width(290.0),
        );
        if ui.button(if state.show_key { "Hide" } else { "Show" }).clicked() {
            state.show_key = !state.show_key;
        }
    });

    ui.add_space(10.0);

    ui.horizontal(|ui| {
        ui.label(RichText::new("AI Model (OpenRouter Model ID)").size(12.5).strong().color(t.text));
        let fetch_lbl = if state.fetching_models { "Loading…" } else { "↻ Fetch All Models" };
        if ui.add_enabled(!state.fetching_models, egui::Button::new(RichText::new(fetch_lbl).size(11.0))).clicked() {
            start_fetch_openrouter_models(&ctx, state);
        }
    });
    egui::ComboBox::from_id_salt("openrouter_model_preset")
        .selected_text(&state.config.model)
        .width(340.0)
        .show_ui(ui, |ui| {
            ui.label(RichText::new("Popular Models").size(11.0).strong().color(t.text_dim));
            for (label, id) in PRESET_MODELS {
                if ui.selectable_label(state.config.model == *id, *label).clicked() {
                    state.config.model = (*id).to_string();
                }
            }
            if !state.fetched_models.is_empty() {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Filter:").size(11.0).color(t.text_dim));
                    ui.add(egui::TextEdit::singleline(&mut state.model_filter).desired_width(200.0));
                });
                let q = state.model_filter.trim().to_ascii_lowercase();
                for id in state.fetched_models.iter().filter(|m| q.is_empty() || m.to_ascii_lowercase().contains(&q)).take(80) {
                    if ui.selectable_label(state.config.model == *id, id).clicked() {
                        state.config.model = id.clone();
                    }
                }
            }
        });
    ui.horizontal(|ui| {
        ui.label(RichText::new("Custom ID:").size(11.5).color(t.text_dim));
        ui.add(egui::TextEdit::singleline(&mut state.config.model).desired_width(260.0));
    });

    ui.add_space(8.0);
    ui.checkbox(&mut state.config.include_canvas_vision, "Include live canvas snapshot (Vision-aware editing)");

    ui.add_space(14.0);
    ui.horizontal(|ui| {
        let test_btn = egui::Button::new(RichText::new(if state.testing_key { "Testing…" } else { "Test Key" }).size(12.5).color(t.text))
            .fill(t.field)
            .stroke(Stroke::new(1.0, t.card_border))
            .corner_radius(CornerRadius::same(12))
            .min_size(Vec2::new(96.0, 32.0));
        if ui.add_enabled(!state.testing_key, test_btn).clicked() {
            start_test_openrouter_key(&ctx, state);
        }

        let save_btn = egui::Button::new(RichText::new("Save").size(12.5).strong().color(t.primary_text))
            .fill(t.primary_bg)
            .corner_radius(CornerRadius::same(12))
            .min_size(Vec2::new(96.0, 32.0));
        if ui.add(save_btn).clicked() {
            match save_config(&state.config) {
                Ok(()) => {
                    state.key_test_ok = Some(true);
                    state.key_test_status = "OpenRouter settings saved.".to_string();
                }
                Err(e) => {
                    state.key_test_ok = Some(false);
                    state.key_test_status = format!("Save failed: {e}");
                }
            }
        }
    });

    if !state.key_test_status.is_empty() {
        ui.add_space(8.0);
        let color = match state.key_test_ok {
            Some(true) => Color32::from_rgb(34, 154, 78),
            Some(false) => t.danger,
            None => t.text_dim,
        };
        ui.label(RichText::new(&state.key_test_status).size(12.0).color(color));
    }
}

/// Show both the OpenRouter Preferences modal (when opened from `Edit > Preferences > AI (OpenRouter)`)
/// and the main dockable/floating **Nephclick AI Agent** window.
pub fn show_windows(app: &mut NephpicApp, ctx: &egui::Context) {
    app.ui.nephclick_ai.ensure_loaded();

    // 1. Standalone OpenRouter AI Preferences dialog
    if app.ui.nephclick_ai.settings_open {
        let t = crate::theme::Tokens::get(ctx);
        let mut open = app.ui.nephclick_ai.settings_open;
        egui::Window::new("AI Preferences (OpenRouter)")
            .id(egui::Id::unique("nephclick_ai_openrouter_prefs_window"))
            .open(&mut open)
            .movable(true)
            .resizable(true)
            .auto_sized()
            .frame(
                egui::Frame::NONE
                    .fill(t.card)
                    .stroke(Stroke::new(1.0, t.card_border))
                    .corner_radius(CornerRadius::same(16))
                    .inner_margin(egui::Margin::same(16)),
            )
            .show(ctx, |ui| {
                openrouter_settings_ui(&mut app.ui.nephclick_ai, ui);
            });
        app.ui.nephclick_ai.settings_open = open;
    }

    // 2. Poll any in-flight OpenRouter response and execute returned tool calls on `app`!
    poll_agent_response(app, ctx);

    // 2b. Floating Inline Prompt Bar (right-click "Edit with Nephclick AI…" on canvas)
    show_inline_prompt_bar(app, ctx);

    if !app.ui.nephclick_ai.open {
        return;
    }

    let t = crate::theme::Tokens::get(ctx);
    let mut open = app.ui.nephclick_ai.open;
    let mut submit_prompt: Option<String> = None;
    let mut trigger_undo = false;
    let mut trigger_rmbg = false;

    let screen = ctx.content_rect().size();
    let win_w = 390.0_f32.min((screen.x - 40.0).max(300.0));
    let win_h = 560.0_f32.min((screen.y - 80.0).max(380.0));
    egui::Window::new("✦ Nephclick AI Agent")
        .id(egui::Id::unique("nephclick_ai_agent_window"))
        .open(&mut open)
        .movable(true)
        .resizable(true)
        .default_size(Vec2::new(win_w, win_h))
        .max_size(Vec2::new((screen.x - 24.0).max(320.0), (screen.y - 48.0).max(380.0)))
        .resizable(true)
        .frame(
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::same(14)),
        )
        .show(ctx, |ui| {
            // Top bar: API status + Model Switcher + Settings + Quick Remove BG + Undo
            ui.horizontal_wrapped(|ui| {
                let has_key = !app.ui.nephclick_ai.config.api_key.trim().is_empty();
                let badge_text = if has_key { "● Ready" } else { "○ Set Key" };
                let badge_col = if has_key { Color32::from_rgb(34, 154, 78) } else { t.accent_text };
                if ui.add(egui::Button::new(RichText::new(badge_text).size(11.5).strong().color(badge_col)).frame(false)).clicked() {
                    crate::prefs_ui::open_preferences(app, "integrations");
                }

                // Quick Model Switcher right inside the AI panel
                let short_model = app
                    .ui
                    .nephclick_ai
                    .config
                    .model
                    .rsplit('/')
                    .next()
                    .unwrap_or(&app.ui.nephclick_ai.config.model)
                    .to_string();
                let mut changed_model = false;
                egui::ComboBox::from_id_salt("nephclick_ai_quick_model")
                    .selected_text(RichText::new(short_model).size(11.0))
                    .width(125.0)
                    .show_ui(ui, |ui| {
                        for (label, id) in PRESET_MODELS {
                            if ui.selectable_label(app.ui.nephclick_ai.config.model == *id, *label).clicked() {
                                app.ui.nephclick_ai.config.model = (*id).to_string();
                                changed_model = true;
                            }
                        }
                        for id in app.ui.nephclick_ai.fetched_models.iter().take(40) {
                            if ui.selectable_label(app.ui.nephclick_ai.config.model == *id, id).clicked() {
                                app.ui.nephclick_ai.config.model = id.clone();
                                changed_model = true;
                            }
                        }
                    });
                if changed_model {
                    let _ = save_config(&app.ui.nephclick_ai.config);
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("⚙").size(12.0).color(t.text_dim)).fill(t.field).corner_radius(CornerRadius::same(8))).on_hover_text("OpenRouter AI Settings").clicked() {
                        crate::prefs_ui::open_preferences(app, "integrations");
                    }
                    if ui.add(egui::Button::new(RichText::new("↶").size(12.0).color(t.text_dim)).fill(t.field).corner_radius(CornerRadius::same(8))).on_hover_text("Undo last step").clicked() {
                        trigger_undo = true;
                    }
                    if ui
                        .add(egui::Button::new(RichText::new("✂ BG").size(11.0).color(t.accent_text)).fill(t.accent_soft).corner_radius(CornerRadius::same(8)))
                        .on_hover_text("Instant on-device macOS Vision background removal")
                        .clicked()
                    {
                        trigger_rmbg = true;
                    }
                });
            });

            ui.add_space(6.0);

            // Quick prompt preset pills
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                let presets = app.ui.nephclick_ai.presets.clone();
                for preset in presets {
                    let btn = egui::Button::new(RichText::new(&preset.name).size(11.0).color(t.text_dim))
                        .fill(t.field)
                        .stroke(Stroke::new(1.0, t.card_border))
                        .corner_radius(CornerRadius::same(10));
                    if ui.add_enabled(!app.ui.nephclick_ai.busy, btn).clicked() {
                        submit_prompt = Some(preset.prompt);
                    }
                }
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);

            // Conversation + live action log
            let chat_height = (ui.available_height() - 108.0).max(160.0);
            egui::ScrollArea::vertical()
                .max_height(chat_height)
                .stick_to_bottom(true)
                .show(ui, |ui| {
                    for entry in &app.ui.nephclick_ai.chat {
                        let is_user = entry.role == "user";
                        let bg = if is_user { t.primary_bg } else { t.field };
                        let fg = if is_user { t.primary_text } else { t.text };
                        egui::Frame::NONE
                            .fill(bg)
                            .corner_radius(CornerRadius::same(12))
                            .inner_margin(egui::Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(RichText::new(&entry.text).size(12.5).color(fg));
                                if !entry.actions.is_empty() {
                                    ui.add_space(6.0);
                                    for act in &entry.actions {
                                        let mark = if act.ok { "✓" } else { "✗" };
                                        let col = if act.ok { Color32::from_rgb(34, 154, 78) } else { t.danger };
                                        ui.label(
                                            RichText::new(format!("{mark} {} — {}", act.tool_name, act.summary))
                                                .size(11.0)
                                                .color(col),
                                        );
                                    }
                                }
                            });
                        ui.add_space(6.0);
                    }
                });

            ui.add_space(8.0);
            if !app.ui.nephclick_ai.status.is_empty() {
                ui.label(RichText::new(&app.ui.nephclick_ai.status).size(11.0).color(t.accent_text));
            }

            // Prompt composer
            ui.horizontal(|ui| {
                ui.checkbox(&mut app.ui.nephclick_ai.config.include_canvas_vision, "Vision");
                if ui
                    .add(egui::Button::new(RichText::new("Clear Chat").size(11.0).color(t.text_dim)).frame(false))
                    .clicked()
                {
                    app.ui.nephclick_ai.chat.truncate(1);
                    app.ui.nephclick_ai.api_messages.clear();
                    app.ui.nephclick_ai.status.clear();
                }
            });

            ui.horizontal(|ui| {
                let input_w = (ui.available_width() - 82.0).max(140.0);
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut app.ui.nephclick_ai.prompt_input)
                        .hint_text("Tell Nephclick AI what to do in the app…")
                        .desired_width(input_w),
                );
                let enter_pressed = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let send_btn = egui::Button::new(RichText::new(if app.ui.nephclick_ai.busy { "…" } else { "Run ✦" }).size(12.5).strong().color(Color32::WHITE))
                    .fill(t.accent)
                    .corner_radius(CornerRadius::same(12))
                    .min_size(Vec2::new(72.0, 30.0));
                if (ui.add_enabled(!app.ui.nephclick_ai.busy, send_btn).clicked() || (enter_pressed && !app.ui.nephclick_ai.busy))
                    && !app.ui.nephclick_ai.prompt_input.trim().is_empty()
                {
                    submit_prompt = Some(std::mem::take(&mut app.ui.nephclick_ai.prompt_input));
                }
            });
        });

    app.ui.nephclick_ai.open = open;

    if trigger_undo {
        let _ = app.run("edit.undo", json!({}));
        app.ui.nephclick_ai.status = "Undid last step.".to_string();
    }

    if trigger_rmbg {
        match crate::macos_native::run_instant_remove_background(app) {
            Ok(msg) => {
                app.ui.nephclick_ai.chat.push(AiChatEntry {
                    role: "assistant".to_string(),
                    text: msg,
                    actions: vec![AiActionStep { tool_name: "remove_background_macos".to_string(), summary: "Applied Vision subject mask".to_string(), ok: true }],
                });
            }
            Err(e) => {
                app.ui.nephclick_ai.status = format!("Remove BG error: {e}");
            }
        }
    }

    if let Some(prompt) = submit_prompt {
        start_agent_turn(app, ctx, prompt);
    }
}

fn start_agent_turn(app: &mut NephpicApp, ctx: &egui::Context, prompt: String) {
    if app.ui.nephclick_ai.config.api_key.trim().is_empty() {
        app.ui.nephclick_ai.settings_open = true;
        app.ui.nephclick_ai.status = "Set and save your OpenRouter API key first.".to_string();
        return;
    }

    app.ui.nephclick_ai.chat.push(AiChatEntry { role: "user".to_string(), text: prompt.clone(), actions: Vec::new() });
    app.ui.nephclick_ai.steps_taken_this_turn = 0;

    if app.ui.nephclick_ai.api_messages.is_empty() {
        app.ui.nephclick_ai.api_messages.push(json!({
            "role": "system",
            "content": "You are Nephclick AI, an action-taking creative agent embedded directly inside Nephpic (a native image editor). You MUST use your tools to inspect the document and execute edits directly in the app instead of only giving instructions. Use `search_commands` to discover exact command IDs (e.g. filters, adjustments, layers, text, shapes, selections, transforms, export) and `run_command` to execute them. For removing backgrounds on macOS, call `remove_background_macos`. For reading text from an image, call `ocr_extract_text_macos`. Always be concise and report what you actually changed."
        }));
    }

    // Build user message (with optional base64 PNG canvas snapshot for vision-capable models)
    let user_msg = if app.ui.nephclick_ai.config.include_canvas_vision
        && let Ok((png_bytes, _, _)) = crate::macos_native::active_doc_png_bytes(app, 768)
    {
        let b64 = base64_encode(&png_bytes);
        json!({
            "role": "user",
            "content": [
                { "type": "text", "text": prompt },
                { "type": "image_url", "image_url": { "url": format!("data:image/png;base64,{b64}") } }
            ]
        })
    } else {
        json!({ "role": "user", "content": prompt })
    };

    app.ui.nephclick_ai.api_messages.push(user_msg);
    dispatch_openrouter_request(app, ctx);
}

fn dispatch_openrouter_request(app: &mut NephpicApp, ctx: &egui::Context) {
    let api_key = app.ui.nephclick_ai.config.api_key.trim().to_string();
    let model = app.ui.nephclick_ai.config.model.trim().to_string();
    let body = json!({
        "model": if model.is_empty() { DEFAULT_OPENROUTER_MODEL } else { &model },
        "messages": app.ui.nephclick_ai.api_messages,
        "tools": agent_tool_definitions(),
        "tool_choice": "auto"
    });

    let (tx, rx) = mpsc::channel();
    let ctx_wake = ctx.clone();
    std::thread::spawn(move || {
        let res = curl_openrouter_post(&api_key, "https://openrouter.ai/api/v1/chat/completions", &body);
        let _ = tx.send(res);
        ctx_wake.request_repaint();
    });
    ctx.data_mut(|d| d.insert_temp(agent_response_slot_id(), AgentResponseSlot(Arc::new(Mutex::new(Some(rx))))));
    app.ui.nephclick_ai.busy = true;
    app.ui.nephclick_ai.status = "Nephclick AI is thinking & preparing actions…".to_string();
}

fn poll_agent_response(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.nephclick_ai.busy {
        return;
    }
    let Some(slot) = ctx.data(|d| d.get_temp::<AgentResponseSlot>(agent_response_slot_id())) else {
        app.ui.nephclick_ai.busy = false;
        return;
    };
    let received = {
        let Ok(mut guard) = slot.0.lock() else { return };
        let Some(rx) = guard.as_ref() else { return };
        match rx.try_recv() {
            Ok(res) => {
                *guard = None;
                Some(res)
            }
            Err(mpsc::TryRecvError::Disconnected) => {
                *guard = None;
                app.ui.nephclick_ai.busy = false;
                None
            }
            Err(mpsc::TryRecvError::Empty) => None,
        }
    };
    let Some(res) = received else { return };

    match res {
        Err(e) => {
            app.ui.nephclick_ai.busy = false;
            app.ui.nephclick_ai.status = format!("Error: {e}");
            app.ui.nephclick_ai.chat.push(AiChatEntry { role: "assistant".to_string(), text: format!("OpenRouter request failed: {e}"), actions: Vec::new() });
        }
        Ok(resp_json) => {
            let Some(msg) = resp_json.pointer("/choices/0/message").cloned() else {
                let err_msg = resp_json
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("Unexpected response from OpenRouter")
                    .to_string();
                app.ui.nephclick_ai.busy = false;
                app.ui.nephclick_ai.status = err_msg.clone();
                app.ui.nephclick_ai.chat.push(AiChatEntry { role: "assistant".to_string(), text: err_msg, actions: Vec::new() });
                return;
            };

            app.ui.nephclick_ai.api_messages.push(msg.clone());
            let content = msg.get("content").and_then(Value::as_str).unwrap_or("").trim().to_string();
            let tool_calls = msg.get("tool_calls").and_then(Value::as_array).cloned().unwrap_or_default();

            if !tool_calls.is_empty() && app.ui.nephclick_ai.steps_taken_this_turn < 8 {
                let mut executed_steps = Vec::new();
                for call in tool_calls {
                    let call_id = call.get("id").and_then(Value::as_str).unwrap_or("call").to_string();
                    let fn_name = call.pointer("/function/name").and_then(Value::as_str).unwrap_or("").to_string();
                    let args_str = call.pointer("/function/arguments").and_then(Value::as_str).unwrap_or("{}");
                    let args: Value = serde_json::from_str(args_str).unwrap_or_else(|_| json!({}));

                    let (ok, output_str, summary) = execute_agent_tool(app, &fn_name, &args);
                    executed_steps.push(AiActionStep { tool_name: fn_name.clone(), summary, ok });
                    app.ui.nephclick_ai.api_messages.push(json!({
                        "role": "tool",
                        "tool_call_id": call_id,
                        "content": output_str
                    }));
                    app.ui.nephclick_ai.steps_taken_this_turn += 1;
                }

                app.ui.nephclick_ai.chat.push(AiChatEntry {
                    role: "assistant".to_string(),
                    text: if content.is_empty() { "Executed actions in Nephpic:".to_string() } else { content },
                    actions: executed_steps,
                });

                // Continue agent loop so the model sees tool outputs and can perform follow-up steps or summarize!
                dispatch_openrouter_request(app, ctx);
            } else {
                app.ui.nephclick_ai.busy = false;
                app.ui.nephclick_ai.status = "Done.".to_string();
                if !content.is_empty() {
                    app.ui.nephclick_ai.chat.push(AiChatEntry { role: "assistant".to_string(), text: content, actions: Vec::new() });
                }
            }
        }
    }
}

fn execute_agent_tool(app: &mut NephpicApp, name: &str, args: &Value) -> (bool, String, String) {
    match name {
        "get_document_info" => {
            if let Some(st) = app.session.active() {
                let layers: Vec<Value> = st
                    .doc
                    .layers
                    .iter()
                    .map(|l| json!({ "id": l.id, "name": l.name, "visible": l.visible, "opacity": l.opacity }))
                    .collect();
                let info = json!({
                    "name": st.doc.name,
                    "width": st.doc.size.width,
                    "height": st.doc.size.height,
                    "active_layer": st.active_layer(),
                    "layer_count": layers.len(),
                    "layers": layers,
                    "active_tool": format!("{:?}", app.ui.tool),
                });
                (true, info.to_string(), format!("{} ({}×{}, {} layers)", st.doc.name, st.doc.size.width, st.doc.size.height, layers.len()))
            } else {
                (false, "No document is currently open.".to_string(), "No active document".to_string())
            }
        }
        "search_commands" => {
            let query = args.get("query").and_then(Value::as_str).unwrap_or("").to_ascii_lowercase();
            let matches: Vec<Value> = nephpic_engine::commands::command_specs()
                .iter()
                .filter(|c| query.is_empty() || c.id.to_ascii_lowercase().contains(&query) || c.label.to_ascii_lowercase().contains(&query))
                .take(40)
                .map(|c| json!({ "id": c.id, "label": c.label }))
                .collect();
            let count = matches.len();
            (true, Value::Array(matches).to_string(), format!("Found {count} matching commands for '{query}'"))
        }
        "run_command" => {
            let id = args.get("id").and_then(Value::as_str).unwrap_or("");
            let params = args.get("params").cloned().unwrap_or_else(|| json!({}));
            if id.is_empty() {
                return (false, "Missing command id".to_string(), "Missing id".to_string());
            }
            match app.run(id, params) {
                Ok(val) => (true, val.to_string(), format!("Ran `{id}`")),
                Err(e) => (false, e.clone(), format!("`{id}` failed: {e}")),
            }
        }
        "remove_background_macos" => match crate::macos_native::run_instant_remove_background(app) {
            Ok(msg) => (true, msg.clone(), msg),
            Err(e) => (false, e.clone(), e),
        },
        "ocr_extract_text_macos" => match crate::macos_native::active_doc_png_bytes(app, 2048).and_then(|(png, _, _)| crate::macos_native::ocr_image_blocking(&png)) {
            Ok(blocks) => {
                let count = blocks.len();
                let json_str = serde_json::to_string(&blocks).unwrap_or_else(|_| "[]".to_string());
                (true, json_str, format!("Extracted {count} text block(s) via macOS Vision OCR"))
            }
            Err(e) => (false, e.clone(), e),
        },
        "generate_and_apply_palette" => {
            let hex = args.get("hex").and_then(Value::as_str).unwrap_or("#E84D24");
            let target_str = args.get("target").and_then(Value::as_str).unwrap_or("auto");
            if let Some(rgb) = crate::macos_native::parse_hex_rgb(hex) {
                app.ui.color_palette.set_base(rgb);
                app.ui.color_palette.open = true;
                let target = match target_str {
                    "fill" => crate::color_palette::ApplyTarget::Fill,
                    "stroke" => crate::color_palette::ApplyTarget::Stroke,
                    "layer_effect" => crate::color_palette::ApplyTarget::LayerEffect,
                    "rectangle" => crate::color_palette::ApplyTarget::RectangleTool,
                    "text" => crate::color_palette::ApplyTarget::Text,
                    _ => crate::color_palette::ApplyTarget::Auto,
                };
                crate::color_palette::apply_selection(app, target);
                (true, format!("Generated 5-color & 5-gradient palette from {hex} and applied to {target_str}."), format!("Applied palette from {hex}"))
            } else {
                (false, format!("Invalid hex color: {hex}"), format!("Invalid hex {hex}"))
            }
        }
        other => (false, format!("Unknown tool: {other}"), format!("Unknown tool {other}")),
    }
}

fn agent_tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "get_document_info",
                "description": "Inspect the active Nephpic document: dimensions, layers, active layer, and current tool.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_commands",
                "description": "Search Nephpic's engine command registry by keyword (e.g. 'blur', 'levels', 'layer', 'text', 'fill', 'resize', 'crop', 'filter', 'select') to find exact command IDs.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "query": { "type": "string", "description": "Keyword to filter command IDs and labels." }
                    },
                    "required": ["query"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "run_command",
                "description": "Execute any Nephpic engine command by its exact command ID and optional JSON params.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "id": { "type": "string", "description": "Exact command ID from search_commands." },
                        "params": { "type": "object", "description": "Optional JSON parameters for the command." }
                    },
                    "required": ["id"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "remove_background_macos",
                "description": "Instantly remove the background of the active image on-device using macOS Vision and apply it as a non-destructive Layer Mask.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "ocr_extract_text_macos",
                "description": "Extract text and bounding boxes from the active image using on-device macOS Vision OCR.",
                "parameters": { "type": "object", "properties": {} }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "generate_and_apply_palette",
                "description": "Generate a 5-color and 5-gradient palette from a hex color and apply it to the canvas.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "hex": { "type": "string", "description": "Base hex color like #E84D24." },
                        "target": { "type": "string", "enum": ["auto", "fill", "stroke", "layer_effect", "rectangle", "text"] }
                    },
                    "required": ["hex"]
                }
            }
        }
    ])
}

fn curl_openrouter_get(api_key: &str, url: &str) -> Result<Value, String> {
    let out = std::process::Command::new("curl")
        .args(["-sS", "--max-time", "20", "-H", &format!("Authorization: Bearer {api_key}"), url])
        .output()
        .map_err(|e| format!("failed to run curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    let val: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("invalid JSON: {e}"))?;
    if let Some(err) = val.pointer("/error/message").and_then(Value::as_str) {
        return Err(err.to_string());
    }
    Ok(val)
}

fn curl_openrouter_post(api_key: &str, url: &str, body: &Value) -> Result<Value, String> {
    let payload = serde_json::to_vec(body).map_err(|e| format!("encode request: {e}"))?;
    let mut child = std::process::Command::new("curl")
        .args([
            "-sS",
            "--max-time",
            "90",
            "-X",
            "POST",
            "-H",
            &format!("Authorization: Bearer {api_key}"),
            "-H",
            "Content-Type: application/json",
            "-H",
            "HTTP-Referer: https://nephclick.app",
            "-H",
            "X-Title: Nephpic",
            "--data-binary",
            "@-",
            url,
        ])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("spawn curl: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        use std::io::Write;
        stdin.write_all(&payload).map_err(|e| format!("write request body: {e}"))?;
    }
    let out = child.wait_with_output().map_err(|e| format!("wait curl: {e}"))?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("invalid OpenRouter JSON: {e}"))
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

/// Floating inline prompt bar opened from the canvas right-click menu ("✦ Edit with Nephclick AI…").
/// Targets the active selection (if any) or the currently selected layer.
fn show_inline_prompt_bar(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.nephclick_ai.inline_bar_open {
        return;
    }
    let t = crate::theme::Tokens::get(ctx);
    let screen = ctx.content_rect();
    let pos = egui::pos2(
        app.ui.nephclick_ai.inline_bar_pos[0].clamp(screen.left() + 16.0, (screen.right() - 420.0).max(screen.left() + 16.0)),
        app.ui.nephclick_ai.inline_bar_pos[1].clamp(screen.top() + 48.0, (screen.bottom() - 140.0).max(screen.top() + 48.0)),
    );

    let target_label = app
        .session
        .active()
        .map(|st| {
            let has_sel = st.doc.selection.is_some();
            let layer_name = st
                .active_layer()
                .and_then(|id| st.doc.layer(id))
                .map(|l| l.name.as_str())
                .unwrap_or("Layer");
            if has_sel {
                format!("✦ Editing Active Selection on \"{layer_name}\"")
            } else {
                format!("✦ Editing Selected Layer: \"{layer_name}\"")
            }
        })
        .unwrap_or_else(|| "✦ Edit with Nephclick AI".to_string());

    let mut open = app.ui.nephclick_ai.inline_bar_open;
    let mut run_prompt: Option<String> = None;

    egui::Window::new(&target_label)
        .id(egui::Id::unique("nephclick_inline_context_bar"))
        .open(&mut open)
        .default_pos(pos)
        .movable(true)
        .resizable(true)
        .auto_sized()
        .frame(
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.5, t.accent))
                .corner_radius(CornerRadius::same(16))
                .inner_margin(egui::Margin::symmetric(12, 10)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let resp = ui.add(
                    egui::TextEdit::singleline(&mut app.ui.nephclick_ai.inline_prompt)
                        .hint_text("Describe what to change in this selection or layer…")
                        .desired_width(300.0),
                );
                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let btn = egui::Button::new(RichText::new("Generate ✦").size(12.0).strong().color(Color32::WHITE))
                    .fill(t.accent)
                    .corner_radius(CornerRadius::same(12))
                    .min_size(Vec2::new(88.0, 28.0));
                if (ui.add_enabled(!app.ui.nephclick_ai.busy, btn).clicked() || (enter && !app.ui.nephclick_ai.busy))
                    && !app.ui.nephclick_ai.inline_prompt.trim().is_empty()
                {
                    run_prompt = Some(std::mem::take(&mut app.ui.nephclick_ai.inline_prompt));
                }
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(5.0, 4.0);
                for (label, prompt) in [
                    ("Remove BG", "Remove the background on the active layer using macOS Vision"),
                    ("Enhance", "Enhance contrast, clarity, and color balance of this selection/layer"),
                    ("Blur BG", "Apply a soft Gaussian blur to the active selection or layer"),
                    ("Warm Glow", "Add a subtle warm cinematic glow and color balance"),
                ] {
                    let chip = egui::Button::new(RichText::new(label).size(11.0).color(t.text_dim))
                        .fill(t.field)
                        .stroke(Stroke::new(1.0, t.card_border))
                        .corner_radius(CornerRadius::same(10));
                    if ui.add_enabled(!app.ui.nephclick_ai.busy, chip).clicked() {
                        run_prompt = Some(prompt.to_string());
                    }
                }
            });
        });

    app.ui.nephclick_ai.inline_bar_open = open;

    if let Some(prompt) = run_prompt {
        let contextual_prompt = format!("{target_label}. Request: {prompt}");
        app.ui.nephclick_ai.inline_bar_open = false;
        app.ui.nephclick_ai.open = true;
        start_agent_turn(app, ctx, contextual_prompt);
    }
}
