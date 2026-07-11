//! CLI commands for reading stats history.

use anyhow::Result;
use tc_core::{clear_stats_history, compute_stats_summary, load_stats_history, StatsHistoryEntry};

fn format_timestamp(ms: u64) -> String {
    let secs = ms / 1000;
    let (y, m, d) = civil_from_days(secs / 86_400);
    let time = secs % 86_400;
    let hour = time / 3600;
    let minute = (time % 3600) / 60;
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{minute:02}")
}

/// UTC civil date from days since 1970-01-01 (Howard Hinnant algorithm).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

pub fn run_history(limit: usize, json: bool, clear: bool) -> Result<()> {
    if clear {
        clear_stats_history()?;
        eprintln!("Stats history cleared.");
        return Ok(());
    }

    let entries = load_stats_history()?;
    if entries.is_empty() {
        if json {
            println!("[]");
        } else {
            eprintln!("No stats history yet. Run compressions via the CLI, MCP, TUI, or proxy.");
        }
        return Ok(());
    }

    let shown: Vec<_> = entries.into_iter().take(limit).collect();

    if json {
        println!("{}", serde_json::to_string_pretty(&shown)?);
        return Ok(());
    }

    let path = tc_core::stats_history_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(unknown)".to_string());
    eprintln!("Stats history ({path}):\n");
    eprintln!(
        "{:<19} {:<6} {:<24} {:>8} {:>8} {:>7}",
        "time", "src", "model", "orig", "comp", "saved"
    );
    eprintln!("{}", "-".repeat(79));

    for entry in &shown {
        print_entry_row(entry);
    }

    Ok(())
}

fn print_entry_row(entry: &StatsHistoryEntry) {
    let pct = entry.tokens_saved_ratio * 100.0;
    eprintln!(
        "{:<19} {:<6} {:<24} {:>8} {:>8} {:>6.1}%",
        format_timestamp(entry.timestamp),
        entry.source,
        truncate(&entry.model_name, 24),
        entry.original_tokens,
        entry.compressed_tokens,
        pct,
    );
}

pub fn run_stats(json: bool) -> Result<()> {
    let entries = load_stats_history()?;
    let summary = compute_stats_summary(&entries);

    if summary.compressions == 0 {
        if json {
            println!("{}", serde_json::to_string_pretty(&summary)?);
        } else {
            eprintln!("No stats history yet. Run compressions via the CLI, MCP, TUI, or proxy.");
        }
        return Ok(());
    }

    if json {
        println!("{}", serde_json::to_string_pretty(&summary)?);
        return Ok(());
    }

    let path = tc_core::stats_history_path()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "(unknown)".to_string());
    let avg_pct = summary.avg_tokens_saved_ratio * 100.0;

    eprintln!("Aggregate stats ({path}):\n");
    eprintln!("  compressions:       {}", summary.compressions);
    eprintln!("  avg tokens saved:   {avg_pct:.1}%");
    eprintln!("  total tokens saved: {}", summary.total_tokens_saved);
    eprintln!("  total tokens in:    {}", summary.total_original_tokens);
    eprintln!("  total tokens out:   {}", summary.total_compressed_tokens);

    if !summary.by_source.is_empty() {
        eprintln!("\n  by source:");
        let mut rows: Vec<_> = summary.by_source.iter().collect();
        rows.sort_by_key(|b| std::cmp::Reverse(b.1.count));
        for (source, stats) in rows {
            eprintln!(
                "    {source}: {} runs, {} tokens saved",
                stats.count, stats.tokens_saved
            );
        }
    }

    if !summary.by_model.is_empty() {
        eprintln!("\n  by model:");
        let mut rows: Vec<_> = summary.by_model.iter().collect();
        rows.sort_by_key(|b| std::cmp::Reverse(b.1.count));
        for (model, stats) in rows {
            eprintln!(
                "    {model}: {} runs, {} tokens saved",
                stats.count, stats.tokens_saved
            );
        }
    }

    Ok(())
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
}

pub fn save_compression_stats(
    result: &tc_core::CompressionResult,
    source: &str,
    model_id: &str,
    model_name: &str,
) {
    let entry = StatsHistoryEntry::from_result(result, source, model_id, model_name);
    if let Err(e) = tc_core::append_stats_history(entry) {
        eprintln!("warning: failed to save stats history: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_long_model_name() {
        assert_eq!(truncate("short", 24), "short");
        assert!(truncate("abcdefghijklmnopqrstuvwxyz", 10).ends_with('…'));
    }
}
