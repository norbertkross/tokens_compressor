use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::Result;
use ratatui::{
    style::{Modifier, Style},
    text::Span,
};
use tc_compressor::{is_available, model_info, model_missing_message, Engine, MODELS};
use tc_core::{
    append_stats_history, compute_stats_summary, count_tokens, load_stats_history, sources,
    CompressionResult, DiffOp, StatsHistoryEntry, DEFAULT_ENCODING,
};

use crate::banner;
use crate::commands::{self, filter_commands, find_command, model_ids, COMMANDS};
use crate::diff;
use crate::theme::{ERROR, FOREGROUND, MUTED, SUCCESS, WARNING};

const COPY_FEEDBACK_DURATION: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Input,
    Output,
    Error,
    Info,
    Logo,
    LogoMeta,
    LogoBorder,
    LogoPad,
    ResultTable,
}

#[derive(Debug, Clone)]
pub struct OutputLine {
    pub kind: LineKind,
    pub content: String,
    pub spans: Option<Vec<Span<'static>>>,
    pub diff: Option<Vec<DiffOp>>,
}

impl OutputLine {
    fn input(content: impl Into<String>) -> Self {
        Self {
            kind: LineKind::Input,
            content: content.into(),
            spans: None,
            diff: None,
        }
    }
    fn output(content: impl Into<String>) -> Self {
        Self {
            kind: LineKind::Output,
            content: content.into(),
            spans: None,
            diff: None,
        }
    }
    fn output_styled(content: impl Into<String>, spans: Vec<Span<'static>>) -> Self {
        Self {
            kind: LineKind::Output,
            content: content.into(),
            spans: Some(spans),
            diff: None,
        }
    }
    fn error(content: impl Into<String>) -> Self {
        Self {
            kind: LineKind::Error,
            content: content.into(),
            spans: None,
            diff: None,
        }
    }
    fn info(content: impl Into<String>) -> Self {
        Self {
            kind: LineKind::Info,
            content: content.into(),
            spans: None,
            diff: None,
        }
    }
    fn styled(content: impl Into<String>, spans: Vec<Span<'static>>) -> Self {
        Self {
            kind: LineKind::Info,
            content: content.into(),
            spans: Some(spans),
            diff: None,
        }
    }
}

pub enum AsyncResult {
    Compression(Result<CompressionResult>),
    DownloadDone {
        model_id: String,
        ok: bool,
        message: String,
    },
}

pub struct App {
    pub should_quit: bool,
    pub input: String,
    pub cursor: usize,
    pub cursor_visible: bool,
    pub input_scroll: usize,
    pub lines: Vec<OutputLine>,
    pub scroll: u16,
    pub selected_suggestion: usize,
    pub engine: Arc<Engine>,
    pub rate: f64,
    pub last_result: Option<CompressionResult>,
    pub pending_download: Option<String>,
    pub busy: bool,
    /// Line index of a result table briefly showing "copied" feedback.
    copy_feedback: Option<(usize, Instant)>,
    async_rx: Receiver<AsyncResult>,
    async_tx: Sender<AsyncResult>,
}

impl App {
    pub fn new() -> Self {
        let (async_tx, async_rx) = mpsc::channel();
        Self {
            should_quit: false,
            input: String::new(),
            cursor: 0,
            cursor_visible: true,
            input_scroll: 0,
            lines: banner::welcome_lines(),
            scroll: 0,
            selected_suggestion: 0,
            engine: Arc::new(Engine::new()),
            rate: 0.5,
            last_result: None,
            pending_download: None,
            busy: false,
            copy_feedback: None,
            async_rx,
            async_tx,
        }
    }

    /// Whether the result table at `line_idx` should show the "copied" header hint.
    pub fn copy_feedback_active(&self, line_idx: usize) -> bool {
        matches!(
            self.copy_feedback,
            Some((idx, until)) if idx == line_idx && Instant::now() < until
        )
    }

    pub fn clear_expired_copy_feedback(&mut self) {
        if let Some((_, until)) = self.copy_feedback {
            if Instant::now() >= until {
                self.copy_feedback = None;
            }
        }
    }

    pub fn filtered_commands(&self) -> Vec<&'static commands::Command> {
        filter_commands(&self.input)
    }

    pub fn show_suggestions(&self) -> bool {
        self.input.starts_with('/') && !self.filtered_commands().is_empty()
    }

    pub fn poll_async(&mut self) {
        while let Ok(msg) = self.async_rx.try_recv() {
            self.busy = false;
            match msg {
                AsyncResult::Compression(Ok(result)) => {
                    let pct = result.tokens_saved_ratio * 100.0;
                    let pct_str = format!("{pct:.0}%");
                    self.lines.push(OutputLine::output_styled(
                        format!("Compression completed: {pct_str} reduction achieved"),
                        vec![
                            Span::styled(
                                "Compression completed: ",
                                Style::default().fg(FOREGROUND),
                            ),
                            Span::styled(pct_str, Style::default().fg(SUCCESS)),
                            Span::styled(" reduction achieved", Style::default().fg(FOREGROUND)),
                        ],
                    ));
                    let original = result.original.tokens.to_string();
                    let compressed = result.compressed.tokens.to_string();
                    self.lines.push(OutputLine::styled(
                        format!("Original tokens: {original} → Compressed tokens: {compressed}"),
                        vec![
                            Span::styled("Original tokens: ", Style::default().fg(MUTED)),
                            Span::styled(original, Style::default().fg(ERROR)),
                            Span::styled(" → Compressed tokens: ", Style::default().fg(MUTED)),
                            Span::styled(compressed, Style::default().fg(SUCCESS)),
                        ],
                    ));
                    self.lines.push(diff::result_table_line(
                        result.compressed_text.clone(),
                        result.diff.clone(),
                    ));
                    if let Err(e) = Self::save_stats(&result, &self.engine) {
                        self.lines.push(OutputLine::error(format!(
                            "warning: failed to save stats: {e}"
                        )));
                    }
                    self.last_result = Some(result);
                }
                AsyncResult::Compression(Err(e)) => {
                    self.lines.push(OutputLine::error(e.to_string()));
                }
                AsyncResult::DownloadDone {
                    model_id,
                    ok,
                    message,
                } => {
                    self.pending_download = None;
                    if ok {
                        self.lines.push(OutputLine::output(format!(
                            "✓ {model_id} installed successfully"
                        )));
                        if let Some(info) = model_info(&model_id) {
                            self.lines.push(OutputLine::info(info.description));
                        }
                    } else {
                        self.lines.push(OutputLine::error(message));
                    }
                }
            }
        }

        if let Some(model_id) = self.pending_download.clone() {
            let state = self.engine.download_state(&model_id);
            let status = state
                .get("status")
                .and_then(|v| v.as_str())
                .unwrap_or("idle");
            if status == "downloading" {
                let pct = state.get("percent").and_then(|v| v.as_f64()).unwrap_or(0.0);
                let bar = progress_bar(pct, 20);
                if let Some(last) = self.lines.last_mut() {
                    if last.kind == LineKind::Output && last.content.starts_with('[') {
                        last.content = format!("[{bar}] {pct:.0}% — downloading {model_id}…");
                        return;
                    }
                }
                self.lines.push(OutputLine::output(format!(
                    "[{bar}] {pct:.0}% — downloading {model_id}…"
                )));
            } else if status == "done" {
                let _ = self.async_tx.send(AsyncResult::DownloadDone {
                    model_id,
                    ok: true,
                    message: String::new(),
                });
            } else if status == "error" {
                let err = state
                    .get("error")
                    .and_then(|v| v.as_str())
                    .unwrap_or("download failed")
                    .to_string();
                let _ = self.async_tx.send(AsyncResult::DownloadDone {
                    model_id,
                    ok: false,
                    message: err,
                });
            }
        }
    }

    fn save_stats(result: &CompressionResult, engine: &Engine) -> Result<()> {
        let model_id = engine.active_id();
        let model_name = model_info(&model_id)
            .map(|m| m.label)
            .unwrap_or(&model_id)
            .to_string();
        let entry = StatsHistoryEntry::from_result(result, sources::TUI, model_id, model_name);
        append_stats_history(entry).map_err(Into::into)
    }

    pub fn execute(&mut self, raw: &str) {
        let text = raw.trim();
        self.clear_input();
        if text.is_empty() {
            return;
        }

        self.lines.push(OutputLine::input(format!("> {text}")));

        let lower = text.to_lowercase();
        if lower == "help" || lower == "/help" {
            self.cmd_help();
        } else if lower == "/clear" {
            self.lines.clear();
        } else if lower == "/quit" || lower == "quit" || lower == "exit" {
            self.should_quit = true;
        } else if lower == "/compress" {
            self.lines.push(OutputLine::output(
                "Enter text to compress, or type your prompt directly.",
            ));
        } else if lower == "/analyze" {
            self.cmd_analyze(None);
        } else if lower.starts_with("/analyze ") {
            self.cmd_analyze(Some(text["/analyze ".len()..].trim()));
        } else if lower == "/history" {
            self.cmd_history();
        } else if lower == "/stats" {
            self.cmd_stats();
        } else if lower == "/models" {
            self.cmd_models();
        } else if lower == "/setup" {
            self.cmd_setup(None);
        } else if lower.starts_with("/setup ") {
            self.cmd_setup(Some(text["/setup ".len()..].trim()));
        } else if lower == "/use" {
            self.cmd_use(None);
        } else if lower.starts_with("/use ") {
            self.cmd_use(Some(text["/use ".len()..].trim()));
        } else if lower == "/rate" {
            self.lines.push(OutputLine::info(format!(
                "Current rate: {:.2} (keep {:.0}% of tokens)",
                self.rate,
                self.rate * 100.0
            )));
            self.lines.push(OutputLine::output(
                "Usage: /rate 0.5  (0.0 = aggressive, 1.0 = keep all)",
            ));
        } else if lower.starts_with("/rate ") {
            self.cmd_rate(text["/rate ".len()..].trim());
        } else if lower == "/export" {
            self.cmd_export();
        } else if text.starts_with('/') {
            if find_command(text).is_some() {
                self.lines.push(OutputLine::output(format!(
                    "Use {} without extra args, or see /help",
                    text
                )));
            } else {
                self.lines.push(OutputLine::error(format!(
                    "Command not found: {text}. Type /help."
                )));
            }
        } else {
            self.compress_text(text);
        }
    }

    fn cmd_help(&mut self) {
        self.lines.push(OutputLine::info("\nAvailable Commands:\n"));
        for cmd in COMMANDS {
            self.lines.push(OutputLine::info(format!(
                "  {:<12} - {:<32} ({})",
                cmd.name, cmd.description, cmd.shortcut
            )));
        }
        self.lines
            .push(OutputLine::info("\nType \"/\" to see quick suggestions."));
        self.lines.push(OutputLine::info(
            "Enter any text directly to compress it with the active model.",
        ));
    }

    fn cmd_analyze(&mut self, text: Option<&str>) {
        let content = text
            .map(|s| s.to_string())
            .or_else(|| self.last_result.as_ref().map(|r| r.original_text.clone()));

        let Some(content) = content else {
            self.lines.push(OutputLine::error(
                "No text to analyze. Usage: /analyze <text> or compress something first.",
            ));
            return;
        };

        let tokens = count_tokens(&content, DEFAULT_ENCODING);
        let words = content.split_whitespace().count();
        let chars = content.chars().count();
        let lines = content.lines().count().max(1);

        self.lines
            .push(OutputLine::output("Analyzing token usage…"));
        self.lines.push(OutputLine::info("\nToken Analysis:"));
        self.lines
            .push(OutputLine::info(format!("  Characters: {chars}")));
        self.lines
            .push(OutputLine::info(format!("  Words:      {words}")));
        self.lines
            .push(OutputLine::info(format!("  Tokens:     {tokens}")));
        self.lines
            .push(OutputLine::info(format!("  Lines:      {lines}")));
        self.lines.push(OutputLine::info(format!(
            "  Est. at rate {:.0}%: ~{} tokens",
            self.rate * 100.0,
            (tokens as f64 * self.rate).round() as usize
        )));
    }

    fn cmd_history(&mut self) {
        match load_stats_history() {
            Ok(entries) if entries.is_empty() => {
                self.lines
                    .push(OutputLine::info("No compression history yet."));
            }
            Ok(entries) => {
                self.lines
                    .push(OutputLine::output("\nRecent Compressions:"));
                for entry in entries.into_iter().take(15) {
                    let pct = entry.tokens_saved_ratio * 100.0;
                    self.lines.push(OutputLine::info(format!(
                        "  [{}] {} · {} — {:.0}% saved ({} → {} tokens)",
                        format_ts(entry.timestamp),
                        entry.source,
                        entry.model_name,
                        pct,
                        entry.original_tokens,
                        entry.compressed_tokens
                    )));
                }
            }
            Err(e) => self.lines.push(OutputLine::error(e.to_string())),
        }
    }

    fn cmd_stats(&mut self) {
        match load_stats_history() {
            Ok(entries) => {
                let summary = compute_stats_summary(&entries);
                if summary.compressions == 0 {
                    self.lines
                        .push(OutputLine::info("No stats yet. Compress some text first."));
                    return;
                }
                let avg = summary.avg_tokens_saved_ratio * 100.0;
                self.lines.push(OutputLine::output("\nAggregate Stats:"));
                self.lines.push(OutputLine::info(format!(
                    "  Compressions:       {}",
                    summary.compressions
                )));
                self.lines
                    .push(OutputLine::info(format!("  Avg tokens saved:   {avg:.1}%")));
                self.lines.push(OutputLine::info(format!(
                    "  Total tokens saved: {}",
                    summary.total_tokens_saved
                )));
                self.lines.push(OutputLine::info(format!(
                    "  Total in:           {}",
                    summary.total_original_tokens
                )));
                self.lines.push(OutputLine::info(format!(
                    "  Total out:          {}",
                    summary.total_compressed_tokens
                )));
                if !summary.by_source.is_empty() {
                    self.lines.push(OutputLine::info("\n  By source:"));
                    let mut rows: Vec<_> = summary.by_source.iter().collect();
                    rows.sort_by_key(|b| std::cmp::Reverse(b.1.count));
                    for (source, stats) in rows {
                        self.lines.push(OutputLine::info(format!(
                            "    {source}: {} runs, {} tokens saved",
                            stats.count, stats.tokens_saved
                        )));
                    }
                }
                if !summary.by_model.is_empty() {
                    self.lines.push(OutputLine::info("\n  By model:"));
                    let mut rows: Vec<_> = summary.by_model.iter().collect();
                    rows.sort_by_key(|b| std::cmp::Reverse(b.1.count));
                    for (model, stats) in rows {
                        self.lines.push(OutputLine::info(format!(
                            "    {model}: {} runs, {} tokens saved",
                            stats.count, stats.tokens_saved
                        )));
                    }
                }
            }
            Err(e) => self.lines.push(OutputLine::error(e.to_string())),
        }
    }

    fn cmd_models(&mut self) {
        let active = self.engine.active_id();
        self.lines.push(OutputLine::output("Available Models:"));
        for m in MODELS {
            let installed = is_available(m.id);
            let is_active = m.id == active;
            let muted = Style::default().fg(MUTED);
            let id_style = Style::default().fg(FOREGROUND).add_modifier(Modifier::BOLD);

            self.lines.push(OutputLine::styled(
                format!("  • {}", m.label),
                vec![
                    Span::styled("  • ", muted),
                    Span::styled(m.label.to_string(), muted),
                ],
            ));

            let status = if installed {
                "installed"
            } else {
                "not installed"
            };
            let marker = if is_active { " (active)" } else { "" };
            let mut id_spans = vec![
                Span::styled("    id: ", muted),
                Span::styled(m.id.to_string(), id_style),
            ];
            if installed {
                id_spans.push(Span::styled(" [installed]", Style::default().fg(SUCCESS)));
            } else {
                id_spans.push(Span::styled(
                    " [not installed]",
                    Style::default().fg(WARNING),
                ));
            }
            if is_active {
                id_spans.push(Span::styled(" (active)", muted));
            }
            self.lines.push(OutputLine::styled(
                format!("    id: {}{} [{status}]", m.id, marker),
                id_spans,
            ));

            self.lines
                .push(OutputLine::info(format!("    {}", m.description)));
        }
        self.lines.push(OutputLine::info(
            "\nUse /setup <model_id> to download, /use <model_id> to switch.",
        ));
    }

    fn cmd_setup(&mut self, arg: Option<&str>) {
        let model_id = match arg {
            Some(id) if !id.is_empty() => id,
            _ => {
                self.lines
                    .push(OutputLine::output("Available models to install:"));
                for id in model_ids() {
                    let installed = if is_available(id) { "✓" } else { " " };
                    self.lines
                        .push(OutputLine::info(format!("  [{installed}] {id}")));
                }
                self.lines
                    .push(OutputLine::output("Usage: /setup <model_id>"));
                return;
            }
        };

        if model_info(model_id).is_none() {
            self.lines
                .push(OutputLine::error(format!("Unknown model: {model_id}")));
            return;
        }

        if is_available(model_id) {
            self.lines.push(OutputLine::info(format!(
                "{model_id} is already installed."
            )));
            return;
        }

        self.lines.push(OutputLine::output(format!(
            "Starting download for {model_id}…"
        )));
        self.engine.start_download(model_id);
        self.pending_download = Some(model_id.to_string());
        self.busy = true;
    }

    fn cmd_use(&mut self, arg: Option<&str>) {
        let model_id = match arg {
            Some(id) if !id.is_empty() => id,
            _ => {
                self.lines
                    .push(OutputLine::output("Usage: /use <model_id>"));
                self.cmd_models();
                return;
            }
        };

        if !is_available(model_id) {
            self.lines.push(OutputLine::error(format!(
                "{model_id} is not installed. Run /setup {model_id} first."
            )));
            return;
        }

        match self.engine.set_active(model_id) {
            Ok(()) => {
                let label = model_info(model_id).map(|m| m.label).unwrap_or(model_id);
                self.lines.push(OutputLine::output(format!(
                    "Active model: {label} ({model_id})"
                )));
            }
            Err(e) => self.lines.push(OutputLine::error(e.to_string())),
        }
    }

    fn cmd_rate(&mut self, arg: &str) {
        match arg.parse::<f64>() {
            Ok(r) if (0.0..=1.0).contains(&r) => {
                self.rate = r;
                self.lines.push(OutputLine::output(format!(
                    "Compression rate set to {r:.2} (keep {:.0}% of tokens)",
                    r * 100.0
                )));
            }
            _ => self.lines.push(OutputLine::error(
                "Invalid rate. Use a number between 0.0 and 1.0.",
            )),
        }
    }

    fn cmd_export(&mut self) {
        let Some(result) = &self.last_result else {
            self.lines
                .push(OutputLine::error("No compression result to export."));
            return;
        };
        match serde_json::to_string_pretty(result) {
            Ok(json) => {
                self.lines
                    .push(OutputLine::output("Last compression result (JSON):"));
                for line in json.lines() {
                    self.lines.push(OutputLine::info(line));
                }
            }
            Err(e) => self.lines.push(OutputLine::error(e.to_string())),
        }
    }

    fn compress_text(&mut self, text: &str) {
        let model_id = self.engine.active_id();
        if !is_available(&model_id) {
            self.lines
                .push(OutputLine::error(model_missing_message(&model_id)));
            self.lines
                .push(OutputLine::info("Run /setup to download the model."));
            return;
        }

        self.busy = true;
        self.lines.push(OutputLine::output("Compressing…"));

        let engine = self.engine.clone();
        let rate = self.rate;
        let text = text.to_string();
        let tx = self.async_tx.clone();

        std::thread::spawn(move || {
            let result = engine.compress(&text, rate, None, None, true);
            let _ = tx.send(AsyncResult::Compression(result));
        });
    }

    pub fn copy_compressed_to_clipboard(&mut self, text: &str, line_idx: usize) {
        match arboard::Clipboard::new().and_then(|mut cb| cb.set_text(text.to_string())) {
            Ok(()) => {
                self.copy_feedback = Some((line_idx, Instant::now() + COPY_FEEDBACK_DURATION));
            }
            Err(e) => self
                .lines
                .push(OutputLine::error(format!("Failed to copy: {e}"))),
        }
    }

    pub fn handle_shortcut(&mut self, cmd_name: &str) {
        self.input = cmd_name.to_string();
        self.cursor = self.input.chars().count();
        self.execute(cmd_name);
    }

    pub fn clear_input(&mut self) {
        self.input.clear();
        self.cursor = 0;
        self.input_scroll = 0;
        self.selected_suggestion = 0;
    }

    pub fn insert_char(&mut self, c: char) {
        let byte_idx = self
            .input
            .char_indices()
            .nth(self.cursor)
            .map(|(i, _)| i)
            .unwrap_or(self.input.len());
        self.input.insert(byte_idx, c);
        self.cursor += 1;
    }

    pub fn insert_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
        let byte_idx = self
            .input
            .char_indices()
            .nth(self.cursor)
            .map(|(i, _)| i)
            .unwrap_or(self.input.len());
        self.input.insert_str(byte_idx, &normalized);
        self.cursor += normalized.chars().count();
        if self.input.starts_with('/') {
            self.selected_suggestion = 0;
        }
    }

    pub fn backspace(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let byte_idx = self
            .input
            .char_indices()
            .nth(self.cursor - 1)
            .map(|(i, _)| i)
            .unwrap();
        let ch_len = self.input[byte_idx..]
            .chars()
            .next()
            .map(|c| c.len_utf8())
            .unwrap_or(1);
        self.input.replace_range(byte_idx..byte_idx + ch_len, "");
        self.cursor -= 1;
    }

    pub fn update_input_scroll(&mut self, input_width: usize) {
        let (line, _) =
            crate::input_field::cursor_display_pos(&self.input, self.cursor, input_width);
        self.input_scroll = crate::input_field::scroll_for_cursor(line, self.input_scroll);
    }

    pub fn tick_download(&mut self) {
        if self.pending_download.is_some() {
            self.poll_async();
        }
    }
}

fn progress_bar(pct: f64, width: usize) -> String {
    let filled = ((pct / 100.0) * width as f64).round() as usize;
    let filled = filled.min(width);
    "█".repeat(filled) + &"░".repeat(width - filled)
}

fn format_ts(ms: u64) -> String {
    let secs = ms / 1000;
    let (y, m, d) = civil_from_days(secs / 86_400);
    let time = secs % 86_400;
    let hour = time / 3600;
    let minute = (time % 3600) / 60;
    format!("{y:04}-{m:02}-{d:02} {hour:02}:{minute:02}")
}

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
