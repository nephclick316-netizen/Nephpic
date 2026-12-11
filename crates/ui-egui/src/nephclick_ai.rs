//! Nephclick AI Agent + OpenRouter API Key Preferences:
//! - Preferences (`Edit > Preferences > AI (OpenRouter)`): save & test an OpenRouter API key and choose a model.
//! - Action-Taking AI Agent (`Window > Nephclick AI`): prompts execute real tools and engine commands
//!   across Nephpic's entire codebase (layers, adjustments, filters, text, shapes, palettes, macOS Vision
//!   background removal & OCR) with optional canvas vision and live step-by-step action log.

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};

static CONFIG_REVISION: AtomicU64 = AtomicU64::new(1);

use egui::{Color32, CornerRadius, Rect, RichText, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::NephpicApp;

/// How the agent works: it acts through tools instead of explaining.
const SYSTEM_PROMPT: &str = "You are Nephclick, an action-taking creative agent built into Nephpic, a native image editor. You act directly in the app through tools; you never just describe steps the user could take. Workflow: (1) call get_document_info to see the document and layers; (2) find exact command ids with search_commands (it also returns each command's parameters) and run them with run_command; (3) for higher-level jobs use the dedicated tools: create_text_layer, create_shape, vectorize_image, make_design_editable (rebuild a poster or flat design as editable layers), remove_background_macos, ocr_extract_text_macos, generate_and_apply_palette. When recreating a design from the canvas image, prefer make_design_editable first, then refine fonts, colours and layout with run_command (type.setStyle, layer.setProps, shape.edit). Every step is undoable. Work in small verified steps, check results, fix failures, and finish with a one- or two-sentence summary of what changed.";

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
    let mut quick: Option<QuickAction> = None;

    let screen = ctx.content_rect().size();
    let win_w = 400.0_f32.min((screen.x - 40.0).max(320.0));
    let win_h = 600.0_f32.min((screen.y - 80.0).max(420.0));
    egui::Window::new("Nephclick Agent")
        .id(egui::Id::unique("nephclick_ai_agent_window"))
        .title_bar(false)
        .movable(true)
        .resizable(true)
        .default_size(Vec2::new(win_w, win_h))
        .min_size(Vec2::new(320.0, 380.0))
        .max_size(Vec2::new((screen.x - 24.0).max(320.0), (screen.y - 48.0).max(380.0)))
        .frame(
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(16))
                .shadow(egui::epaint::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(60) })
                .inner_margin(egui::Margin::same(0)),
        )
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
            let busy = app.ui.nephclick_ai.busy;

            // ── Header: icon, title + status, model, undo, settings, close ─────────────────────────
            egui::Frame::NONE.inner_margin(egui::Margin { left: 14, right: 10, top: 12, bottom: 10 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::hover());
                    paint_agent_icon(ui.painter(), icon_rect.center(), 30.0, t.accent, busy, ui.input(|i| i.time));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.label(RichText::new("Nephclick Agent").size(14.0).strong().color(t.text));
                        let has_key = !app.ui.nephclick_ai.config.api_key.trim().is_empty();
                        let (dot, txt) = if busy {
                            (t.accent, "Working…")
                        } else if has_key {
                            (Color32::from_rgb(34, 154, 78), "Ready")
                        } else {
                            (t.danger, "Add an API key")
                        };
                        let r = ui.horizontal(|ui| {
                            let (d, _) = ui.allocate_exact_size(Vec2::splat(8.0), egui::Sense::hover());
                            ui.painter().circle_filled(d.center(), 3.5, dot);
                            ui.label(RichText::new(txt).size(11.0).color(t.text_dim));
                        });
                        if !has_key && r.response.interact(egui::Sense::click()).clicked() {
                            crate::prefs_ui::open_preferences(app, "integrations");
                        }
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if header_icon_btn(ui, &t, "✕", "Close").clicked() {
                            open = false;
                        }
                        if header_icon_btn(ui, &t, "⚙", "AI settings (provider, key, model)").clicked() {
                            crate::prefs_ui::open_preferences(app, "integrations");
                        }
                        if header_icon_btn(ui, &t, "↶", "Undo the agent's last step").clicked() {
                            trigger_undo = true;
                        }
                        let short_model = app.ui.nephclick_ai.config.model.rsplit('/').next().unwrap_or(&app.ui.nephclick_ai.config.model).to_string();
                        let mut changed_model = false;
                        egui::ComboBox::from_id_salt("nephclick_ai_quick_model")
                            .selected_text(RichText::new(short_model).size(11.0).color(t.text_dim))
                            .width(118.0)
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
                            })
                            .response
                            .on_hover_text("Model");
                        if changed_model {
                            let _ = save_config(&app.ui.nephclick_ai.config);
                        }
                    });
                });
            });
            ui.painter().hline(ui.min_rect().x_range(), ui.min_rect().bottom(), Stroke::new(1.0, t.card_border));

            // ── Quick actions: one-click, on-device where possible ──────────────────────────────────
            egui::Frame::NONE.inner_margin(egui::Margin { left: 14, right: 14, top: 8, bottom: 4 }).show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                    for (label, tip, action) in [
                        ("Remove BG", "Cut out the subject with on-device Vision (layer mask)", QuickAction::RemoveBg),
                        ("Make Editable", "Rebuild a poster or design as editable text and artwork layers", QuickAction::MakeEditable),
                        ("Vectorize", "Trace the image into editable vector shape layers", QuickAction::Vectorize),
                        ("Extract Text", "Read the text in the image (OCR)", QuickAction::Ocr),
                    ] {
                        if ui.add_enabled(!busy, chip(&t, label, true)).on_hover_text(tip).clicked() {
                            quick = Some(action);
                        }
                    }
                    let presets = app.ui.nephclick_ai.presets.clone();
                    for preset in presets {
                        if ui.add_enabled(!busy, chip(&t, &preset.name, false)).on_hover_text(&preset.prompt).clicked() {
                            submit_prompt = Some(preset.prompt);
                        }
                    }
                });
            });

            // ── Conversation ────────────────────────────────────────────────────────────────────────
            let composer_h = 112.0;
            let chat_h = (ui.available_height() - composer_h).max(120.0);
            egui::Frame::NONE.inner_margin(egui::Margin::symmetric(14, 4)).show(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("nephclick_chat").max_height(chat_h).min_scrolled_height(chat_h).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                    let full = ui.available_width();
                    for entry in &app.ui.nephclick_ai.chat {
                        let is_user = entry.role == "user";
                        let layout = if is_user { egui::Layout::right_to_left(egui::Align::Min) } else { egui::Layout::left_to_right(egui::Align::Min) };
                        ui.with_layout(layout, |ui| {
                            if !is_user {
                                let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                                paint_agent_icon(ui.painter(), r.center(), 20.0, t.accent, false, 0.0);
                            }
                            let max_w = (full * 0.82).max(160.0);
                            egui::Frame::NONE
                                .fill(if is_user { t.primary_bg } else { t.field })
                                .corner_radius(if is_user { CornerRadius { nw: 14, ne: 4, sw: 14, se: 14 } } else { CornerRadius { nw: 4, ne: 14, sw: 14, se: 14 } })
                                .inner_margin(egui::Margin::symmetric(11, 8))
                                .show(ui, |ui| {
                                    ui.set_max_width(max_w);
                                    ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                                        ui.add(egui::Label::new(RichText::new(&entry.text).size(12.5).color(if is_user { t.primary_text } else { t.text })).wrap());
                                        if !entry.actions.is_empty() {
                                            ui.add_space(4.0);
                                            for act in &entry.actions {
                                                let (mark, col) = if act.ok { ("✓", Color32::from_rgb(34, 154, 78)) } else { ("✗", t.danger) };
                                                ui.add(egui::Label::new(RichText::new(format!("{mark} {}", act.summary)).size(11.0).color(col)).wrap())
                                                    .on_hover_text(&act.tool_name);
                                            }
                                        }
                                    });
                                });
                        });
                        ui.add_space(8.0);
                    }
                    if busy {
                        ui.horizontal(|ui| {
                            ui.add(egui::Spinner::new().size(14.0));
                            ui.label(RichText::new(&app.ui.nephclick_ai.status).size(11.5).color(t.text_dim));
                        });
                    }
                });
            });

            // ── Composer: multi-line prompt, Enter sends, Shift+Enter adds a line ───────────────────
            egui::Frame::NONE.inner_margin(egui::Margin { left: 12, right: 12, top: 4, bottom: 12 }).show(ui, |ui| {
                if !busy && !app.ui.nephclick_ai.status.is_empty() {
                    ui.label(RichText::new(&app.ui.nephclick_ai.status).size(11.0).color(t.text_dim));
                }
                let input_id = egui::Id::unique("nephclick_ai_prompt_input");
                let focused = ui.memory(|m| m.has_focus(input_id));
                let enter_send = focused && !busy && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
                let border = if focused { t.accent } else { t.card_border };
                egui::Frame::NONE
                    .fill(t.field)
                    .stroke(Stroke::new(if focused { 1.5 } else { 1.0 }, border))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(egui::Margin { left: 10, right: 8, top: 8, bottom: 6 })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::TextEdit::multiline(&mut app.ui.nephclick_ai.prompt_input)
                                .id(input_id)
                                .hint_text("Ask the agent to edit, design or automate… (Enter to send, ⇧Enter for a new line)")
                                .frame(egui::Frame::NONE)
                                .desired_rows(2)
                                .desired_width(f32::INFINITY)
                                .font(egui::FontId::proportional(13.0))
                                .lock_focus(false),
                        );
                        ui.horizontal(|ui| {
                            let vision = app.ui.nephclick_ai.config.include_canvas_vision;
                            if ui
                                .add(chip(&t, if vision { "◉ Sees canvas" } else { "○ Canvas hidden" }, vision))
                                .on_hover_text("Send a snapshot of the canvas with your message (needs a vision model)")
                                .clicked()
                            {
                                app.ui.nephclick_ai.config.include_canvas_vision = !vision;
                                let _ = save_config(&app.ui.nephclick_ai.config);
                            }
                            if ui.add(chip(&t, "Clear", false)).on_hover_text("Start a new conversation").clicked() {
                                app.ui.nephclick_ai.chat.truncate(1);
                                app.ui.nephclick_ai.api_messages.clear();
                                app.ui.nephclick_ai.status.clear();
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let can_send = !busy && !app.ui.nephclick_ai.prompt_input.trim().is_empty();
                                let (r, resp) = ui.allocate_exact_size(Vec2::splat(30.0), egui::Sense::click());
                                let fill = if can_send { t.accent } else { t.card_border };
                                ui.painter().circle_filled(r.center(), 15.0, if resp.hovered() && can_send { fill.gamma_multiply(0.85) } else { fill });
                                if busy {
                                    ui.painter().rect_filled(Rect::from_center_size(r.center(), Vec2::splat(9.0)), CornerRadius::same(2), Color32::WHITE);
                                } else {
                                    let c = r.center();
                                    let st = Stroke::new(2.2, Color32::WHITE);
                                    ui.painter().line_segment([c + Vec2::new(0.0, 6.0), c + Vec2::new(0.0, -6.0)], st);
                                    ui.painter().line_segment([c + Vec2::new(-5.0, -1.0), c + Vec2::new(0.0, -6.0)], st);
                                    ui.painter().line_segment([c + Vec2::new(5.0, -1.0), c + Vec2::new(0.0, -6.0)], st);
                                }
                                let resp = resp.on_hover_text(if busy { "Working…" } else { "Send (Enter)" });
                                if (resp.clicked() || enter_send) && can_send {
                                    submit_prompt = Some(std::mem::take(&mut app.ui.nephclick_ai.prompt_input).trim().to_string());
                                }
                            });
                        });
                    });
            });
        });

    app.ui.nephclick_ai.open = open;

    if trigger_undo {
        let msg = match app.run("edit.undo", json!({})) {
            Ok(_) => "Undid the last step.".to_string(),
            Err(e) => format!("Couldn't undo: {e}"),
        };
        app.ui.nephclick_ai.status = msg;
    }

    if let Some(action) = quick {
        run_quick_action(app, action);
    }

    if let Some(prompt) = submit_prompt {
        start_agent_turn(app, ctx, prompt);
    }
}

/// The one-click actions of the agent window and the contextual bar. They run on the device, with no model call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum QuickAction {
    RemoveBg,
    MakeEditable,
    Vectorize,
    Ocr,
}

fn run_quick_action(app: &mut NephpicApp, action: QuickAction) {
    let (tool, res) = match action {
        QuickAction::RemoveBg => ("remove_background", crate::macos_native::run_instant_remove_background(app)),
        QuickAction::MakeEditable => ("make_design_editable", crate::ai_design::make_editable(app, false)),
        QuickAction::Vectorize => (
            "vectorize_image",
            crate::ai_design::vectorize(app, 10, 0.6).map(|r| format!("Vectorized the image into {} colour shape layers ({} outlines).", r.layers, r.paths)),
        ),
        QuickAction::Ocr => (
            "extract_text",
            crate::macos_native::active_doc_png_bytes(app, 2048).and_then(|(png, _, _)| crate::macos_native::ocr_image_blocking(&png)).map(|blocks| {
                if blocks.is_empty() {
                    "No text found.".to_string()
                } else {
                    blocks.iter().map(|b| b.text.as_str()).collect::<Vec<_>>().join("\n")
                }
            }),
        ),
    };
    let (ok, text) = match res {
        Ok(m) => (true, m),
        Err(e) => (false, e),
    };
    app.ui.nephclick_ai.open = true;
    app.ui.nephclick_ai.chat.push(AiChatEntry {
        role: "assistant".to_string(),
        text: if ok { text.clone() } else { format!("That didn't work: {text}") },
        actions: vec![AiActionStep { tool_name: tool.to_string(), summary: if ok { "Done".to_string() } else { "Failed".to_string() }, ok }],
    });
    if !ok {
        app.ui.status = text;
        app.ui.status_error = true;
    }
}

fn chip(t: &crate::theme::Tokens, label: &str, strong: bool) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label.to_string()).size(11.0).color(if strong { t.accent_text } else { t.text_dim }))
        .fill(if strong { t.accent_soft } else { t.field })
        .stroke(Stroke::new(1.0, if strong { Color32::TRANSPARENT } else { t.card_border }))
        .corner_radius(CornerRadius::same(11))
        .min_size(Vec2::new(0.0, 24.0))
}

fn header_icon_btn(ui: &mut egui::Ui, t: &crate::theme::Tokens, glyph: &str, tip: &str) -> egui::Response {
    ui.add(egui::Button::new(RichText::new(glyph).size(13.0).color(t.text_dim)).fill(Color32::TRANSPARENT).corner_radius(CornerRadius::same(8)).min_size(Vec2::splat(26.0)))
        .on_hover_text(tip)
}

/// The Nephclick Agent mark: a rounded-hexagon "lens" holding an orbiting node graph with a bright core, the
/// agent's tools connected around its intelligence. Animates its orbit while `busy`.
pub fn paint_agent_icon(painter: &egui::Painter, center: egui::Pos2, size: f32, accent: Color32, busy: bool, time: f64) {
    let r = size * 0.5;
    // Rounded hexagon body.
    let hex: Vec<egui::Pos2> = (0..6)
        .map(|i| {
            let a = std::f32::consts::FRAC_PI_3 * i as f32 + std::f32::consts::FRAC_PI_6;
            center + Vec2::new(a.cos(), a.sin()) * r * 0.96
        })
        .collect();
    painter.add(egui::Shape::convex_polygon(hex.clone(), accent, Stroke::NONE));
    let mut ring = hex;
    ring.push(ring[0]);
    painter.add(egui::Shape::line(ring, Stroke::new((size * 0.05).max(1.0), Color32::from_white_alpha(70))));
    // Orbit of three nodes linked to the core.
    let spin = if busy { (time as f32) * 2.4 } else { 0.35 };
    let orbit = r * 0.52;
    let nodes: Vec<egui::Pos2> = (0..3)
        .map(|i| {
            let a = spin + std::f32::consts::TAU / 3.0 * i as f32;
            center + Vec2::new(a.cos(), a.sin()) * orbit
        })
        .collect();
    let link = Stroke::new((size * 0.055).max(1.0), Color32::from_white_alpha(170));
    for (i, n) in nodes.iter().enumerate() {
        painter.line_segment([center, *n], link);
        painter.line_segment([*n, nodes[(i + 1) % 3]], Stroke::new((size * 0.04).max(0.8), Color32::from_white_alpha(90)));
        painter.circle_filled(*n, (size * 0.085).max(1.4), Color32::WHITE);
    }
    painter.circle_filled(center, (size * 0.15).max(2.0), Color32::WHITE);
    painter.circle_filled(center, (size * 0.075).max(1.0), accent);
    if busy {
        painter.ctx().request_repaint();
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
            "content": SYSTEM_PROMPT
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
                .filter(|c| {
                    query.is_empty()
                        || query.split_whitespace().all(|w| {
                            c.id.to_ascii_lowercase().contains(w) || c.label.to_ascii_lowercase().contains(w) || c.menu.iter().any(|m| m.to_ascii_lowercase().contains(w))
                        })
                })
                .take(30)
                .map(|c| {
                    let params: String = c.params.chars().take(600).collect();
                    json!({ "id": c.id, "label": c.label, "menu": c.menu.join(" > "), "params": params })
                })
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
        "create_text_layer" => {
            let mut p = json!({
                "x": args.get("x").and_then(Value::as_f64).unwrap_or(40.0),
                "y": args.get("y").and_then(Value::as_f64).unwrap_or(80.0),
                "text": args.get("text").and_then(Value::as_str).unwrap_or("Text"),
            });
            for key in ["font", "fontStyle", "color", "align", "name"] {
                if let Some(v) = args.get(key).filter(|v| v.is_string()) {
                    p[key] = v.clone();
                }
            }
            if let Some(v) = args.get("size").and_then(Value::as_f64) {
                p["size"] = json!(v);
            }
            match app.run("type.create", p) {
                Ok(v) => (true, v.to_string(), "Added a text layer".to_string()),
                Err(e) => (false, e.clone(), format!("Text layer failed: {e}")),
            }
        }
        "create_shape" => {
            let mut p = json!({ "kind": args.get("kind").and_then(Value::as_str).unwrap_or("rect") });
            for key in ["rect", "radii", "fill", "stroke", "name", "from", "to", "sides", "path"] {
                if let Some(v) = args.get(key).filter(|v| !v.is_null()) {
                    p[key] = v.clone();
                }
            }
            match app.run("shape.create", p) {
                Ok(v) => (true, v.to_string(), "Added a shape layer".to_string()),
                Err(e) => (false, e.clone(), format!("Shape failed: {e}")),
            }
        }
        "vectorize_image" => {
            let colors = args.get("colors").and_then(Value::as_u64).unwrap_or(10) as usize;
            let detail = args.get("detail").and_then(Value::as_f64).unwrap_or(0.6) as f32;
            match crate::ai_design::vectorize(app, colors, detail) {
                Ok(r) => {
                    let msg = format!("Vectorized into {} colour shape layers ({} outlines).", r.layers, r.paths);
                    (true, msg.clone(), msg)
                }
                Err(e) => (false, e.clone(), e),
            }
        }
        "make_design_editable" => {
            let vector_art = args.get("vectorize_artwork").and_then(Value::as_bool).unwrap_or(false);
            match crate::ai_design::make_editable(app, vector_art) {
                Ok(m) => (true, m.clone(), "Rebuilt the design as editable layers".to_string()),
                Err(e) => (false, e.clone(), e),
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
                "name": "create_text_layer",
                "description": "Add a live, editable text layer. x,y are document pixels of the baseline start.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "text": { "type": "string" },
                        "x": { "type": "number" },
                        "y": { "type": "number" },
                        "size": { "type": "number", "description": "Font size in points." },
                        "font": { "type": "string", "description": "Font family name." },
                        "fontStyle": { "type": "string", "description": "e.g. Bold, Italic, Regular." },
                        "color": { "type": "string", "description": "#rrggbb" },
                        "align": { "type": "string", "enum": ["left", "center", "right"] },
                        "name": { "type": "string" }
                    },
                    "required": ["text", "x", "y"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "create_shape",
                "description": "Add an editable vector shape layer (rect, roundedRect, ellipse, triangle, polygon, star, line or path).",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "kind": { "type": "string", "enum": ["rect", "roundedRect", "ellipse", "triangle", "polygon", "star", "line", "path"] },
                        "rect": { "type": "array", "items": { "type": "number" }, "description": "[x, y, w, h] in document pixels." },
                        "radii": { "description": "Corner radius (roundedRect)." },
                        "fill": { "description": "#rrggbb, or {\"gradient\":{...}}, or null." },
                        "stroke": { "type": "object", "description": "{\"width\":px,\"color\":\"#rrggbb\"}" },
                        "from": { "type": "array", "items": { "type": "number" } },
                        "to": { "type": "array", "items": { "type": "number" } },
                        "sides": { "type": "integer" },
                        "path": { "type": "object", "description": "{\"subpaths\":[{\"closed\":true,\"knots\":[[x,y],...]}]}" },
                        "name": { "type": "string" }
                    },
                    "required": ["kind"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "vectorize_image",
                "description": "Trace the visible image into editable vector shape layers, one per colour.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "colors": { "type": "integer", "minimum": 2, "maximum": 24, "description": "Number of colours (default 10)." },
                        "detail": { "type": "number", "minimum": 0, "maximum": 1, "description": "0 = smooth and simple, 1 = detailed (default 0.6)." }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "make_design_editable",
                "description": "Rebuild a poster, flyer or flat design in the canvas as editable layers: OCR'd text becomes live type layers with matched colour and size, the lettering is removed from a copy of the artwork, the original is hidden. Optionally vectorizes the artwork.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "vectorize_artwork": { "type": "boolean", "description": "Also turn the artwork into vector shapes." }
                    }
                }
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

/// Floating contextual prompt bar opened from the canvas right-click menu ("Edit with Nephclick AI…"), next to
/// where the menu was. Targets the active selection (if any) or the selected layer.
fn show_inline_prompt_bar(app: &mut NephpicApp, ctx: &egui::Context) {
    if !app.ui.nephclick_ai.inline_bar_open {
        return;
    }
    let t = crate::theme::Tokens::get(ctx);
    let screen = ctx.content_rect();
    let bar_w = 420.0_f32.min(screen.width() - 32.0);
    let pos = egui::pos2(
        app.ui.nephclick_ai.inline_bar_pos[0].clamp(screen.left() + 16.0, (screen.right() - bar_w - 16.0).max(screen.left() + 16.0)),
        app.ui.nephclick_ai.inline_bar_pos[1].clamp(screen.top() + 48.0, (screen.bottom() - 160.0).max(screen.top() + 48.0)),
    );

    let (target_kind, layer_name) = app
        .session
        .active()
        .map(|st| {
            let name = st.active_layer().and_then(|id| st.doc.layer(id)).map(|l| l.name.clone()).unwrap_or_else(|| "Layer".to_string());
            (if st.doc.selection.is_some() { "Selection" } else { "Layer" }, name)
        })
        .unwrap_or(("Document", String::new()));

    let mut close = false;
    let mut run_prompt: Option<String> = None;
    let mut quick: Option<QuickAction> = None;
    let busy = app.ui.nephclick_ai.busy;

    egui::Area::new(egui::Id::unique("nephclick_inline_context_bar"))
        .order(egui::Order::Foreground)
        .default_pos(pos)
        .movable(true)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(t.card)
                .stroke(Stroke::new(1.0, t.card_border))
                .corner_radius(CornerRadius::same(14))
                .shadow(egui::epaint::Shadow { offset: [0, 6], blur: 22, spread: 0, color: Color32::from_black_alpha(70) })
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(bar_w);
                    ui.spacing_mut().item_spacing = Vec2::new(6.0, 8.0);
                    // Header: icon, what is targeted, close.
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                        paint_agent_icon(ui.painter(), r.center(), 20.0, t.accent, busy, ui.input(|i| i.time));
                        egui::Frame::NONE.fill(t.accent_soft).corner_radius(CornerRadius::same(8)).inner_margin(egui::Margin::symmetric(7, 2)).show(ui, |ui| {
                            ui.label(RichText::new(target_kind).size(10.5).strong().color(t.accent_text));
                        });
                        if !layer_name.is_empty() {
                            ui.add(egui::Label::new(RichText::new(&layer_name).size(11.5).color(t.text_dim)).truncate());
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if header_icon_btn(ui, &t, "✕", "Close (Esc)").clicked() {
                                close = true;
                            }
                        });
                    });
                    // Prompt field with send button inside one rounded field.
                    let input_id = egui::Id::unique("nephclick_inline_prompt");
                    let focused = ui.memory(|m| m.has_focus(input_id));
                    egui::Frame::NONE
                        .fill(t.field)
                        .stroke(Stroke::new(if focused { 1.5 } else { 1.0 }, if focused { t.accent } else { t.card_border }))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(egui::Margin { left: 10, right: 4, top: 4, bottom: 4 })
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let resp = ui.add(
                                    egui::TextEdit::singleline(&mut app.ui.nephclick_ai.inline_prompt)
                                        .id(input_id)
                                        .hint_text(format!("Describe the change to this {}…", target_kind.to_lowercase()))
                                        .frame(egui::Frame::NONE)
                                        .desired_width(ui.available_width() - 40.0)
                                        .font(egui::FontId::proportional(13.0)),
                                );
                                if ui.memory(|m| m.focused().is_none()) {
                                    resp.request_focus();
                                }
                                let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let can = !busy && !app.ui.nephclick_ai.inline_prompt.trim().is_empty();
                                let (r, b) = ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::click());
                                ui.painter().circle_filled(r.center(), 14.0, if can { t.accent } else { t.card_border });
                                let c = r.center();
                                let st = Stroke::new(2.0, Color32::WHITE);
                                ui.painter().line_segment([c + Vec2::new(0.0, 5.5), c + Vec2::new(0.0, -5.5)], st);
                                ui.painter().line_segment([c + Vec2::new(-4.5, -1.0), c + Vec2::new(0.0, -5.5)], st);
                                ui.painter().line_segment([c + Vec2::new(4.5, -1.0), c + Vec2::new(0.0, -5.5)], st);
                                if (b.on_hover_text("Run (Enter)").clicked() || enter) && can {
                                    run_prompt = Some(std::mem::take(&mut app.ui.nephclick_ai.inline_prompt));
                                }
                            });
                        });
                    // Suggestions.
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(5.0, 5.0);
                        if ui.add_enabled(!busy, chip(&t, "Remove BG", true)).clicked() {
                            quick = Some(QuickAction::RemoveBg);
                        }
                        for (label, prompt) in [
                            ("Enhance", "Enhance contrast, clarity and colour balance of this selection or layer"),
                            ("Blur Background", "Keep the subject sharp and apply a natural lens blur to the background"),
                            ("Warm Glow", "Add a subtle warm cinematic glow and colour balance"),
                            ("Fill with…", "Generate a fitting colour palette and fill the selection with its main colour"),
                        ] {
                            if ui.add_enabled(!busy, chip(&t, label, false)).on_hover_text(prompt).clicked() {
                                run_prompt = Some(prompt.to_string());
                            }
                        }
                    });
                });
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    if close {
        app.ui.nephclick_ai.inline_bar_open = false;
    }
    if let Some(action) = quick {
        app.ui.nephclick_ai.inline_bar_open = false;
        run_quick_action(app, action);
    }
    if let Some(prompt) = run_prompt {
        let target = if layer_name.is_empty() { target_kind.to_string() } else { format!("{target_kind} on layer \"{layer_name}\"") };
        let contextual_prompt = format!("Target: the active {target}. Request: {prompt}");
        app.ui.nephclick_ai.inline_bar_open = false;
        app.ui.nephclick_ai.open = true;
        start_agent_turn(app, ctx, contextual_prompt);
    }
}
