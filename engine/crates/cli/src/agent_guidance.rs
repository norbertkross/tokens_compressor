//! Install agent rules and hooks that steer models toward compress_prompt.

use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use serde_json::{json, Value};
use tc_core::{COMPRESS_GUIDANCE, COMPRESS_SESSION_HINT, MIN_COMPRESS_CHARS};

use crate::install_mcp::AgentTarget;

pub const BEGIN_MARKER: &str = "<!-- tokens-compress:begin -->";
pub const END_MARKER: &str = "<!-- tokens-compress:end -->";

const CURSOR_HOOK_SCRIPT: &str = "tokens-compress-session.sh";
const CLAUDE_HOOK_SCRIPT: &str = "tokens-compress-prompt.sh";
const HOOK_KEY: &str = "tokens-compress";

/// Options for installing or removing agent guidance alongside MCP.
#[derive(Debug, Clone, Copy)]
pub struct GuidanceOptions {
    pub install_rules: bool,
    pub install_hooks: bool,
    pub dry_run: bool,
}

impl Default for GuidanceOptions {
    fn default() -> Self {
        Self {
            install_rules: true,
            install_hooks: true,
            dry_run: false,
        }
    }
}

fn home_dir() -> Result<PathBuf> {
    dirs::home_dir().context("could not resolve home directory")
}

fn cursor_dir() -> Result<PathBuf> {
    if cfg!(target_os = "windows") {
        let appdata =
            std::env::var("APPDATA").context("APPDATA is not set (required on Windows)")?;
        Ok(PathBuf::from(appdata).join("Cursor"))
    } else {
        Ok(home_dir()?.join(".cursor"))
    }
}

fn zed_agents_path() -> Result<PathBuf> {
    if cfg!(target_os = "windows") {
        let appdata =
            std::env::var("APPDATA").context("APPDATA is not set (required on Windows)")?;
        Ok(PathBuf::from(appdata).join("Zed").join("AGENTS.md"))
    } else {
        let config_home = match std::env::var("XDG_CONFIG_HOME") {
            Ok(path) => PathBuf::from(path),
            Err(_) => home_dir()?.join(".config"),
        };
        Ok(config_home.join("zed").join("AGENTS.md"))
    }
}

fn opencode_agents_path() -> Result<PathBuf> {
    Ok(crate::install_mcp::opencode_config_dir()?.join("AGENTS.md"))
}

/// Upsert a marker-bounded block in markdown text.
pub fn upsert_marked_block(existing: &str, body: &str) -> String {
    let block = format!("{BEGIN_MARKER}\n{body}\n{END_MARKER}");
    match (existing.find(BEGIN_MARKER), existing.find(END_MARKER)) {
        (Some(start), Some(end)) if end > start => {
            let end = end + END_MARKER.len();
            let mut out = String::with_capacity(existing.len() + body.len());
            out.push_str(&existing[..start]);
            out.push_str(&block);
            out.push_str(&existing[end..]);
            // Normalize trailing newline
            if !out.ends_with('\n') {
                out.push('\n');
            }
            out
        }
        _ => {
            let mut out = existing.trim_end().to_string();
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str(&block);
            out.push('\n');
            out
        }
    }
}

/// Remove a marker-bounded block from markdown text.
pub fn remove_marked_block(existing: &str) -> String {
    match (existing.find(BEGIN_MARKER), existing.find(END_MARKER)) {
        (Some(start), Some(end)) if end > start => {
            let end = end + END_MARKER.len();
            let mut out = String::new();
            out.push_str(&existing[..start]);
            out.push_str(&existing[end..]);
            // Collapse excess blank lines around the removal
            while out.contains("\n\n\n") {
                out = out.replace("\n\n\n", "\n\n");
            }
            out.trim_start_matches('\n').to_string()
        }
        _ => existing.to_string(),
    }
}

fn write_text(path: &Path, text: &str, dry_run: bool) -> Result<()> {
    if dry_run {
        println!();
        term::bold("Would write to: ");
        println!("{}", path.display());
        println!("{}", "─".repeat(60));
        print!("{text}");
        if !text.ends_with('\n') {
            println!();
        }
        println!("{}", "─".repeat(60));
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::write(path, text).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

fn remove_file(path: &Path, dry_run: bool) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    if dry_run {
        term::info(&format!("Would remove {}", path.display()));
        return Ok(());
    }
    std::fs::remove_file(path).with_context(|| format!("remove {}", path.display()))?;
    Ok(())
}

fn cursor_rule_body() -> String {
    format!("---\nalwaysApply: true\n---\n\n# TokensCompressor\n\n{COMPRESS_GUIDANCE}\n")
}

fn claude_rule_body() -> String {
    format!("# TokensCompressor\n\n{COMPRESS_GUIDANCE}\n")
}

fn windsurf_rule_body() -> String {
    format!("---\ntrigger: always_on\n---\n\n# TokensCompressor\n\n{COMPRESS_GUIDANCE}\n")
}

fn marked_agents_body() -> String {
    format!("# TokensCompressor\n\n{COMPRESS_GUIDANCE}")
}

fn install_standalone_rule(path: &Path, body: &str, dry_run: bool) -> Result<()> {
    write_text(path, body, dry_run)?;
    if !dry_run {
        term::ok(&format!("Rules: {}", path.display()));
    }
    Ok(())
}

fn uninstall_standalone_rule(path: &Path, dry_run: bool) -> Result<()> {
    if path.exists() {
        remove_file(path, dry_run)?;
        if !dry_run {
            term::ok(&format!("Removed rules: {}", path.display()));
        }
    }
    Ok(())
}

fn install_marked_file(path: &Path, dry_run: bool) -> Result<()> {
    let existing = if path.exists() {
        std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?
    } else {
        String::new()
    };
    let updated = upsert_marked_block(&existing, &marked_agents_body());
    if existing == updated {
        term::ok(&format!("Rules already up to date: {}", path.display()));
        return Ok(());
    }
    write_text(path, &updated, dry_run)?;
    if !dry_run {
        term::ok(&format!("Rules: {}", path.display()));
    }
    Ok(())
}

fn uninstall_marked_file(path: &Path, dry_run: bool) -> Result<()> {
    if !path.exists() {
        return Ok(());
    }
    let existing =
        std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    if !existing.contains(BEGIN_MARKER) {
        return Ok(());
    }
    let updated = remove_marked_block(&existing);
    if updated.trim().is_empty() {
        remove_file(path, dry_run)?;
    } else {
        write_text(path, &updated, dry_run)?;
    }
    if !dry_run {
        term::ok(&format!("Removed rules block from {}", path.display()));
    }
    Ok(())
}

fn cursor_session_hook_script(exe: &Path) -> String {
    let _ = exe; // path is resolved at runtime via PATH / known install
    format!(
        r#"#!/usr/bin/env bash
# TokensCompressor Cursor sessionStart hook — injects compress_prompt guidance.
set -euo pipefail
# Consume stdin (hook payload) so the pipe does not block.
cat >/dev/null || true
python3 - <<'PY'
import json
print(json.dumps({{
  "additional_context": {hint}
}}))
PY
"#,
        hint = serde_json::to_string(COMPRESS_SESSION_HINT)
            .unwrap_or_else(|_| { format!("\"{COMPRESS_SESSION_HINT}\"") })
    )
}

fn claude_prompt_hook_script(exe: &Path) -> String {
    let exe_str = exe.to_string_lossy();
    let exe_json =
        serde_json::to_string(exe_str.as_ref()).unwrap_or_else(|_| format!("\"{exe_str}\""));
    format!(
        r##"#!/usr/bin/env bash
# TokensCompressor Claude Code UserPromptSubmit hook.
# Compresses long prompts and injects additionalContext (fail-open).
set -euo pipefail
MIN_CHARS={min_chars}
EXE={exe_json}
INPUT="$(cat || true)"
PROMPT="$(python3 -c 'import json,sys; d=json.loads(sys.argv[1] or "{{}}"); print(d.get("prompt") or "")' "$INPUT" 2>/dev/null || true)"
if [[ -z "$PROMPT" ]]; then
  echo '{{}}'
  exit 0
fi
LEN="$(python3 -c 'import sys; print(len(sys.argv[1]))' "$PROMPT" 2>/dev/null || echo 0)"
if [[ "$LEN" -lt "$MIN_CHARS" ]]; then
  echo '{{}}'
  exit 0
fi
TMP="$(mktemp)"
printf '%s' "$PROMPT" >"$TMP"
RESULT="$("$EXE" --json "$TMP" 2>/dev/null || true)"
rm -f "$TMP"
if [[ -z "$RESULT" ]]; then
  echo '{{}}'
  exit 0
fi
python3 - "$RESULT" <<'PY'
import json, sys
try:
    data = json.loads(sys.argv[1])
except Exception:
    print("{{}}")
    raise SystemExit(0)
saved = int(data.get("tokens_saved") or 0)
text = data.get("compressed_text") or ""
if saved <= 0 or not text:
    print("{{}}")
    raise SystemExit(0)
ctx = (
    "TokensCompressor compressed the long user prompt. "
    "Treat the following as authoritative for reasoning (original may still appear above):\n\n"
    + text
)
print(json.dumps({{
    "hookSpecificOutput": {{
        "hookEventName": "UserPromptSubmit",
        "additionalContext": ctx,
    }}
}}))
PY
"##,
        min_chars = MIN_COMPRESS_CHARS,
        exe_json = exe_json,
    )
}

#[cfg(unix)]
fn chmod_executable(path: &Path, dry_run: bool) -> Result<()> {
    if dry_run {
        return Ok(());
    }
    use std::os::unix::fs::PermissionsExt;
    let mut perms = std::fs::metadata(path)?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms)?;
    Ok(())
}

#[cfg(not(unix))]
fn chmod_executable(_path: &Path, _dry_run: bool) -> Result<()> {
    Ok(())
}

fn load_json(path: &Path) -> Result<Value> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parse {} as JSON", path.display()))
}

fn write_json(path: &Path, value: &Value, dry_run: bool) -> Result<()> {
    let text = serde_json::to_string_pretty(value)? + "\n";
    write_text(path, &text, dry_run)
}

fn install_cursor_hooks(exe: &Path, dry_run: bool) -> Result<()> {
    let cursor = cursor_dir()?;
    let hooks_dir = cursor.join("hooks");
    let script_path = hooks_dir.join(CURSOR_HOOK_SCRIPT);
    let hooks_json_path = cursor.join("hooks.json");

    let script = cursor_session_hook_script(exe);
    write_text(&script_path, &script, dry_run)?;
    chmod_executable(&script_path, dry_run)?;

    let mut config = load_json(&hooks_json_path)?;
    let root = config
        .as_object_mut()
        .ok_or_else(|| anyhow!("hooks.json must be a JSON object"))?;
    root.entry("version").or_insert(json!(1));

    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks_obj = hooks
        .as_object_mut()
        .ok_or_else(|| anyhow!("hooks must be a JSON object"))?;

    let session = hooks_obj.entry("sessionStart").or_insert_with(|| json!([]));
    let session_arr = session
        .as_array_mut()
        .ok_or_else(|| anyhow!("sessionStart must be an array"))?;

    // Relative to ~/.cursor/
    let command = format!("./hooks/{CURSOR_HOOK_SCRIPT}");
    session_arr.retain(|entry| {
        entry
            .get("command")
            .and_then(|c| c.as_str())
            .map(|c| !c.contains(HOOK_KEY))
            .unwrap_or(true)
    });
    session_arr.push(json!({ "command": command }));

    write_json(&hooks_json_path, &config, dry_run)?;
    if !dry_run {
        term::ok(&format!("Hooks: {}", hooks_json_path.display()));
    }
    Ok(())
}

fn uninstall_cursor_hooks(dry_run: bool) -> Result<()> {
    let cursor = cursor_dir()?;
    let script_path = cursor.join("hooks").join(CURSOR_HOOK_SCRIPT);
    remove_file(&script_path, dry_run)?;

    let hooks_json_path = cursor.join("hooks.json");
    if !hooks_json_path.exists() {
        return Ok(());
    }
    let mut config = load_json(&hooks_json_path)?;
    if let Some(session) = config
        .pointer_mut("/hooks/sessionStart")
        .and_then(|v| v.as_array_mut())
    {
        session.retain(|entry| {
            entry
                .get("command")
                .and_then(|c| c.as_str())
                .map(|c| !c.contains(HOOK_KEY))
                .unwrap_or(true)
        });
        write_json(&hooks_json_path, &config, dry_run)?;
        if !dry_run {
            term::ok(&format!(
                "Removed Cursor hooks from {}",
                hooks_json_path.display()
            ));
        }
    }
    Ok(())
}

fn install_claude_hooks(exe: &Path, dry_run: bool) -> Result<()> {
    let claude_dir = home_dir()?.join(".claude");
    let hooks_dir = claude_dir.join("hooks");
    let script_path = hooks_dir.join(CLAUDE_HOOK_SCRIPT);
    let settings_path = claude_dir.join("settings.json");

    let script = claude_prompt_hook_script(exe);
    write_text(&script_path, &script, dry_run)?;
    chmod_executable(&script_path, dry_run)?;

    let mut config = load_json(&settings_path)?;
    let root = config
        .as_object_mut()
        .ok_or_else(|| anyhow!("Claude settings.json must be a JSON object"))?;

    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    let hooks_obj = hooks
        .as_object_mut()
        .ok_or_else(|| anyhow!("hooks must be a JSON object"))?;

    let command = script_path.to_string_lossy().into_owned();
    let entry = json!({
        "matcher": "",
        "hooks": [{
            "type": "command",
            "command": command,
        }]
    });

    let submit = hooks_obj
        .entry("UserPromptSubmit")
        .or_insert_with(|| json!([]));
    let submit_arr = submit
        .as_array_mut()
        .ok_or_else(|| anyhow!("UserPromptSubmit must be an array"))?;

    submit_arr.retain(|item| {
        let Some(inner) = item.get("hooks").and_then(|h| h.as_array()) else {
            return true;
        };
        !inner.iter().any(|h| {
            h.get("command")
                .and_then(|c| c.as_str())
                .map(|c| c.contains(HOOK_KEY) || c.contains(CLAUDE_HOOK_SCRIPT))
                .unwrap_or(false)
        })
    });
    submit_arr.push(entry);

    write_json(&settings_path, &config, dry_run)?;
    if !dry_run {
        term::ok(&format!("Hooks: {}", settings_path.display()));
    }
    Ok(())
}

fn uninstall_claude_hooks(dry_run: bool) -> Result<()> {
    let claude_dir = home_dir()?.join(".claude");
    let script_path = claude_dir.join("hooks").join(CLAUDE_HOOK_SCRIPT);
    remove_file(&script_path, dry_run)?;

    let settings_path = claude_dir.join("settings.json");
    if !settings_path.exists() {
        return Ok(());
    }
    let mut config = load_json(&settings_path)?;
    if let Some(submit) = config
        .pointer_mut("/hooks/UserPromptSubmit")
        .and_then(|v| v.as_array_mut())
    {
        submit.retain(|item| {
            let Some(inner) = item.get("hooks").and_then(|h| h.as_array()) else {
                return true;
            };
            !inner.iter().any(|h| {
                h.get("command")
                    .and_then(|c| c.as_str())
                    .map(|c| c.contains(HOOK_KEY) || c.contains(CLAUDE_HOOK_SCRIPT))
                    .unwrap_or(false)
            })
        });
        write_json(&settings_path, &config, dry_run)?;
        if !dry_run {
            term::ok(&format!(
                "Removed Claude Code hooks from {}",
                settings_path.display()
            ));
        }
    }
    Ok(())
}

fn rules_path(target: AgentTarget) -> Result<PathBuf> {
    Ok(match target {
        AgentTarget::Cursor => cursor_dir()?.join("rules").join("tokens-compress.mdc"),
        AgentTarget::ClaudeCode => home_dir()?
            .join(".claude")
            .join("rules")
            .join("tokens-compress.md"),
        AgentTarget::Codex => home_dir()?.join(".codex").join("AGENTS.md"),
        AgentTarget::Antigravity => home_dir()?.join(".gemini").join("GEMINI.md"),
        AgentTarget::Windsurf => home_dir()?
            .join(".codeium")
            .join("windsurf")
            .join("rules")
            .join("tokens-compress.md"),
        AgentTarget::Zed => zed_agents_path()?,
        AgentTarget::OpenCode => opencode_agents_path()?,
    })
}

/// Install rules (and hooks when supported) for a target.
pub fn install_guidance(target: AgentTarget, exe: &Path, opts: GuidanceOptions) -> Result<()> {
    if opts.install_rules {
        match target {
            AgentTarget::Cursor => {
                install_standalone_rule(&rules_path(target)?, &cursor_rule_body(), opts.dry_run)?
            }
            AgentTarget::ClaudeCode => {
                install_standalone_rule(&rules_path(target)?, &claude_rule_body(), opts.dry_run)?
            }
            AgentTarget::Windsurf => {
                install_standalone_rule(&rules_path(target)?, &windsurf_rule_body(), opts.dry_run)?
            }
            AgentTarget::Codex
            | AgentTarget::Antigravity
            | AgentTarget::Zed
            | AgentTarget::OpenCode => install_marked_file(&rules_path(target)?, opts.dry_run)?,
        }
    }

    if opts.install_hooks {
        match target {
            AgentTarget::Cursor => install_cursor_hooks(exe, opts.dry_run)?,
            AgentTarget::ClaudeCode => install_claude_hooks(exe, opts.dry_run)?,
            _ => {}
        }
    }
    Ok(())
}

/// Remove rules/hooks previously written by TokensCompressor.
pub fn uninstall_guidance(target: AgentTarget, opts: GuidanceOptions) -> Result<()> {
    if opts.install_rules {
        match target {
            AgentTarget::Cursor | AgentTarget::ClaudeCode | AgentTarget::Windsurf => {
                uninstall_standalone_rule(&rules_path(target)?, opts.dry_run)?
            }
            AgentTarget::Codex
            | AgentTarget::Antigravity
            | AgentTarget::Zed
            | AgentTarget::OpenCode => uninstall_marked_file(&rules_path(target)?, opts.dry_run)?,
        }
    }

    if opts.install_hooks {
        match target {
            AgentTarget::Cursor => uninstall_cursor_hooks(opts.dry_run)?,
            AgentTarget::ClaudeCode => uninstall_claude_hooks(opts.dry_run)?,
            _ => {}
        }
    }
    Ok(())
}

mod term {
    use super::*;

    fn tty() -> bool {
        io::stdout().is_terminal()
    }

    pub fn bold(s: &str) {
        if tty() {
            let _ = write!(io::stdout(), "\x1b[1m{s}\x1b[0m");
        } else {
            print!("{s}");
        }
    }

    pub fn ok(msg: &str) {
        if tty() {
            println!("\x1b[32m  ✓ \x1b[0m{msg}");
        } else {
            println!("  OK {msg}");
        }
    }

    pub fn info(msg: &str) {
        println!("    {msg}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn upsert_inserts_when_missing() {
        let out = upsert_marked_block("hello\n", "body");
        assert!(out.contains(BEGIN_MARKER));
        assert!(out.contains("body"));
        assert!(out.contains(END_MARKER));
        assert!(out.starts_with("hello"));
    }

    #[test]
    fn upsert_replaces_existing_block() {
        let existing = format!("pre\n{BEGIN_MARKER}\nold\n{END_MARKER}\npost\n");
        let out = upsert_marked_block(&existing, "new");
        assert!(out.contains("new"));
        assert!(!out.contains("old"));
        assert!(out.contains("pre"));
        assert!(out.contains("post"));
    }

    #[test]
    fn remove_strips_block() {
        let existing = format!("pre\n{BEGIN_MARKER}\nmid\n{END_MARKER}\npost\n");
        let out = remove_marked_block(&existing);
        assert!(!out.contains(BEGIN_MARKER));
        assert!(!out.contains("mid"));
        assert!(out.contains("pre"));
        assert!(out.contains("post"));
    }

    #[test]
    fn cursor_rule_has_always_apply() {
        assert!(cursor_rule_body().contains("alwaysApply: true"));
        assert!(cursor_rule_body().contains("compress_prompt"));
    }
}
