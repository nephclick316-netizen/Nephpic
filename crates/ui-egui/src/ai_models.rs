//! The OpenRouter model catalog and the agent's automatic model choice.
//!
//! The catalog comes live from OpenRouter (`/api/v1/models`): each model's price, whether it reads images and whether
//! it calls tools. In Auto mode every request is sorted into a tier (a quick global edit, an ordinary edit, a design
//! or multi-step job) and sent to the cheapest capable model of that tier; a model OpenRouter no longer serves, that
//! is rate-limited or refuses images or tools is skipped for the next candidate.

use std::sync::Mutex;

use serde_json::Value;

/// The model setting that lets the agent choose.
pub const AUTO: &str = "auto";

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

/// Model ids to try, best first, for a request of `tier` (`vision`: the request carries an image).
pub fn candidates(catalog: &[ModelInfo], tier: Tier, vision: bool) -> Vec<String> {
    let usable: Vec<&ModelInfo> =
        catalog.iter().filter(|m| m.tools && (!vision || m.vision) && m.prompt_price >= 0.0 && m.completion_price >= 0.0 && !m.id.starts_with("openrouter/")).collect();
    if usable.is_empty() {
        return FALLBACK.iter().map(|s| (*s).to_string()).collect();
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
