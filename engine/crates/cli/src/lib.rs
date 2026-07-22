//! Shared CLI: setup, MCP install, MCP server, compression, proxy, and stats.
//!
//! Used by `token-compressor` and `tokens-compress` (unified terminal + MCP binary).

pub mod agent_guidance;
pub mod history;
pub mod install_mcp;
pub mod proxy;
pub mod proxy_service;

use std::io::Read;
use std::net::SocketAddr;
use std::path::Path;

use anyhow::{anyhow, Result};
use clap::{Parser, Subcommand};
use history::{run_history, run_stats, save_compression_stats};
use install_mcp::{AgentTarget, InstallOptions};
use tc_compressor::{
    default_setup_model, is_available, model_info, model_missing_message, setup_model, Engine,
};
use tc_core::sources;
use tc_core::MIN_COMPRESS_CHARS;

/// Any argument after the binary name means CLI mode (subcommand, flag, or
/// one-shot text). Bare `tokens-compress` with no args launches the TUI.
pub fn is_cli_invocation(args: &[std::ffi::OsString]) -> bool {
    args.len() > 1
}

#[cfg(test)]
mod cli_routing_tests {
    use super::is_cli_invocation;
    use std::ffi::OsString;

    fn args(parts: &[&str]) -> Vec<OsString> {
        parts.iter().map(|s| OsString::from(*s)).collect()
    }

    #[test]
    fn bare_binary_is_tui() {
        assert!(!is_cli_invocation(&args(&["tokens-compress"])));
    }

    #[test]
    fn positional_text_is_cli() {
        assert!(is_cli_invocation(&args(&[
            "tokens-compress",
            "long prompt here",
            "--rate",
            "0.5"
        ])));
    }

    #[test]
    fn subcommand_is_cli() {
        assert!(is_cli_invocation(&args(&["tokens-compress", "proxy"])));
    }

    #[test]
    fn flag_only_is_cli() {
        assert!(is_cli_invocation(&args(&["tokens-compress", "--help"])));
    }
}

#[derive(Parser, Debug)]
#[command(
    name = "tokens-compress",
    about = "Compress LLM prompts with LLMLingua-2 (pure Rust).",
    version
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Text to compress, or a path to a file. If omitted, reads from stdin.
    #[arg(value_name = "TEXT_OR_FILE")]
    text: Option<String>,

    /// Fraction of tokens to keep (0-1, lower = more aggressive).
    #[arg(long, default_value_t = 0.5)]
    rate: f64,

    /// Aim for this many tokens (overrides --rate).
    #[arg(long)]
    target_tokens: Option<i64>,

    /// Emit the full result (stats + diff) as JSON.
    #[arg(long)]
    json: bool,

    /// Print token savings to stderr.
    #[arg(long)]
    stats: bool,
}

#[derive(Subcommand, Debug)]
enum Commands {
    /// Download an optional compression model. The default is bundled with the curl install.
    Setup {
        /// Model to download (default: bert-base-multilingual).
        #[arg(long, default_value = default_setup_model())]
        model: String,
        /// Also register the MCP server in Cursor's mcp.json.
        #[arg(long)]
        cursor: bool,
        /// Also register the MCP server for Claude Code (~/.claude.json).
        #[arg(long)]
        claude_code: bool,
        /// Also register the MCP server for OpenAI Codex (~/.codex/config.toml).
        #[arg(long)]
        codex: bool,
        /// Also register the MCP server for Google Antigravity.
        #[arg(long)]
        antigravity: bool,
        /// Also register the MCP server for Windsurf.
        #[arg(long)]
        windsurf: bool,
        /// Also register the MCP server for Zed (context_servers in settings.json).
        #[arg(long)]
        zed: bool,
        /// Also register the MCP server for OpenCode (~/.config/opencode/opencode.json).
        #[arg(long)]
        opencode: bool,
        /// Skip installing agent rules (rules are installed by default).
        #[arg(long = "no-rules")]
        no_rules: bool,
        /// Skip installing hooks (hooks are installed by default where supported).
        #[arg(long = "no-hooks")]
        no_hooks: bool,
    },
    /// Add or update the TokensCompressor MCP entry for an agent CLI or IDE.
    InstallMcp {
        /// Agent or IDE to configure.
        #[arg(long, value_enum, default_value_t = AgentTarget::Cursor)]
        target: AgentTarget,
        /// Preview changes without writing.
        #[arg(long)]
        dry_run: bool,
        /// Remove the entry instead of installing.
        #[arg(long)]
        remove: bool,
        /// Skip installing agent rules (rules are installed by default).
        #[arg(long = "no-rules")]
        no_rules: bool,
        /// Skip installing hooks (hooks are installed by default where supported).
        #[arg(long = "no-hooks")]
        no_hooks: bool,
    },
    /// Run the Model Context Protocol server on stdio.
    Mcp,
    /// OpenAI/Anthropic rewrite proxy (foreground run, or opt-in keep-alive service).
    Proxy {
        #[command(subcommand)]
        action: Option<ProxyAction>,
        /// Listen address (host:port).
        #[arg(long, default_value = "127.0.0.1:8787", global = true)]
        listen: String,
        /// Upstream API base URL (e.g. https://api.openai.com or https://api.anthropic.com).
        #[arg(long, default_value = "https://api.openai.com", global = true)]
        upstream: String,
        /// Fraction of tokens to keep when compressing (0-1).
        #[arg(long, default_value_t = 0.5, global = true)]
        rate: f64,
        /// Only compress user messages at or above this character count.
        #[arg(long, default_value_t = MIN_COMPRESS_CHARS, global = true)]
        min_chars: usize,
    },
    /// Show recent compression stats history (CLI, MCP, TUI, proxy).
    History {
        /// Maximum entries to show.
        #[arg(long, default_value_t = 20)]
        limit: usize,
        /// Emit the history as JSON.
        #[arg(long)]
        json: bool,
        /// Delete the stats history file.
        #[arg(long)]
        clear: bool,
    },
    /// Show aggregate stats from the history file.
    Stats {
        /// Emit aggregate stats as JSON.
        #[arg(long)]
        json: bool,
    },
}

#[derive(Subcommand, Debug)]
enum ProxyAction {
    /// Run the proxy in the foreground (default when no subcommand is given).
    Run,
    /// Opt-in: install a user-level service that starts at login and restarts on crash.
    InstallService,
    /// Remove the keep-alive service and stop it.
    UninstallService,
    /// Stop the service now (remains installed; starts again at next login).
    Stop,
    /// Show install state and whether /health responds.
    Status,
}

fn read_input(text_arg: Option<&str>) -> Result<String> {
    if let Some(t) = text_arg {
        let p = Path::new(t);
        if p.is_file() {
            return Ok(std::fs::read_to_string(p)?);
        }
        return Ok(t.to_string());
    }
    let mut buf = String::new();
    std::io::stdin().read_to_string(&mut buf)?;
    Ok(buf)
}

fn run_compress(args: &Cli) -> Result<()> {
    let text = read_input(args.text.as_deref())?;
    if text.trim().is_empty() {
        return Err(anyhow!(
            "No input text provided (pass text, a file path, or pipe via stdin)."
        ));
    }

    let model_id = default_setup_model();
    if !is_available(model_id) {
        return Err(anyhow!(model_missing_message(model_id)));
    }

    let engine = Engine::new();
    let result = engine.compress(&text, args.rate, args.target_tokens, None, true)?;

    let model_name = model_info(model_id).map(|m| m.label).unwrap_or(model_id);
    save_compression_stats(&result, sources::CLI, model_id, model_name);

    if args.json {
        println!("{}", serde_json::to_string_pretty(&result)?);
    } else {
        println!("{}", result.compressed_text);
    }

    if args.stats || !args.json {
        let pct = result.tokens_saved_ratio * 100.0;
        eprintln!(
            "[{} -> {} tokens | saved {} ({:.1}%)]",
            result.original.tokens, result.compressed.tokens, result.tokens_saved, pct
        );
    }
    Ok(())
}

fn setup_agent_targets(targets: &[AgentTarget], opts: InstallOptions) -> Result<()> {
    for target in targets {
        install_mcp::install_target_with(*target, opts)?;
    }
    Ok(())
}

/// Run CLI mode (subcommands, one-shot compression, or --help).
pub fn run() -> Result<()> {
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Setup {
            model,
            cursor,
            claude_code,
            codex,
            antigravity,
            windsurf,
            zed,
            opencode,
            no_rules,
            no_hooks,
        }) => {
            setup_model(&model)?;
            let mut targets = Vec::new();
            if cursor {
                targets.push(AgentTarget::Cursor);
            }
            if claude_code {
                targets.push(AgentTarget::ClaudeCode);
            }
            if codex {
                targets.push(AgentTarget::Codex);
            }
            if antigravity {
                targets.push(AgentTarget::Antigravity);
            }
            if windsurf {
                targets.push(AgentTarget::Windsurf);
            }
            if zed {
                targets.push(AgentTarget::Zed);
            }
            if opencode {
                targets.push(AgentTarget::OpenCode);
            }
            setup_agent_targets(
                &targets,
                InstallOptions {
                    dry_run: false,
                    install_rules: !no_rules,
                    install_hooks: !no_hooks,
                },
            )?;
        }
        Some(Commands::InstallMcp {
            target,
            dry_run,
            remove,
            no_rules,
            no_hooks,
        }) => {
            let opts = InstallOptions {
                dry_run,
                install_rules: !no_rules,
                install_hooks: !no_hooks,
            };
            if remove {
                install_mcp::uninstall_target_with(target, opts)?;
            } else {
                install_mcp::install_target_with(target, opts)?;
            }
        }
        Some(Commands::Mcp) => {
            tokio::runtime::Runtime::new()?
                .block_on(tc_mcp::run_stdio_server())
                .map_err(|e| anyhow!(e))?;
        }
        Some(Commands::Proxy {
            action,
            listen,
            upstream,
            rate,
            min_chars,
        }) => {
            let listen: SocketAddr = listen
                .parse()
                .map_err(|e| anyhow!("invalid --listen address: {e}"))?;
            let config = proxy::ProxyConfig {
                listen,
                upstream,
                rate,
                min_chars,
            };
            match action.unwrap_or(ProxyAction::Run) {
                ProxyAction::Run => {
                    tokio::runtime::Runtime::new()?
                        .block_on(proxy::run_proxy(config))
                        .map_err(|e| anyhow!(e))?;
                }
                ProxyAction::InstallService => proxy_service::install_service(&config)?,
                ProxyAction::UninstallService => proxy_service::uninstall_service()?,
                ProxyAction::Stop => proxy_service::stop_service()?,
                ProxyAction::Status => proxy_service::status_service()?,
            }
        }
        Some(Commands::History { limit, json, clear }) => run_history(limit, json, clear)?,
        Some(Commands::Stats { json }) => run_stats(json)?,
        None => run_compress(&cli)?,
    }

    Ok(())
}
