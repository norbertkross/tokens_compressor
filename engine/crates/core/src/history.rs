//! Persistent stats history for CLI, MCP, TUI, and proxy compressions.
//!
//! Stored at `{data_dir}/TokensCompressor/stats_history.json` (override with
//! `TC_STATS_HISTORY_FILE`).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::CompressionResult;

pub const MAX_HISTORY_ENTRIES: usize = 500;

/// Well-known `source` values written into [`StatsHistoryEntry`].
pub mod sources {
    pub const CLI: &str = "cli";
    pub const MCP: &str = "mcp";
    pub const TUI: &str = "tui";
    pub const PROXY: &str = "proxy";
}

/// One recorded compression run (stats only — no prompt text).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StatsHistoryEntry {
    pub id: String,
    pub timestamp: u64,
    /// Origin of the run: `cli`, `mcp`, `tui`, or `proxy`.
    pub source: String,
    pub model_id: String,
    pub model_name: String,
    pub requested_rate: Option<f64>,
    pub target_tokens: Option<i64>,
    pub original_tokens: usize,
    pub compressed_tokens: usize,
    pub tokens_saved: usize,
    pub tokens_saved_ratio: f64,
    pub encoding: String,
}

impl StatsHistoryEntry {
    pub fn from_result(
        result: &CompressionResult,
        source: impl Into<String>,
        model_id: impl Into<String>,
        model_name: impl Into<String>,
    ) -> Self {
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        Self {
            id: timestamp.to_string(),
            timestamp,
            source: source.into(),
            model_id: model_id.into(),
            model_name: model_name.into(),
            requested_rate: result.requested_rate,
            target_tokens: result.target_tokens,
            original_tokens: result.original.tokens,
            compressed_tokens: result.compressed.tokens,
            tokens_saved: result.tokens_saved,
            tokens_saved_ratio: result.tokens_saved_ratio,
            encoding: result.encoding.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ModelStats {
    pub count: usize,
    pub tokens_saved: usize,
}

/// Per-source rollup (same shape as [`ModelStats`]).
pub type SourceStats = ModelStats;

/// Aggregate KPIs computed from the history file.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct StatsSummary {
    pub compressions: usize,
    pub avg_tokens_saved_ratio: f64,
    pub total_tokens_saved: usize,
    pub total_original_tokens: usize,
    pub total_compressed_tokens: usize,
    pub by_model: HashMap<String, ModelStats>,
    pub by_source: HashMap<String, SourceStats>,
}

pub fn data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|d| d.join("TokensCompressor"))
}

pub fn stats_history_path() -> Option<PathBuf> {
    std::env::var("TC_STATS_HISTORY_FILE")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .or_else(|| data_dir().map(|d| d.join("stats_history.json")))
}

pub fn load_stats_history() -> io::Result<Vec<StatsHistoryEntry>> {
    let Some(path) = stats_history_path() else {
        return Ok(Vec::new());
    };
    load_stats_history_from_path(&path)
}

fn load_stats_history_from_path(path: &Path) -> io::Result<Vec<StatsHistoryEntry>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(path)?;
    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }
    serde_json::from_str(&raw).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

pub fn append_stats_history(entry: StatsHistoryEntry) -> io::Result<()> {
    let Some(path) = stats_history_path() else {
        return Err(io::Error::new(
            io::ErrorKind::NotFound,
            "could not resolve stats history path (no data directory)",
        ));
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let mut entries = load_stats_history_from_path(&path).unwrap_or_default();
    entries.insert(0, entry);
    entries.truncate(MAX_HISTORY_ENTRIES);

    let json = serde_json::to_string_pretty(&entries)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, json)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}

pub fn clear_stats_history() -> io::Result<()> {
    let Some(path) = stats_history_path() else {
        return Ok(());
    };
    if path.is_file() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

pub fn compute_stats_summary(entries: &[StatsHistoryEntry]) -> StatsSummary {
    let compressions = entries.len();
    let total_tokens_saved: usize = entries.iter().map(|e| e.tokens_saved).sum();
    let total_original_tokens: usize = entries.iter().map(|e| e.original_tokens).sum();
    let total_compressed_tokens: usize = entries.iter().map(|e| e.compressed_tokens).sum();
    let avg_tokens_saved_ratio = if compressions == 0 {
        0.0
    } else {
        entries.iter().map(|e| e.tokens_saved_ratio).sum::<f64>() / compressions as f64
    };

    let mut by_model: HashMap<String, ModelStats> = HashMap::new();
    let mut by_source: HashMap<String, SourceStats> = HashMap::new();
    for entry in entries {
        let model_key = if entry.model_name.is_empty() {
            entry.model_id.clone()
        } else {
            entry.model_name.clone()
        };
        let model_stats = by_model.entry(model_key).or_insert(ModelStats {
            count: 0,
            tokens_saved: 0,
        });
        model_stats.count += 1;
        model_stats.tokens_saved += entry.tokens_saved;

        let source_key = if entry.source.is_empty() {
            "unknown".to_string()
        } else {
            entry.source.clone()
        };
        let source_stats = by_source.entry(source_key).or_insert(SourceStats {
            count: 0,
            tokens_saved: 0,
        });
        source_stats.count += 1;
        source_stats.tokens_saved += entry.tokens_saved;
    }

    StatsSummary {
        compressions,
        avg_tokens_saved_ratio,
        total_tokens_saved,
        total_original_tokens,
        total_compressed_tokens,
        by_model,
        by_source,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::DEFAULT_ENCODING;

    fn sample_result() -> CompressionResult {
        CompressionResult::build(
            "please summarize this document",
            "summarize document",
            Some(0.5),
            None,
            DEFAULT_ENCODING,
        )
    }

    #[test]
    fn entry_from_result_copies_stats() {
        let result = sample_result();
        let entry = StatsHistoryEntry::from_result(
            &result,
            sources::MCP,
            "bert-base-multilingual",
            "BERT Base Multilingual",
        );
        assert_eq!(entry.source, "mcp");
        assert_eq!(entry.original_tokens, result.original.tokens);
        assert_eq!(entry.compressed_tokens, result.compressed.tokens);
        assert_eq!(entry.tokens_saved, result.tokens_saved);
    }

    #[test]
    fn summary_empty_history() {
        let summary = compute_stats_summary(&[]);
        assert_eq!(summary.compressions, 0);
        assert_eq!(summary.total_tokens_saved, 0);
        assert!(summary.by_source.is_empty());
    }

    #[test]
    fn summary_aggregates_entries() {
        let result = sample_result();
        let entry = StatsHistoryEntry::from_result(
            &result,
            sources::CLI,
            "bert-base-multilingual",
            "BERT Base Multilingual",
        );
        let summary = compute_stats_summary(&[entry]);
        assert_eq!(summary.compressions, 1);
        assert_eq!(summary.total_tokens_saved, result.tokens_saved);
        assert!(summary.by_model.contains_key("BERT Base Multilingual"));
        assert_eq!(summary.by_source.get("cli").map(|s| s.count), Some(1));
    }

    #[test]
    fn summary_groups_by_source() {
        let result = sample_result();
        let entries = vec![
            StatsHistoryEntry::from_result(&result, sources::PROXY, "m", "M"),
            StatsHistoryEntry::from_result(&result, sources::MCP, "m", "M"),
            StatsHistoryEntry::from_result(&result, sources::PROXY, "m", "M"),
        ];
        let summary = compute_stats_summary(&entries);
        assert_eq!(summary.by_source.get("proxy").map(|s| s.count), Some(2));
        assert_eq!(summary.by_source.get("mcp").map(|s| s.count), Some(1));
    }

    #[test]
    fn history_cap_is_500() {
        assert_eq!(MAX_HISTORY_ENTRIES, 500);
    }

    #[test]
    fn round_trip_json() {
        let entry = StatsHistoryEntry::from_result(
            &sample_result(),
            sources::MCP,
            "bert-base-multilingual",
            "BERT Base Multilingual",
        );
        let json = serde_json::to_string(&vec![entry.clone()]).unwrap();
        let loaded: Vec<StatsHistoryEntry> = serde_json::from_str(&json).unwrap();
        assert_eq!(loaded, vec![entry]);
    }
}
