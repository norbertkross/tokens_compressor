//! Register the TokensCompressor MCP server with agent CLIs and IDEs.

use std::collections::HashMap;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context, Result};
use clap::ValueEnum;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tc_compressor::DEFAULT_MODEL_BASE_URL;

pub const ENTRY_KEY: &str = "prompt-compressor";

/// Supported agent / IDE targets for MCP registration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum AgentTarget {
    Cursor,
    #[value(name = "claude-code")]
    ClaudeCode,
    Codex,
    Antigravity,
    Windsurf,
    Zed,
    #[value(name = "opencode")]
    OpenCode,
}

impl AgentTarget {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Cursor => "Cursor",
            Self::ClaudeCode => "Claude Code",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
            Self::Windsurf => "Windsurf",
            Self::Zed => "Zed",
            Self::OpenCode => "OpenCode",
        }
    }

    fn setup_title(self) -> String {
        format!("TokensCompressor — {} MCP setup", self.display_name())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct McpServerEntry {
    command: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    args: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    env: Option<HashMap<String, String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct ZedContextServerEntry {
    source: String,
    command: String,
    args: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    env: Option<HashMap<String, String>>,
}

/// OpenCode local MCP entry (`mcp.<name>` in opencode.json).
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
struct OpenCodeMcpEntry {
    #[serde(rename = "type")]
    entry_type: String,
    command: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    environment: Option<HashMap<String, String>>,
}

fn home_dir() -> Result<PathBuf> {
    dirs::home_dir().context("could not resolve home directory")
}

/// Resolve Cursor's MCP config path for the current OS.
pub fn cursor_config_path() -> Result<PathBuf> {
    if cfg!(target_os = "windows") {
        let appdata =
            std::env::var("APPDATA").context("APPDATA is not set (required on Windows)")?;
        Ok(PathBuf::from(appdata).join("Cursor").join("mcp.json"))
    } else {
        Ok(home_dir()?.join(".cursor").join("mcp.json"))
    }
}

fn claude_code_config_path() -> Result<PathBuf> {
    Ok(home_dir()?.join(".claude.json"))
}

fn codex_config_path() -> Result<PathBuf> {
    Ok(home_dir()?.join(".codex").join("config.toml"))
}

fn antigravity_config_path() -> Result<PathBuf> {
    Ok(home_dir()?
        .join(".gemini")
        .join("config")
        .join("mcp_config.json"))
}

fn windsurf_config_path() -> Result<PathBuf> {
    Ok(home_dir()?
        .join(".codeium")
        .join("windsurf")
        .join("mcp_config.json"))
}

fn zed_config_path() -> Result<PathBuf> {
    if cfg!(target_os = "windows") {
        let appdata =
            std::env::var("APPDATA").context("APPDATA is not set (required on Windows)")?;
        Ok(PathBuf::from(appdata).join("Zed").join("settings.json"))
    } else {
        let config_home = match std::env::var("XDG_CONFIG_HOME") {
            Ok(path) => PathBuf::from(path),
            Err(_) => home_dir()?.join(".config"),
        };
        Ok(config_home.join("zed").join("settings.json"))
    }
}

/// OpenCode config directory (`$XDG_CONFIG_HOME/opencode` or `~/.config/opencode`).
pub fn opencode_config_dir() -> Result<PathBuf> {
    let config_home = match std::env::var("XDG_CONFIG_HOME") {
        Ok(path) if !path.is_empty() => PathBuf::from(path),
        _ => home_dir()?.join(".config"),
    };
    Ok(config_home.join("opencode"))
}

fn opencode_config_path() -> Result<PathBuf> {
    Ok(opencode_config_dir()?.join("opencode.json"))
}

fn config_path_for(target: AgentTarget) -> Result<PathBuf> {
    match target {
        AgentTarget::Cursor => cursor_config_path(),
        AgentTarget::ClaudeCode => claude_code_config_path(),
        AgentTarget::Codex => codex_config_path(),
        AgentTarget::Antigravity => antigravity_config_path(),
        AgentTarget::Windsurf => windsurf_config_path(),
        AgentTarget::Zed => zed_config_path(),
        AgentTarget::OpenCode => opencode_config_path(),
    }
}

fn mcp_entry(exe: &Path) -> McpServerEntry {
    McpServerEntry {
        command: exe.to_string_lossy().into_owned(),
        args: Some(vec!["mcp".into()]),
        env: Some(HashMap::from([(
            "TC_MODEL_BASE_URL".into(),
            DEFAULT_MODEL_BASE_URL.into(),
        )])),
    }
}

fn zed_entry(exe: &Path) -> ZedContextServerEntry {
    ZedContextServerEntry {
        source: "custom".into(),
        command: exe.to_string_lossy().into_owned(),
        args: vec!["mcp".into()],
        env: Some(HashMap::from([(
            "TC_MODEL_BASE_URL".into(),
            DEFAULT_MODEL_BASE_URL.into(),
        )])),
    }
}

fn opencode_entry(exe: &Path) -> OpenCodeMcpEntry {
    OpenCodeMcpEntry {
        entry_type: "local".into(),
        command: vec![exe.to_string_lossy().into_owned(), "mcp".into()],
        enabled: Some(true),
        environment: Some(HashMap::from([(
            "TC_MODEL_BASE_URL".into(),
            DEFAULT_MODEL_BASE_URL.into(),
        )])),
    }
}

fn load_json_config(path: &Path) -> Result<Value> {
    if !path.exists() {
        return Ok(json!({}));
    }
    let text = std::fs::read_to_string(path).with_context(|| format!("read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parse {} as JSON", path.display()))
}

fn write_json_config(path: &Path, config: &Value, dry_run: bool) -> Result<()> {
    let text = serde_json::to_string_pretty(config)? + "\n";
    write_text_config(path, &text, dry_run)
}

fn write_text_config(path: &Path, text: &str, dry_run: bool) -> Result<()> {
    if dry_run {
        println!();
        term::bold("Would write to: ");
        println!("{}", path.display());
        println!("{}", "─".repeat(60));
        print!("{text}");
        println!("{}", "─".repeat(60));
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
    }
    std::fs::write(path, text).with_context(|| format!("write {}", path.display()))?;
    Ok(())
}

fn entry_value(entry: &McpServerEntry) -> Result<Value> {
    Ok(serde_json::to_value(entry)?)
}

fn parse_mcp_entry(value: &Value) -> Result<McpServerEntry> {
    serde_json::from_value(value.clone()).context("parse existing MCP server entry")
}

fn parse_zed_entry(value: &Value) -> Result<ZedContextServerEntry> {
    serde_json::from_value(value.clone()).context("parse existing Zed context server entry")
}

fn parse_opencode_entry(value: &Value) -> Result<OpenCodeMcpEntry> {
    serde_json::from_value(value.clone()).context("parse existing OpenCode MCP entry")
}

fn install_json_mcp_servers(
    target: AgentTarget,
    config_path: &Path,
    entry: &McpServerEntry,
    dry_run: bool,
) -> Result<()> {
    println!();
    term::bold_line(&target.setup_title());
    println!();

    if !config_path.parent().is_some_and(|p| p.exists()) && !dry_run {
        term::warn(&format!(
            "{} config directory not found: {}",
            target.display_name(),
            config_path.parent().unwrap_or(Path::new(".")).display()
        ));
        term::info("It will be created.");
    }

    let entry_json = entry_value(entry)?;
    let mut config = load_json_config(config_path)?;
    let servers = config
        .as_object_mut()
        .ok_or_else(|| anyhow!("top-level config must be a JSON object"))?;

    let mcp_servers = servers.entry("mcpServers").or_insert_with(|| json!({}));

    let mcp_servers = mcp_servers
        .as_object_mut()
        .ok_or_else(|| anyhow!("mcpServers must be a JSON object"))?;

    if let Some(existing) = mcp_servers.get(ENTRY_KEY) {
        if parse_mcp_entry(existing)? == *entry {
            term::ok(&format!(
                "\"{ENTRY_KEY}\" is already up to date in {}",
                config_path.display()
            ));
            return Ok(());
        }
        term::info(&format!("Updating existing \"{ENTRY_KEY}\" entry."));
    } else {
        term::info(&format!(
            "Adding \"{ENTRY_KEY}\" to {}.",
            config_path.display()
        ));
    }

    mcp_servers.insert(ENTRY_KEY.into(), entry_json);
    write_json_config(config_path, &config, dry_run)?;

    if !dry_run {
        term::ok(&format!("Written: {}", config_path.display()));
    }
    Ok(())
}

fn uninstall_json_mcp_servers(
    target: AgentTarget,
    config_path: &Path,
    dry_run: bool,
) -> Result<()> {
    println!();
    let mut config = load_json_config(config_path)?;

    let Some(servers) = config.get_mut("mcpServers").and_then(|v| v.as_object_mut()) else {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    };

    if servers.remove(ENTRY_KEY).is_none() {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    }

    write_json_config(config_path, &config, dry_run)?;
    if !dry_run {
        term::ok(&format!(
            "Removed \"{ENTRY_KEY}\" from {}",
            config_path.display()
        ));
    }
    let _ = target;
    println!();
    Ok(())
}

fn install_codex(entry: &McpServerEntry, dry_run: bool) -> Result<()> {
    let target = AgentTarget::Codex;
    let config_path = codex_config_path()?;

    println!();
    term::bold_line(&target.setup_title());
    println!();

    let mut doc = if config_path.exists() {
        let text = std::fs::read_to_string(&config_path)
            .with_context(|| format!("read {}", config_path.display()))?;
        text.parse::<toml::Table>()
            .with_context(|| format!("parse {} as TOML", config_path.display()))?
    } else {
        toml::Table::new()
    };

    let mcp_servers = doc
        .entry("mcp_servers")
        .or_insert_with(|| toml::Value::Table(toml::Table::new()))
        .as_table_mut()
        .ok_or_else(|| anyhow!("mcp_servers must be a TOML table"))?;

    let server = mcp_servers
        .entry(ENTRY_KEY)
        .or_insert_with(|| toml::Value::Table(toml::Table::new()));

    let server_table = server
        .as_table_mut()
        .ok_or_else(|| anyhow!("mcp_servers.{ENTRY_KEY} must be a TOML table"))?;

    server_table.insert("enabled".into(), toml::Value::Boolean(true));
    server_table.insert(
        "transport".into(),
        toml::Value::Table(toml::Table::from_iter([
            ("type".into(), toml::Value::String("stdio".into())),
            ("command".into(), toml::Value::String(entry.command.clone())),
            (
                "args".into(),
                toml::Value::Array(
                    entry
                        .args
                        .clone()
                        .unwrap_or_default()
                        .into_iter()
                        .map(toml::Value::String)
                        .collect(),
                ),
            ),
        ])),
    );
    if let Some(env) = &entry.env {
        let env_table = toml::Table::from_iter(
            env.iter()
                .map(|(k, v)| (k.clone(), toml::Value::String(v.clone()))),
        );
        server_table.insert("env".into(), toml::Value::Table(env_table));
    }

    let text = toml::to_string_pretty(&doc).context("serialize Codex config as TOML")? + "\n";
    term::info(&format!(
        "Adding \"{ENTRY_KEY}\" to {}.",
        config_path.display()
    ));
    write_text_config(&config_path, &text, dry_run)?;

    if !dry_run {
        term::ok(&format!("Written: {}", config_path.display()));
    }
    let _ = target;
    Ok(())
}

fn uninstall_codex(dry_run: bool) -> Result<()> {
    let config_path = codex_config_path()?;
    if !config_path.exists() {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    }

    let text = std::fs::read_to_string(&config_path)
        .with_context(|| format!("read {}", config_path.display()))?;
    let mut doc = text
        .parse::<toml::Table>()
        .with_context(|| format!("parse {} as TOML", config_path.display()))?;

    let Some(mcp_servers) = doc.get_mut("mcp_servers").and_then(|v| v.as_table_mut()) else {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    };

    if mcp_servers.remove(ENTRY_KEY).is_none() {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    }

    let text = toml::to_string_pretty(&doc).context("serialize Codex config as TOML")? + "\n";
    write_text_config(&config_path, &text, dry_run)?;
    if !dry_run {
        term::ok(&format!(
            "Removed \"{ENTRY_KEY}\" from {}",
            config_path.display()
        ));
    }
    println!();
    Ok(())
}

fn install_zed(entry: &ZedContextServerEntry, dry_run: bool) -> Result<()> {
    let target = AgentTarget::Zed;
    let config_path = zed_config_path()?;

    println!();
    term::bold_line(&target.setup_title());
    println!();

    let entry_json = serde_json::to_value(entry)?;
    let mut config = load_json_config(&config_path)?;
    let servers = config
        .as_object_mut()
        .ok_or_else(|| anyhow!("top-level Zed settings must be a JSON object"))?;

    let context_servers = servers
        .entry("context_servers")
        .or_insert_with(|| json!({}));

    let context_servers = context_servers
        .as_object_mut()
        .ok_or_else(|| anyhow!("context_servers must be a JSON object"))?;

    if let Some(existing) = context_servers.get(ENTRY_KEY) {
        if parse_zed_entry(existing)? == *entry {
            term::ok(&format!(
                "\"{ENTRY_KEY}\" is already up to date in {}",
                config_path.display()
            ));
            let _ = target;
            return Ok(());
        }
        term::info(&format!("Updating existing \"{ENTRY_KEY}\" entry."));
    } else {
        term::info(&format!(
            "Adding \"{ENTRY_KEY}\" to {}.",
            config_path.display()
        ));
    }

    context_servers.insert(ENTRY_KEY.into(), entry_json);
    write_json_config(&config_path, &config, dry_run)?;

    if !dry_run {
        term::ok(&format!("Written: {}", config_path.display()));
    }
    let _ = target;
    Ok(())
}

fn uninstall_zed(dry_run: bool) -> Result<()> {
    let config_path = zed_config_path()?;
    let mut config = load_json_config(&config_path)?;

    let Some(servers) = config
        .get_mut("context_servers")
        .and_then(|v| v.as_object_mut())
    else {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    };

    if servers.remove(ENTRY_KEY).is_none() {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    }

    write_json_config(&config_path, &config, dry_run)?;
    if !dry_run {
        term::ok(&format!(
            "Removed \"{ENTRY_KEY}\" from {}",
            config_path.display()
        ));
    }
    println!();
    Ok(())
}

fn install_opencode(entry: &OpenCodeMcpEntry, dry_run: bool) -> Result<()> {
    let target = AgentTarget::OpenCode;
    let config_path = opencode_config_path()?;

    println!();
    term::bold_line(&target.setup_title());
    println!();

    if !config_path.parent().is_some_and(|p| p.exists()) && !dry_run {
        term::warn(&format!(
            "{} config directory not found: {}",
            target.display_name(),
            config_path.parent().unwrap_or(Path::new(".")).display()
        ));
        term::info("It will be created.");
    }

    let entry_json = serde_json::to_value(entry)?;
    let mut config = load_json_config(&config_path)?;
    let root = config
        .as_object_mut()
        .ok_or_else(|| anyhow!("top-level OpenCode config must be a JSON object"))?;

    root.entry("$schema")
        .or_insert_with(|| json!("https://opencode.ai/config.json"));

    let mcp = root.entry("mcp").or_insert_with(|| json!({}));
    let mcp = mcp
        .as_object_mut()
        .ok_or_else(|| anyhow!("mcp must be a JSON object"))?;

    if let Some(existing) = mcp.get(ENTRY_KEY) {
        if parse_opencode_entry(existing)? == *entry {
            term::ok(&format!(
                "\"{ENTRY_KEY}\" is already up to date in {}",
                config_path.display()
            ));
            return Ok(());
        }
        term::info(&format!("Updating existing \"{ENTRY_KEY}\" entry."));
    } else {
        term::info(&format!(
            "Adding \"{ENTRY_KEY}\" to {}.",
            config_path.display()
        ));
    }

    mcp.insert(ENTRY_KEY.into(), entry_json);
    write_json_config(&config_path, &config, dry_run)?;

    if !dry_run {
        term::ok(&format!("Written: {}", config_path.display()));
    }
    Ok(())
}

fn uninstall_opencode(dry_run: bool) -> Result<()> {
    let config_path = opencode_config_path()?;
    let mut config = load_json_config(&config_path)?;

    let Some(mcp) = config.get_mut("mcp").and_then(|v| v.as_object_mut()) else {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    };

    if mcp.remove(ENTRY_KEY).is_none() {
        term::warn(&format!(
            "\"{ENTRY_KEY}\" was not found in {} — nothing to remove.",
            config_path.display()
        ));
        return Ok(());
    }

    write_json_config(&config_path, &config, dry_run)?;
    if !dry_run {
        term::ok(&format!(
            "Removed \"{ENTRY_KEY}\" from {}",
            config_path.display()
        ));
    }
    println!();
    Ok(())
}

/// Options for MCP install plus optional rules/hooks.
#[derive(Debug, Clone, Copy)]
pub struct InstallOptions {
    pub dry_run: bool,
    pub install_rules: bool,
    pub install_hooks: bool,
}

impl Default for InstallOptions {
    fn default() -> Self {
        Self {
            dry_run: false,
            install_rules: true,
            install_hooks: true,
        }
    }
}

pub fn install_target(target: AgentTarget, dry_run: bool) -> Result<()> {
    install_target_with(
        target,
        InstallOptions {
            dry_run,
            ..InstallOptions::default()
        },
    )
}

pub fn install_target_with(target: AgentTarget, opts: InstallOptions) -> Result<()> {
    let exe = std::env::current_exe().context("resolve path to this executable")?;
    match target {
        AgentTarget::Codex => install_codex(&mcp_entry(&exe), opts.dry_run)?,
        AgentTarget::Zed => install_zed(&zed_entry(&exe), opts.dry_run)?,
        AgentTarget::OpenCode => install_opencode(&opencode_entry(&exe), opts.dry_run)?,
        other => {
            let path = config_path_for(other)?;
            install_json_mcp_servers(other, &path, &mcp_entry(&exe), opts.dry_run)?;
        }
    }

    let guidance = crate::agent_guidance::GuidanceOptions {
        install_rules: opts.install_rules,
        install_hooks: opts.install_hooks,
        dry_run: opts.dry_run,
    };
    if guidance.install_rules || guidance.install_hooks {
        crate::agent_guidance::install_guidance(target, &exe, guidance)?;
    }
    print_next_steps(target);
    Ok(())
}

pub fn uninstall_target(target: AgentTarget, dry_run: bool) -> Result<()> {
    uninstall_target_with(
        target,
        InstallOptions {
            dry_run,
            ..InstallOptions::default()
        },
    )
}

pub fn uninstall_target_with(target: AgentTarget, opts: InstallOptions) -> Result<()> {
    match target {
        AgentTarget::Codex => uninstall_codex(opts.dry_run)?,
        AgentTarget::Zed => uninstall_zed(opts.dry_run)?,
        AgentTarget::OpenCode => uninstall_opencode(opts.dry_run)?,
        other => {
            let path = config_path_for(other)?;
            uninstall_json_mcp_servers(other, &path, opts.dry_run)?;
        }
    }

    let guidance = crate::agent_guidance::GuidanceOptions {
        install_rules: opts.install_rules,
        install_hooks: opts.install_hooks,
        dry_run: opts.dry_run,
    };
    if guidance.install_rules || guidance.install_hooks {
        crate::agent_guidance::uninstall_guidance(target, guidance)?;
    }
    Ok(())
}

/// Register with Cursor (backward-compatible alias).
#[allow(dead_code)]
pub fn install(dry_run: bool) -> Result<()> {
    install_target(AgentTarget::Cursor, dry_run)
}

/// Remove from Cursor (backward-compatible alias).
#[allow(dead_code)]
pub fn uninstall(dry_run: bool) -> Result<()> {
    uninstall_target(AgentTarget::Cursor, dry_run)
}

fn print_next_steps(target: AgentTarget) {
    println!();
    term::bold_line("Next steps:");
    match target {
        AgentTarget::Cursor => {
            term::info("1. Restart Cursor (or reload MCP servers via Settings → MCP).");
            term::info("2. Confirm \"prompt-compressor\" appears in the MCP panel.");
            term::info("3. Rules + sessionStart hook are installed under ~/.cursor/.");
            term::info(
                "Note: Cursor chat cannot rewrite prompts; use MCP compress_prompt for long context.",
            );
        }
        AgentTarget::ClaudeCode => {
            term::info("1. Restart Claude Code (or run /mcp to verify the connection).");
            term::info("2. Confirm \"prompt-compressor\" appears in the MCP server list.");
            term::info("3. Rules + UserPromptSubmit hook are installed under ~/.claude/.");
            term::info(
                "For real rewrite: tokens-compress proxy --upstream https://api.anthropic.com",
            );
            term::info("then set ANTHROPIC_BASE_URL=http://127.0.0.1:8787");
        }
        AgentTarget::Codex => {
            term::info("1. Restart Codex (or run `codex mcp list` to verify).");
            term::info("2. Confirm \"prompt-compressor\" appears among MCP servers.");
            term::info("3. AGENTS.md guidance was installed under ~/.codex/.");
            term::info("For real rewrite: tokens-compress proxy --upstream https://api.openai.com");
            term::info("then point Codex OpenAI base URL at http://127.0.0.1:8787/v1");
        }
        AgentTarget::Antigravity => {
            term::info("1. Restart Antigravity (or reload MCP servers from the agent panel).");
            term::info("2. Confirm \"prompt-compressor\" appears in MCP settings.");
            term::info("3. GEMINI.md guidance was installed under ~/.gemini/.");
        }
        AgentTarget::Windsurf => {
            term::info("1. Restart Windsurf (or reload the window).");
            term::info("2. Confirm \"prompt-compressor\" appears in Cascade MCP settings.");
            term::info("3. Always-on rules were installed under ~/.codeium/windsurf/rules/.");
        }
        AgentTarget::Zed => {
            term::info("1. Restart Zed (or reopen the Agent panel).");
            term::info("2. Confirm \"prompt-compressor\" appears under context servers.");
            term::info("3. AGENTS.md guidance was installed for Zed.");
        }
        AgentTarget::OpenCode => {
            term::info("1. Restart OpenCode (or run `opencode mcp list` to verify).");
            term::info("2. Confirm \"prompt-compressor\" appears among MCP servers.");
            term::info("3. AGENTS.md guidance was installed under ~/.config/opencode/.");
            term::info("For real rewrite: tokens-compress proxy --upstream https://api.openai.com");
            term::info("then point OpenCode's provider base URL at http://127.0.0.1:8787/v1");
        }
    }
    term::info("Long context: call compress_prompt (safe no-op under ~800 chars / ~200 tokens).");
    println!();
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

    pub fn bold_line(s: &str) {
        bold(s);
        println!();
    }

    pub fn ok(msg: &str) {
        if tty() {
            println!("\x1b[32m  ✓ \x1b[0m{msg}");
        } else {
            println!("  OK {msg}");
        }
    }

    pub fn warn(msg: &str) {
        if tty() {
            println!("\x1b[33m  ! \x1b[0m{msg}");
        } else {
            println!("  WARN {msg}");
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
    fn mcp_entry_uses_mcp_subcommand() {
        let entry = mcp_entry(Path::new("/usr/local/bin/token-compressor"));
        assert_eq!(entry.args, Some(vec!["mcp".into()]));
        assert_eq!(
            entry
                .env
                .as_ref()
                .and_then(|e| e.get("TC_MODEL_BASE_URL"))
                .map(String::as_str),
            Some(DEFAULT_MODEL_BASE_URL)
        );
    }

    #[test]
    fn zed_entry_requires_args_array() {
        let entry = zed_entry(Path::new("/usr/local/bin/token-compressor"));
        assert_eq!(entry.source, "custom");
        assert_eq!(entry.args, vec!["mcp"]);
    }

    #[test]
    fn opencode_entry_is_local_command_array() {
        let entry = opencode_entry(Path::new("/usr/local/bin/tokens-compress"));
        assert_eq!(entry.entry_type, "local");
        assert_eq!(entry.command, vec!["/usr/local/bin/tokens-compress", "mcp"]);
        assert_eq!(entry.enabled, Some(true));
        assert_eq!(
            entry
                .environment
                .as_ref()
                .and_then(|e| e.get("TC_MODEL_BASE_URL"))
                .map(String::as_str),
            Some(DEFAULT_MODEL_BASE_URL)
        );
    }

    #[test]
    fn config_paths_are_under_home() {
        let home = home_dir().unwrap();
        assert!(cursor_config_path().unwrap().starts_with(&home));
        assert!(claude_code_config_path().unwrap().starts_with(&home));
        assert!(codex_config_path().unwrap().starts_with(&home));
        assert!(antigravity_config_path().unwrap().starts_with(&home));
        assert!(windsurf_config_path().unwrap().starts_with(&home));
        assert!(opencode_config_path().unwrap().starts_with(&home));
    }
}
