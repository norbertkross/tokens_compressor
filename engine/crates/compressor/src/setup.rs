//! Interactive model setup: download with a terminal progress bar.
//!
//! Used by `token-compressor setup` and the MCP installer. Never downloads
//! silently during compression — callers must run setup explicitly first.

use std::io::{self, Write};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Result};

use crate::download::DownloadManager;
use crate::registry::{download_root, model_dir, model_info, DEFAULT_MODEL_ID};

const BAR_WIDTH: usize = 20;

/// Human-readable hint when compression is attempted without a local model.
pub fn model_missing_message(model_id: &str) -> String {
    let info = model_info(model_id);
    let size = info
        .map(|m| format_bytes(m.approx_bytes))
        .unwrap_or_else(|| "the required".into());
    let label = info.map(|m| m.label).unwrap_or(model_id);

    format!(
        "{label} model not found locally (~{size}).\n\n\
         Run:\n\n\
           tokens-compress setup\n\n\
         to download the model before using compression."
    )
}

/// Best-effort install location for user-facing messages.
pub fn model_install_dir(model_id: &str) -> PathBuf {
    download_root()
        .map(|r| r.join(model_id))
        .unwrap_or_else(|| PathBuf::from("models_onnx").join(model_id))
}

/// Download `model_id` if missing, showing progress on stderr. Idempotent.
pub fn setup_model(model_id: &str) -> Result<PathBuf> {
    if model_info(model_id).is_none() {
        return Err(anyhow!("unknown model '{model_id}'"));
    }

    if let Some(dir) = model_dir(model_id) {
        print_already_installed(model_id, &dir);
        return Ok(dir);
    }

    let info = model_info(model_id).unwrap();
    let dest = model_install_dir(model_id);

    eprintln!();
    eprintln!("Downloading {} model...", info.label);
    eprintln!();

    let mgr = DownloadManager::new();
    mgr.start(model_id);
    let started = Instant::now();
    let mut last_draw = Instant::now();
    let mut first_draw = true;

    loop {
        let state = mgr.state(model_id);
        match state.status.as_str() {
            "done" => {
                draw_progress(&state, started, first_draw, true);
                eprintln!();
                eprintln!();
                if let Some(dir) = model_dir(model_id) {
                    print_success(&dir);
                    return Ok(dir);
                }
                return Err(anyhow!(
                    "download finished but model files are missing in {}",
                    dest.display()
                ));
            }
            "error" => {
                draw_progress(&state, started, first_draw, true);
                eprintln!();
                return Err(anyhow!(state
                    .error
                    .unwrap_or_else(|| "download failed".into())));
            }
            _ => {
                if last_draw.elapsed() >= Duration::from_millis(120) {
                    draw_progress(&state, started, first_draw, false);
                    first_draw = false;
                    last_draw = Instant::now();
                }
                std::thread::sleep(Duration::from_millis(80));
            }
        }
    }
}

fn print_already_installed(model_id: &str, dir: &std::path::Path) {
    let label = model_info(model_id).map(|m| m.label).unwrap_or(model_id);
    eprintln!();
    eprintln!("✓ {label} is already installed");
    eprintln!();
    eprintln!("Location:");
    eprintln!();
    eprintln!("  {}", dir.display());
    eprintln!();
}

fn print_success(dir: &std::path::Path) {
    eprintln!("✓ Model installed");
    eprintln!();
    eprintln!("Location:");
    eprintln!();
    eprintln!("  {}", dir.display());
    eprintln!();
}

fn draw_progress(
    state: &crate::download::DownloadState,
    started: Instant,
    first_draw: bool,
    final_line: bool,
) {
    let pct = state.percent();
    let filled = ((pct / 100.0) * BAR_WIDTH as f64).round() as usize;
    let filled = filled.min(BAR_WIDTH);
    let bar = "█".repeat(filled) + &"░".repeat(BAR_WIDTH - filled);
    let eta = estimate_eta(state, started);

    if !first_draw && !final_line {
        let _ = write!(io::stderr(), "\x1b[3A");
    }
    let _ = writeln!(io::stderr(), "{bar} {pct:.0}%");
    let _ = writeln!(io::stderr(), "Estimated time: {eta}");
    let _ = writeln!(io::stderr());
    let _ = io::stderr().flush();
}

fn estimate_eta(state: &crate::download::DownloadState, started: Instant) -> String {
    if state.total == 0 || state.downloaded == 0 {
        return "calculating…".into();
    }
    let elapsed = started.elapsed().as_secs_f64();
    if elapsed <= 0.0 {
        return "calculating…".into();
    }
    let rate = state.downloaded as f64 / elapsed;
    if rate <= 0.0 {
        return "calculating…".into();
    }
    let remaining = (state.total.saturating_sub(state.downloaded)) as f64 / rate;
    format_duration(remaining)
}

fn format_duration(secs: f64) -> String {
    let total = secs.max(0.0).round() as u64;
    if total < 60 {
        return format!("{total}s");
    }
    let mins = total / 60;
    let s = total % 60;
    if mins < 60 {
        return format!("{mins}m {s}s");
    }
    let hrs = mins / 60;
    let m = mins % 60;
    format!("{hrs}h {m}m")
}

fn format_bytes(n: u64) -> String {
    if n >= 1_000_000_000 {
        format!("{:.1} GB", n as f64 / 1e9)
    } else if n >= 1_000_000 {
        format!("{} MB", (n as f64 / 1e6).round() as u64)
    } else {
        format!("{n} B")
    }
}

/// Default model id used when none is specified.
pub fn default_setup_model() -> &'static str {
    DEFAULT_MODEL_ID
}
