//! Thin wrapper over the HuggingFace `tokenizers` crate that exposes exactly the
//! three operations the algorithm needs, matching the Python transformers calls:
//!
//!   * `tokenize(text)`                -> subword tokens, no special tokens
//!   * `encode(text)`                  -> ids/mask/type-ids/tokens/special-mask
//!   * `convert_tokens_to_string(...)` -> decoder join (WordPiece / Metaspace)

use anyhow::{anyhow, Context, Result};
use tokenizers::tokenizer::{Decoder, Tokenizer as HfTokenizer};
use tokenizers::utils::truncation::{TruncationDirection, TruncationParams, TruncationStrategy};

const MAX_SEQ_LEN: usize = 512;

pub struct Tokenizer {
    inner: HfTokenizer,
}

/// One encoded sequence (with special tokens added), ready for the ONNX model.
pub struct Encoded {
    pub ids: Vec<i64>,
    pub attention_mask: Vec<i64>,
    pub type_ids: Vec<i64>,
    pub tokens: Vec<String>,
    pub special_tokens_mask: Vec<bool>,
}

impl Tokenizer {
    pub fn from_file(path: &std::path::Path) -> Result<Self> {
        let mut inner = HfTokenizer::from_file(path)
            .map_err(|e| anyhow!("load tokenizer.json ({}): {e}", path.display()))?;
        // Mirror `tokenizer(text, truncation=True, max_length=512)`.
        inner
            .with_truncation(Some(TruncationParams {
                max_length: MAX_SEQ_LEN,
                strategy: TruncationStrategy::LongestFirst,
                stride: 0,
                direction: TruncationDirection::Right,
            }))
            .map_err(|e| anyhow!("configure truncation: {e}"))?;
        Ok(Self { inner })
    }

    /// `tokenizer.tokenize(text)` — subword tokens with no special tokens added.
    pub fn tokenize(&self, text: &str) -> Result<Vec<String>> {
        let enc = self
            .inner
            .encode(text, false)
            .map_err(|e| anyhow!("tokenize: {e}"))?;
        Ok(enc.get_tokens().to_vec())
    }

    /// `tokenizer(text, return_tensors=..., truncation=True, max_length=512)`.
    pub fn encode(&self, text: &str) -> Result<Encoded> {
        let enc = self
            .inner
            .encode(text, true)
            .map_err(|e| anyhow!("encode: {e}"))?;
        let ids = enc.get_ids().iter().map(|&i| i as i64).collect();
        let attention_mask = enc.get_attention_mask().iter().map(|&i| i as i64).collect();
        let type_ids = enc.get_type_ids().iter().map(|&i| i as i64).collect();
        let tokens = enc.get_tokens().to_vec();
        let special_tokens_mask = enc
            .get_special_tokens_mask()
            .iter()
            .map(|&i| i == 1)
            .collect();
        Ok(Encoded {
            ids,
            attention_mask,
            type_ids,
            tokens,
            special_tokens_mask,
        })
    }

    /// `tokenizer.convert_tokens_to_string(tokens)` via the model's decoder
    /// (WordPiece for BERT, Metaspace for XLM-RoBERTa), which also applies the
    /// `clean_up_tokenization_spaces` punctuation fixes.
    pub fn convert_tokens_to_string(&self, tokens: &[String]) -> Result<String> {
        let decoder = self
            .inner
            .get_decoder()
            .context("tokenizer has no decoder")?;
        decoder
            .decode(tokens.to_vec())
            .map_err(|e| anyhow!("decode tokens: {e}"))
    }
}
