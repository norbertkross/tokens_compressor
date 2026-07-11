//! Curated model registry + local model-directory resolution.
//!
//! Mirrors `src/prompt_compressor/model_registry.py`. The default model
//! (`bert-base-multilingual`, int8) is bundled with the terminal app;
//! others can be downloaded on demand (see `download.rs`).

use std::path::{Path, PathBuf};

/// A curated LLMLingua-2 compressor.
#[derive(Debug, Clone)]
pub struct ModelInfo {
    pub id: &'static str,
    /// Original HF repo (provenance only — runtime uses the exported ONNX).
    pub repo: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    /// Approximate on-disk size of the int8 export, for progress UIs.
    pub approx_bytes: u64,
    /// True if shipped inside the app bundle (no download required).
    pub bundled: bool,
}

pub const DEFAULT_MODEL_ID: &str = "bert-base-multilingual";

/// Default HTTPS base for on-demand model downloads (`<base>/<model_id>/<file>`).
/// Hosted on Hugging Face Buckets; override with `TC_MODEL_BASE_URL`.
pub const DEFAULT_MODEL_BASE_URL: &str =
    "https://huggingface.co/buckets/norbertaberor/tokens-compressor/resolve";

/// Resolve the model download base URL: `TC_MODEL_BASE_URL` env, else [`DEFAULT_MODEL_BASE_URL`].
pub fn model_base_url() -> String {
    match std::env::var("TC_MODEL_BASE_URL") {
        Ok(b) if !b.is_empty() => b.trim_end_matches('/').to_string(),
        _ => DEFAULT_MODEL_BASE_URL.to_string(),
    }
}

pub static MODELS: &[ModelInfo] = &[
    ModelInfo {
        id: "bert-base-multilingual",
        repo: "microsoft/llmlingua-2-bert-base-multilingual-cased-meetingbank",
        label: "BERT Base Multilingual",
        description: "Smaller and faster. Good default for most prompts.",
        approx_bytes: 178_000_000,
        bundled: true,
    },
    ModelInfo {
        id: "xlm-roberta-large",
        repo: "microsoft/llmlingua-2-xlm-roberta-large-meetingbank",
        label: "XLM-RoBERTa Large",
        description: "Highest quality compression. Larger download.",
        approx_bytes: 560_000_000,
        bundled: false,
    },
];

pub fn model_info(id: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().find(|m| m.id == id)
}

pub fn model_by_repo(repo: &str) -> Option<&'static ModelInfo> {
    MODELS.iter().find(|m| m.repo == repo)
}

/// Files that constitute a usable model directory.
fn has_model_files(dir: &Path) -> bool {
    dir.join("export_meta.json").is_file()
        && dir.join("tokenizer.json").is_file()
        && (dir.join("model.int8.onnx").is_file() || dir.join("model.onnx").is_file())
}

/// Directory where downloaded models are written (writable, per-user).
pub fn download_root() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("TokensCompressor").join("models"))
}

/// Models directory shipped next to the CLI binary (`<exe_dir>/models`).
fn bundle_root() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let models = exe.parent()?.join("models");
    if models.is_dir() {
        return Some(models);
    }
    None
}

/// Well-known install locations for curl-installed terminal bundles.
fn known_install_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Some(home) = dirs::home_dir() {
        roots.push(home.join(".local/share/tokens-compress/models"));
        roots.push(home.join("AppData/Local/tokens-compress/models"));
    }
    roots
}

/// Search roots for model directories, in priority order:
///   1. `$TC_MODELS_DIR` (explicit override, e.g. dev `models_onnx/`)
///   2. `<exe_dir>/models` (terminal curl install bundle)
///   3. well-known curl install dirs (`~/.local/share/tokens-compress/models`, etc.)
///   4. the per-user download directory
///   5. `./models_onnx` (dev convenience)
fn search_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(d) = std::env::var("TC_MODELS_DIR") {
        if !d.is_empty() {
            roots.push(PathBuf::from(d));
        }
    }
    if let Some(d) = bundle_root() {
        roots.push(d);
    }
    roots.extend(known_install_roots());
    if let Some(d) = download_root() {
        roots.push(d);
    }
    roots.push(PathBuf::from("models_onnx"));
    roots
}

/// Resolve an available model directory for `id`, or `None` if not present.
pub fn model_dir(id: &str) -> Option<PathBuf> {
    for root in search_roots() {
        let p = root.join(id);
        if has_model_files(&p) {
            return Some(p);
        }
    }
    None
}

/// Whether the model's files are present locally (bundled or downloaded).
pub fn is_available(id: &str) -> bool {
    model_dir(id).is_some()
}
