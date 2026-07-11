//! Shared types, word-level diff, and token counting for TokensCompressor.
//!
//! These mirror the Python `prompt_compressor.models`, `.diffing`, and `.tokens`
//! modules so the HTTP/MCP/CLI surfaces emit byte-identical JSON.

use serde::{Deserialize, Serialize};

pub mod diff;
pub mod history;
pub mod policy;
pub mod tokens;

pub use diff::word_diff;
pub use history::{
    append_stats_history, clear_stats_history, compute_stats_summary, load_stats_history, sources,
    stats_history_path, ModelStats, SourceStats, StatsHistoryEntry, StatsSummary,
    MAX_HISTORY_ENTRIES,
};
pub use policy::{
    should_compress, COMPRESS_GUIDANCE, COMPRESS_SESSION_HINT, MIN_COMPRESS_CHARS,
    MIN_COMPRESS_TOKENS, MIN_COMPRESS_TOKENS_HINT, REPLY_STYLE_HINT,
};
pub use tokens::{count_tokens, count_words, stats_for, DEFAULT_ENCODING};

/// A single word-level diff segment between the original and compressed text.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum DiffType {
    Equal,
    Delete,
    Insert,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DiffOp {
    #[serde(rename = "type")]
    pub kind: DiffType,
    pub text: String,
}

impl DiffOp {
    pub fn new(kind: DiffType, text: impl Into<String>) -> Self {
        Self {
            kind,
            text: text.into(),
        }
    }
}

/// Counts for a single piece of text, using the target-LLM tokenizer.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct TokenStats {
    pub characters: usize,
    pub words: usize,
    pub tokens: usize,
}

/// Full compression result shared by the server, MCP server, and CLI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompressionResult {
    pub original_text: String,
    pub compressed_text: String,
    pub original: TokenStats,
    pub compressed: TokenStats,
    pub tokens_saved: usize,
    pub tokens_saved_ratio: f64,
    pub requested_rate: Option<f64>,
    pub target_tokens: Option<i64>,
    pub encoding: String,
    pub diff: Vec<DiffOp>,
}

impl CompressionResult {
    /// Build a result (stats + diff) from an original/compressed text pair.
    pub fn build(
        original: &str,
        compressed: &str,
        requested_rate: Option<f64>,
        target_tokens: Option<i64>,
        encoding: &str,
    ) -> Self {
        let orig = stats_for(original, encoding);
        let comp = stats_for(compressed, encoding);
        let saved = orig.tokens.saturating_sub(comp.tokens);
        let ratio = if orig.tokens > 0 {
            (saved as f64 / orig.tokens as f64 * 10_000.0).round() / 10_000.0
        } else {
            0.0
        };
        Self {
            original_text: original.to_string(),
            compressed_text: compressed.to_string(),
            original: orig,
            compressed: comp,
            tokens_saved: saved,
            tokens_saved_ratio: ratio,
            requested_rate,
            target_tokens,
            encoding: encoding.to_string(),
            diff: word_diff(original, compressed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diffop_serializes_with_type_field() {
        let op = DiffOp::new(DiffType::Delete, "hello");
        let json = serde_json::to_string(&op).unwrap();
        assert_eq!(json, r#"{"type":"delete","text":"hello"}"#);
    }

    #[test]
    fn empty_result_has_zero_savings() {
        let r = CompressionResult::build("", "", Some(0.5), None, DEFAULT_ENCODING);
        assert_eq!(r.tokens_saved, 0);
        assert_eq!(r.tokens_saved_ratio, 0.0);
    }

    #[test]
    fn result_reports_savings() {
        let original = "please kindly summarize the following document for me";
        let compressed = "summarize document";
        let r = CompressionResult::build(original, compressed, Some(0.4), None, DEFAULT_ENCODING);
        assert!(r.compressed.tokens < r.original.tokens);
        assert!(r.tokens_saved > 0);
        assert!(r.tokens_saved_ratio > 0.0 && r.tokens_saved_ratio <= 1.0);
        // Diff must reconstruct the original when equal+delete segments are joined.
        let reconstructed: String = r
            .diff
            .iter()
            .filter(|d| d.kind != DiffType::Insert)
            .map(|d| d.text.clone())
            .collect();
        assert_eq!(reconstructed, original);
    }
}
