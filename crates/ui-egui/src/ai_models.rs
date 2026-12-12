//! The OpenRouter model catalog and the agent's automatic model choice.
//!
//! The catalog comes live from OpenRouter (`/api/v1/models`): each model's price, whether it reads images and whether
//! it calls tools. In Auto mode every request is sorted into a tier (a quick global edit, an ordinary edit, a design
//! or multi-step job) and sent to the cheapest capable model of that tier; a model OpenRouter no longer serves, that
//! is rate-limited or refuses images or tools is skipped for the next candidate.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde_json::Value;

/// The model setting that lets the agent choose.
pub const AUTO: &str = "auto";

/// Prefix for locally installed CLI agents (e.g. `cli:claude`, `cli:codex`, `cli:gemini`, `cli:ollama:llama3.2`).
pub const CLI_PREFIX: &str = "cli:";

/// A locally installed CLI AI agent detected on this machine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CliAgentInfo {
    /// Stable model id, e.g. `"cli:claude"`, `"cli:codex"`, `"cli:gemini"`, `"cli:ollama:qwen2.5"`.
    pub id: String,
    /// Human-readable label shown in the picker.
    pub name: String,
    /// Executable name or provider tag.
    pub binary: String,
    /// Resolved executable path on disk.
    pub path: PathBuf,
    /// Optional sub-model name (used for Ollama models).
    pub sub_model: Option<String>,
}

/// Whether `id` refers to a local CLI agent rather than an OpenRouter model.
pub fn is_cli_agent(id: &str) -> bool {
    id.starts_with(CLI_PREFIX)
}

static CLI_AGENTS: Mutex<Option<Vec<CliAgentInfo>>> = Mutex::new(None);
static UNAVAILABLE: Mutex<Option<HashSet<String>>> = Mutex::new(None);

/// Marks a model id as unavailable for this session so it is hidden from the picker and skipped by Auto.
pub fn mark_unavailable(id: &str) {
    if let Ok(mut guard) = UNAVAILABLE.lock() {
        guard.get_or_insert_with(HashSet::new).insert(id.to_string());
    }
}

/// Whether `id` has been flagged unavailable during this session.
pub fn is_unavailable(id: &str) -> bool {
    UNAVAILABLE.lock().ok().and_then(|g| g.as_ref().map(|s| s.contains(id))).unwrap_or(false)
}

fn is_executable_file(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else { return false };
    if !meta.is_file() {
        return false;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        meta.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        true
    }
}

fn find_executable(bin: &str) -> Option<PathBuf> {
    let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    for extra in ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"] {
        let p = PathBuf::from(extra);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        for rel in [".local/bin", ".npm-global/bin", ".cargo/bin", ".volta/bin", ".bun/bin"] {
            let p = home.join(rel);
            if !dirs.contains(&p) {
                dirs.push(p);
            }
        }
    }
    for dir in dirs {
        let candidate = dir.join(bin);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// Scans this computer for installed CLI AI agents (and local Ollama models) and returns only those present.
pub fn detect_installed_cli_agents() -> Vec<CliAgentInfo> {
    #[cfg(target_arch = "wasm32")]
    {
        return Vec::new();
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let known: &[(&str, &str)] = &[
            ("claude", "Claude Code CLI"),
            ("codex", "OpenAI Codex CLI"),
            ("gemini", "Gemini CLI"),
            ("agy", "Antigravity CLI"),
            ("opencode", "OpenCode CLI"),
            ("aider", "Aider CLI"),
            ("goose", "Goose CLI"),
        ];
        let mut found = Vec::new();
        for &(bin, label) in known {
            if let Some(path) = find_executable(bin) {
                found.push(CliAgentInfo {
                    id: format!("{CLI_PREFIX}{bin}"),
                    name: label.to_string(),
                    binary: bin.to_string(),
                    path,
                    sub_model: None,
                });
            }
        }
        // Detect Ollama + any locally pulled models.
        if let Some(ollama_path) = find_executable("ollama") {
            let mut models_added = 0usize;
            if let Ok(out) = std::process::Command::new(&ollama_path).arg("list").output()
                && out.status.success()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines().skip(1) {
                    let Some(model_name) = line.split_whitespace().next() else { continue };
                    if model_name.is_empty() {
                        continue;
                    }
                    found.push(CliAgentInfo {
                        id: format!("{CLI_PREFIX}ollama:{model_name}"),
                        name: format!("Ollama · {model_name}"),
                        binary: "ollama".to_string(),
                        path: ollama_path.clone(),
                        sub_model: Some(model_name.to_string()),
                    });
                    models_added += 1;
                }
            }
            if models_added == 0 {
                found.push(CliAgentInfo {
                    id: format!("{CLI_PREFIX}ollama"),
                    name: "Ollama (Local CLI)".to_string(),
                    binary: "ollama".to_string(),
                    path: ollama_path,
                    sub_model: None,
                });
            }
        }
        found
    }
}

/// Returns cached detected CLI agents (detecting once on first call).
pub fn cli_agents() -> Vec<CliAgentInfo> {
    if let Ok(mut guard) = CLI_AGENTS.lock() {
        if let Some(list) = guard.as_ref() {
            return list.clone();
        }
        let detected = detect_installed_cli_agents();
        *guard = Some(detected.clone());
        return detected;
    }
    Vec::new()
}

/// Re-scans the computer for installed CLI agents and updates the cache.
pub fn refresh_cli_agents() -> Vec<CliAgentInfo> {
    let detected = detect_installed_cli_agents();
    if let Ok(mut guard) = CLI_AGENTS.lock() {
        *guard = Some(detected.clone());
    }
    detected
}

/// Runs a prompt through an installed local CLI agent and returns its plain text output.
pub fn run_cli_agent_blocking(agent_id: &str, prompt: &str) -> Result<String, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (agent_id, prompt);
        return Err("Local CLI agents are not available in WebAssembly.".to_string());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let agents = cli_agents();
        let Some(agent) = agents.iter().find(|a| a.id == agent_id) else {
            return Err(format!("CLI agent `{agent_id}` is not installed on this computer."));
        };
        let mut cmd = std::process::Command::new(&agent.path);
        match agent.binary.as_str() {
            "claude" => {
                cmd.args(["-p", prompt, "--output-format", "text"]);
            }
            "codex" => {
                cmd.args(["exec", prompt]);
            }
            "gemini" => {
                cmd.args(["-p", prompt]);
            }
            "agy" => {
                cmd.args(["-p", prompt]);
            }
            "opencode" => {
                cmd.args(["run", prompt]);
            }
            "aider" => {
                cmd.args(["--message", prompt, "--no-git", "--yes"]);
            }
            "goose" => {
                cmd.args(["run", "--text", prompt]);
            }
            "ollama" => {
                let Some(sub) = agent.sub_model.as_deref() else {
                    return Err("No local Ollama model is pulled yet. Run `ollama pull llama3.2` first.".to_string());
                };
                cmd.args(["run", sub, prompt]);
            }
            _ => {
                cmd.arg(prompt);
            }
        }
        let output = cmd.output().map_err(|e| format!("Failed to run {}: {e}", agent.name))?;
        let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        if !output.status.success() {
            return Err(if !stderr.is_empty() { stderr } else if !stdout.is_empty() { stdout } else { format!("{} exited with status {}", agent.name, output.status) });
        }
        if stdout.is_empty() && !stderr.is_empty() {
            Ok(stderr)
        } else {
            Ok(stdout)
        }
    }
}

/// One model of the OpenRouter catalog.
#[derive(Clone, Debug, PartialEq)]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    /// US dollars per prompt token (0 for free models).
    pub prompt_price: f64,
    /// US dollars per completion token.
    pub completion_price: f64,
    pub context: u64,
    /// Reads images.
    pub vision: bool,
    /// Calls tools (the agent needs this to act).
    pub tools: bool,
    /// Unix time the model was listed.
    pub created: i64,
}

impl ModelInfo {
    pub fn from_json(v: &Value) -> Option<Self> {
        let id = v.get("id")?.as_str()?.to_string();
        let price = |k: &str| v.pointer(&format!("/pricing/{k}")).and_then(|p| p.as_str().and_then(|s| s.parse::<f64>().ok()).or_else(|| p.as_f64())).unwrap_or(-1.0);
        let has = |path: &str, what: &str| v.pointer(path).and_then(Value::as_array).is_some_and(|a| a.iter().any(|x| x.as_str() == Some(what)));
        Some(Self {
            name: v.get("name").and_then(Value::as_str).unwrap_or(&id).to_string(),
            prompt_price: price("prompt"),
            completion_price: price("completion"),
            context: v.get("context_length").and_then(Value::as_u64).unwrap_or(0),
            vision: has("/architecture/input_modalities", "image"),
            tools: has("/supported_parameters", "tools"),
            created: v.get("created").and_then(Value::as_i64).unwrap_or(0),
            id,
        })
    }

    pub fn is_free(&self) -> bool {
        self.prompt_price == 0.0 && self.completion_price == 0.0
    }

    /// "Free" or the prompt price per million tokens.
    pub fn price_label(&self) -> String {
        if self.is_free() {
            "Free".to_string()
        } else if self.prompt_price < 0.0 {
            "Varies".to_string()
        } else {
            let m = self.prompt_price * 1_000_000.0;
            if m < 0.995 { format!("${m:.2}/M") } else { format!("${m:.1}/M") }
        }
    }

    fn blended_price(&self) -> f64 {
        self.prompt_price.max(0.0) * 3.0 + self.completion_price.max(0.0)
    }
}

/// The catalog parsed from an OpenRouter `/models` answer.
pub fn parse_catalog(v: &Value) -> Vec<ModelInfo> {
    let mut list: Vec<ModelInfo> = v.get("data").and_then(Value::as_array).map(|a| a.iter().filter_map(ModelInfo::from_json).collect()).unwrap_or_default();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

static CATALOG: Mutex<Vec<ModelInfo>> = Mutex::new(Vec::new());

/// Keeps the catalog for this run of the app.
pub fn set_catalog(list: Vec<ModelInfo>) {
    if let Ok(mut c) = CATALOG.lock() {
        *c = list;
    }
}

/// The catalog fetched last (empty before the first fetch).
pub fn catalog() -> Vec<ModelInfo> {
    CATALOG.lock().map(|c| c.clone()).unwrap_or_default()
}

/// How demanding a request is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    /// A quick global edit: rotate, brightness, blur…
    Easy,
    /// An ordinary edit, often of one part of the picture.
    Standard,
    /// Design, layout, rebuilding or multi-step work.
    Complex,
}

impl Tier {
    pub fn label(self) -> &'static str {
        match self {
            Tier::Easy => "quick edit",
            Tier::Standard => "standard edit",
            Tier::Complex => "complex job",
        }
    }
}

const COMPLEX_WORDS: &[&str] = &[
    "design", "poster", "recreate", "rebuild", "editable", "layout", "vector", "automate", "batch", "every layer", "all layers", "step by step", "composite", "retouch",
    "mockup", "logo", "banner", "flyer", "template", "multiple", "series", "brochure", "infographic", "illustrat", "restore", "swap", "replace the", "generate",
];
const EASY_WORDS: &[&str] = &[
    "rotate", "flip", "undo", "redo", "brightness", "contrast", "blur", "sharpen", "invert", "grayscale", "greyscale", "black and white", "crop", "resize", "rename",
    "hide", "show", "delete", "saturation", "exposure", "vibrance", "flatten", "duplicate", "merge", "deselect", "select all",
];

/// Sorts `prompt` into a tier by its length and wording.
pub fn classify(prompt: &str) -> Tier {
    let p = prompt.to_lowercase();
    let words = p.split_whitespace().count();
    let complex = COMPLEX_WORDS.iter().filter(|w| p.contains(*w)).count();
    let easy = EASY_WORDS.iter().filter(|w| p.contains(*w)).count();
    let steps = p.matches(" then ").count() + p.matches(" and ").count();
    let score = complex * 2 + usize::from(words > 40) * 2 + usize::from(words > 22) + usize::from(steps >= 2);
    if score >= 3 {
        Tier::Complex
    } else if easy > 0 && score == 0 && words <= 10 && !p.contains(" of the ") && !p.contains(" on the ") {
        Tier::Easy
    } else {
        Tier::Standard
    }
}

/// How capable a model family is for agent work (0–10), judged from its id.
fn quality(id: &str) -> u8 {
    let id = id.to_lowercase();
    let small = ["mini", "nano", "lite", "small", "tiny", "8b", "7b", "3b", "1b", "haiku"].iter().any(|s| id.contains(s));
    if id.contains("claude") {
        return if id.contains("opus") {
            10
        } else if id.contains("sonnet") {
            9
        } else {
            7
        };
    }
    if id.contains("gemini") {
        return if id.contains("pro") {
            9
        } else if id.contains("lite") {
            5
        } else if id.contains("flash") {
            7
        } else {
            5
        };
    }
    if id.starts_with("openai/") {
        return if id.contains("gpt-5") && !small {
            9
        } else if (id.contains("gpt-4.1") || id.contains("gpt-4o")) && !small {
            7
        } else if id.contains("/o3") || id.contains("/o4") {
            8
        } else if small {
            6
        } else {
            5
        };
    }
    if id.contains("grok") {
        return if small { 6 } else { 8 };
    }
    if id.contains("qwen") && id.contains("vl") || id.contains("llama-4") || id.contains("mistral-medium") || id.contains("pixtral-large") {
        return 6;
    }
    if small { 4 } else { 5 }
}

/// Filters `catalog` to ONLY models that are currently available and capable of acting as an agent.
/// Excludes chat-only models (no tool calling), models without active pricing/endpoints, meta-routers,
/// models that failed as unavailable in this session, and (when `require_vision` is true) text-only models.
pub fn available_models(catalog: &[ModelInfo], require_vision: bool) -> Vec<&ModelInfo> {
    catalog
        .iter()
        .filter(|m| {
            m.tools
                && (!require_vision || m.vision)
                && m.prompt_price >= 0.0
                && m.completion_price >= 0.0
                && !m.id.starts_with("openrouter/")
                && !is_unavailable(&m.id)
        })
        .collect()
}

/// Model ids to try, best first, for a request of `tier` (`vision`: the request carries an image).
pub fn candidates(catalog: &[ModelInfo], tier: Tier, vision: bool) -> Vec<String> {
    let usable = available_models(catalog, vision);
    if usable.is_empty() {
        return FALLBACK.iter().filter(|id| !is_unavailable(id)).map(|s| (*s).to_string()).collect();
    }
    let pick = |min_q: u8, max_price_per_m: f64, by_quality: bool, paid_only: bool| -> Vec<String> {
        let mut list: Vec<&&ModelInfo> =
            usable.iter().filter(|m| quality(&m.id) >= min_q && m.prompt_price * 1_000_000.0 <= max_price_per_m && !(paid_only && m.is_free())).collect();
        if by_quality {
            list.sort_by(|a, b| quality(&b.id).cmp(&quality(&a.id)).then(b.created.cmp(&a.created)));
        } else {
            list.sort_by(|a, b| a.blended_price().total_cmp(&b.blended_price()).then(quality(&b.id).cmp(&quality(&a.id))).then(b.created.cmp(&a.created)));
        }
        list.into_iter().map(|m| m.id.clone()).collect()
    };
    let mut out: Vec<String> = match tier {
        Tier::Easy => pick(5, 2.0, false, false).into_iter().take(3).chain(pick(7, 5.0, false, true).into_iter().take(1)).collect(),
        Tier::Standard => pick(7, 6.0, false, true).into_iter().take(3).chain(pick(9, 20.0, true, true).into_iter().take(1)).collect(),
        Tier::Complex => pick(8, 30.0, true, true).into_iter().take(3).chain(pick(7, 6.0, false, true).into_iter().take(1)).collect(),
    };
    let mut seen = std::collections::HashSet::new();
    out.retain(|id| seen.insert(id.clone()));
    if out.is_empty() {
        out = usable.iter().take(3).map(|m| m.id.clone()).collect();
    }
    out
}

/// Tried when the catalog could not be read.
const FALLBACK: &[&str] = &["anthropic/claude-sonnet-4.5", "openai/gpt-4.1", "google/gemini-2.5-pro", "anthropic/claude-sonnet-4"];

/// Whether an OpenRouter error means "try another model" rather than "this request is wrong".
pub fn try_another_model(error: &str) -> bool {
    let e = error.to_lowercase();
    [
        "no endpoints", "not a valid model", "no provider", "not available", "is not supported", "does not support", "support image", "support tool", "not found",
        "rate limit", "rate-limit", "429", "503", "502", "overloaded", "no allowed providers", "deprecated", "unavailable", "timed out", "timeout",
    ]
    .iter()
    .any(|k| e.contains(k))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn model(id: &str, price: f64, vision: bool, tools: bool) -> ModelInfo {
        ModelInfo { id: id.into(), name: id.into(), prompt_price: price, completion_price: price * 4.0, context: 128_000, vision, tools, created: 0 }
    }

    /// A design job goes to a stronger model than a one-word global edit, and an image request never goes to a model
    /// that cannot read images or call tools.
    #[test]
    fn harder_requests_get_stronger_capable_models() {
        let cat = vec![
            model("google/gemini-flash-lite", 0.0000001, true, true),
            model("anthropic/claude-opus-9", 0.000015, true, true),
            model("openai/gpt-text-only", 0.0000001, false, true),
            model("meta/no-tools", 0.0, true, false),
            model("anthropic/claude-sonnet-9", 0.000003, true, true),
        ];
        let easy = candidates(&cat, classify("rotate"), true);
        let hard = candidates(&cat, classify("Recreate this poster as an editable design with the same layout"), true);
        assert!(quality(&hard[0]) > quality(&easy[0]));
        for id in easy.iter().chain(&hard) {
            assert!(id != "openai/gpt-text-only" && id != "meta/no-tools");
        }
    }

    #[test]
    fn reads_openrouter_catalog_entries() {
        let v = json!({"data": [{"id": "x/y", "name": "Y", "pricing": {"prompt": "0.000001", "completion": "0.000002"}, "architecture": {"input_modalities": ["text", "image"]}, "supported_parameters": ["tools"]}]});
        let cat = parse_catalog(&v);
        assert!(cat[0].vision && cat[0].tools && !cat[0].is_free());
    }
}
