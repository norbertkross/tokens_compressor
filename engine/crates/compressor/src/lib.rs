//! Pure-Rust LLMLingua-2 prompt compressor.
//!
//! Loads an exported model directory (`tokenizer.json`, `model.int8.onnx` or
//! `model.onnx`, `export_meta.json`) and compresses prompts with no Python,
//! torch, or onnxruntime-python required at runtime. The selection algorithm is
//! a verbatim port of LLMLingua-2's `__compress` (see `algorithm.rs`).

mod algorithm;
mod chunk;
mod download;
mod engine;
mod model;
pub mod registry;
mod setup;
mod tokenizer;

pub use download::{DownloadManager, DownloadState};
pub use engine::Engine;
pub use registry::{
    download_root, is_available, model_base_url, model_dir, model_info, ModelInfo,
    DEFAULT_MODEL_BASE_URL, DEFAULT_MODEL_ID, MODELS,
};
pub use setup::{default_setup_model, model_install_dir, model_missing_message, setup_model};

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use anyhow::{anyhow, Context, Result};
use serde::Deserialize;
use tiktoken_rs::{cl100k_base, CoreBPE};

use algorithm::{compress_chunk, ActiveToken, DEFAULT_FORCE_TOKENS};
use chunk::chunk_context;
use model::Model;
use tokenizer::Tokenizer;

pub use tc_core::{CompressionResult, DiffOp, DiffType, TokenStats, DEFAULT_ENCODING};

/// Provenance written alongside the ONNX model by `scripts/export_onnx.py`.
#[derive(Debug, Clone, Deserialize)]
pub struct ExportMeta {
    pub model_id: String,
    pub repo: String,
    #[serde(default)]
    pub inputs: Vec<String>,
    #[serde(default = "default_keep_index")]
    pub keep_label_index: usize,
}

fn default_keep_index() -> usize {
    1
}

/// cl100k_base (GPT-3.5/4) encoder — the "oai tokenizer" LLMLingua-2 uses to
/// weight its percentile threshold. Distinct from the o200k headline counts.
fn oai_encoder() -> &'static CoreBPE {
    static ENC: OnceLock<CoreBPE> = OnceLock::new();
    ENC.get_or_init(|| cl100k_base().expect("load cl100k_base"))
}

/// A loaded model ready to compress prompts. `Send + Sync` (inference is guarded
/// by an internal mutex), so it can back the HTTP server, MCP server, and CLI.
pub struct Compressor {
    tokenizer: Tokenizer,
    model: Model,
    model_name: String,
    encoding: &'static str,
}

impl Compressor {
    /// Load from a model directory containing `tokenizer.json`, an ONNX model
    /// (`model.int8.onnx` preferred, else `model.onnx`), and `export_meta.json`.
    pub fn load(model_dir: impl AsRef<Path>) -> Result<Self> {
        let dir = model_dir.as_ref();
        let meta_path = dir.join("export_meta.json");
        let meta: ExportMeta = serde_json::from_slice(
            &std::fs::read(&meta_path).with_context(|| format!("read {}", meta_path.display()))?,
        )
        .with_context(|| format!("parse {}", meta_path.display()))?;

        let tokenizer = Tokenizer::from_file(&dir.join("tokenizer.json"))?;
        let onnx_path = pick_onnx(dir)?;
        let model = Model::load(&onnx_path, meta.keep_label_index)?;

        Ok(Self {
            tokenizer,
            model,
            model_name: meta.repo,
            encoding: DEFAULT_ENCODING,
        })
    }

    pub fn model_name(&self) -> &str {
        &self.model_name
    }

    /// Compress `text`. Either `rate` (fraction of tokens to keep) or
    /// `target_tokens` (aim for this many tokens; overrides `rate`) drives
    /// aggressiveness. `force_tokens` defaults to the punctuation set.
    pub fn compress(
        &self,
        text: &str,
        rate: f64,
        target_tokens: Option<i64>,
        force_tokens: Option<&[String]>,
        force_digits: bool,
    ) -> Result<CompressionResult> {
        if text.trim().is_empty() {
            return Ok(CompressionResult::build(
                text,
                text,
                Some(rate),
                target_tokens,
                self.encoding,
            ));
        }

        let default_force: Vec<String> =
            DEFAULT_FORCE_TOKENS.iter().map(|s| s.to_string()).collect();
        let force_tokens: &[String] = force_tokens.unwrap_or(&default_force);

        let oai = oai_encoder();
        let oai_len = |w: &str| oai.encode_ordinary(w).len();

        // Map target_tokens -> rate using the cl100k token count of the input.
        let eff_rate = match target_tokens {
            Some(t) if t > 0 => {
                let n_original = oai.encode_ordinary(text).len().max(1);
                (t as f64 / n_original as f64).min(1.0)
            }
            _ => rate,
        };

        let compressed = if eff_rate >= 1.0 {
            // reduce_rate <= 0: keep everything.
            text.to_string()
        } else {
            let chunks = chunk_context(&self.tokenizer, text)?;
            let mut parts: Vec<String> = Vec::with_capacity(chunks.len());
            for chunk in &chunks {
                let enc = self.tokenizer.encode(chunk)?;
                let probs = self.model.keep_probs(&enc)?;
                if probs.len() != enc.ids.len() {
                    return Err(anyhow!(
                        "probs/token length mismatch ({} vs {})",
                        probs.len(),
                        enc.ids.len()
                    ));
                }
                let active: Vec<ActiveToken> = (0..enc.ids.len())
                    .filter(|&i| enc.attention_mask[i] == 1)
                    .map(|i| ActiveToken {
                        token: enc.tokens[i].clone(),
                        prob: probs[i],
                        is_special: enc.special_tokens_mask[i],
                    })
                    .collect();
                let keep_str = compress_chunk(
                    &active,
                    &self.tokenizer,
                    &self.model_name,
                    eff_rate,
                    force_tokens,
                    force_digits,
                    true, // drop_consecutive
                    &oai_len,
                )?;
                parts.push(keep_str);
            }
            parts.join("")
        };

        Ok(CompressionResult::build(
            text,
            &compressed,
            Some(rate),
            target_tokens,
            self.encoding,
        ))
    }
}

fn pick_onnx(dir: &Path) -> Result<PathBuf> {
    let int8 = dir.join("model.int8.onnx");
    if int8.exists() {
        return Ok(int8);
    }
    let fp32 = dir.join("model.onnx");
    if fp32.exists() {
        return Ok(fp32);
    }
    Err(anyhow!(
        "no ONNX model found in {} (expected model.int8.onnx or model.onnx)",
        dir.display()
    ))
}
