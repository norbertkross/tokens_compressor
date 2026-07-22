# TokensCompressor

**Shrink LLM prompts without losing meaning.** TokensCompressor uses [LLMLingua-2](https://github.com/microsoft/LLMLingua) to keep the important tokens, cut cost and latency, and preserve semantics.

![App Screenshot](./Screenshot.png)

## Features

- **Meaning-preserving compression** — LLMLingua-2 keeps the important tokens; you control the rate
- **Interactive TUI** — compress in a full-screen terminal UI, or one-shot from the CLI
- **Agent-ready (MCP)** — one-command setup for Cursor, Claude Code, Codex, Windsurf, Zed, OpenCode, and more
- **Optional rewrite proxy** — compress long user messages before they hit OpenAI-compatible providers
- **Local HTTP API** — `tc-server` for scripts and integrations
- **Zero runtime deps** — pure Rust + statically linked ONNX Runtime; no Python, torch, or ORT to run
- **Works offline** — default multilingual model is bundled with the curl install

---

## Quick start

```bash
# Install the app + bundled model (works offline)
curl -fsSL https://raw.githubusercontent.com/norbertkross/tokens_compressor/main/scripts/install_terminal.sh | bash

# Optional: also wire up one or more agents (MCP + rules/hooks)
curl -fsSL https://raw.githubusercontent.com/norbertkross/tokens_compressor/main/scripts/install_terminal.sh | bash -s -- --cursor
curl -fsSL https://raw.githubusercontent.com/norbertkross/tokens_compressor/main/scripts/install_terminal.sh | bash -s -- --cursor --opencode --zed
```

Installer flags: `--cursor`, `--claude-code`, `--codex`, `--antigravity`, `--windsurf`, `--zed`, `--opencode`.

```bash
tokens-compress                                          # interactive terminal UI
tokens-compress install-mcp --target cursor              # MCP + rules/hooks
tokens-compress install-mcp --target opencode            # MCP + AGENTS.md for OpenCode
tokens-compress install-mcp --target cursor --no-hooks   # MCP + rules, skip hooks
```

Hooks (and rules) install by default with `install-mcp` on Cursor and Claude Code. Use `--no-hooks` / `--no-rules` to skip. Or download a platform bundle from [GitHub Releases](https://github.com/norbertkross/tokens_compressor/releases).

---

## Terminal app (TUI)

```bash
tokens-compress
```

Type text + Enter to compress (default rate `0.5`). Type `/` for the command menu; Ctrl+shortcuts match the menu.

| Command | Description |
|---|---|
| `/help` | List commands |
| `/analyze [text]` | Token analysis (chars, words, tokens) |
| `/history` / `/stats` | Recent / aggregate compression stats |
| `/models` | Curated models + install status |
| `/setup <model_id>` | Download an extra model (e.g. `xlm-roberta-large`) |
| `/use <model_id>` | Switch active model |
| `/rate <0-1>` | Set compression rate |
| `/export` | Print last result as JSON |
| `/clear` / `/quit` | Clear terminal / exit |

| Model | Size (int8) | Bundled | Notes |
|---|---|---|---|
| `bert-base-multilingual` | ~178 MB | yes | Faster default |
| `xlm-roberta-large` | ~560 MB | no | Highest quality |

### One-shot CLI

```bash
tokens-compress "please kindly summarize the following document" --rate 0.4
cat long_prompt.txt | tokens-compress --target-tokens 200
tokens-compress prompt.txt --json
tokens-compress history
tokens-compress stats
```

`token-compressor` is a backward-compatible alias for the same binary.

---

## Connect your AI agent (MCP)

MCP runs as a headless process (`tokens-compress mcp`). Your IDE/agent starts it; you do not leave a terminal open for MCP.

```bash
tokens-compress install-mcp --target cursor
tokens-compress install-mcp --target claude-code
tokens-compress install-mcp --target codex
tokens-compress install-mcp --target opencode
# also: antigravity | windsurf | zed
```

Or with setup (model check + register): `tokens-compress setup --cursor --opencode`.

By default this also installs **rules** (and **hooks** on Cursor + Claude Code). Skip with `--no-rules` / `--no-hooks`. Remove everything we wrote with `--remove`.

| Agent | Config written |
|---|---|
| [Cursor](https://cursor.com) | `~/.cursor/mcp.json` (+ rules/hooks) |
| [Claude Code](https://code.claude.com) | `~/.claude.json` (+ rules/hooks) |
| [Codex](https://developers.openai.com/codex) | `~/.codex/config.toml` (+ `AGENTS.md`) |
| [OpenCode](https://opencode.ai) | `~/.config/opencode/opencode.json` (+ `AGENTS.md`) |
| [Antigravity](https://antigravity.google) | `~/.gemini/config/mcp_config.json` (+ `GEMINI.md`) |
| [Windsurf](https://windsurf.com) | `~/.codeium/windsurf/mcp_config.json` (+ rules) |
| [Zed](https://zed.dev) | Zed `settings.json` `context_servers` (+ `AGENTS.md`) |

On Windows, most paths use `%APPDATA%` / `%USERPROFILE%` equivalents. OpenCode uses `$XDG_CONFIG_HOME/opencode` (typically `~/.config/opencode`).

### What the agent gets

| Tool | Returns |
|---|---|
| `compress_prompt` | Compressed text only |
| `compress_prompt_with_stats` | JSON with text, savings, `reply_style` |

For long context (>~200 tokens / ~800 characters), the agent should call `compress_prompt` before reasoning. Short input is a safe no-op.

### Rules and hooks

| Target | Rules | Hooks |
|---|---|---|
| Cursor | `~/.cursor/rules/tokens-compress.mdc` | `sessionStart` under `~/.cursor/hooks/` |
| Claude Code | `~/.claude/rules/tokens-compress.md` | `UserPromptSubmit` (injects compressed context when long) |
| Codex / OpenCode / Antigravity / Zed | Marker block in `AGENTS.md` / `GEMINI.md` | — |
| Windsurf | Always-on rules file | — |

**Limit:** most IDE chats cannot replace the user prompt before the model sees it. Rules/hooks steer the agent to use MCP. For **true** wire-level savings, use the [rewrite proxy](#rewrite-proxy-optional).

### Manual MCP config

Register a stdio server named **`prompt-compressor`** that runs `tokens-compress mcp`.

**Cursor** — `~/.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "prompt-compressor": {
      "command": "/usr/local/bin/tokens-compress",
      "args": ["mcp"]
    }
  }
}
```

**OpenCode** — `~/.config/opencode/opencode.json`:

```json
{
  "$schema": "https://opencode.ai/config.json",
  "mcp": {
    "prompt-compressor": {
      "type": "local",
      "command": ["/usr/local/bin/tokens-compress", "mcp"],
      "enabled": true
    }
  }
}
```

**Codex** — `~/.codex/config.toml`:

```toml
[mcp_servers.prompt-compressor]
enabled = true

[mcp_servers.prompt-compressor.transport]
type = "stdio"
command = "/usr/local/bin/tokens-compress"
args = ["mcp"]
```

**Zed** — under `context_servers` (`args` is required):

```json
"context_servers": {
  "prompt-compressor": {
    "source": "custom",
    "command": "/usr/local/bin/tokens-compress",
    "args": ["mcp"]
  }
}
```

---

## Rewrite proxy (optional)

For clients that can set a custom API base URL (Codex, Claude Code, OpenAI-compatible SDKs). Compresses long **user** messages and injects a terse-reply system instruction. Auth headers are forwarded unchanged. Not started by a normal install.

```
Your client → local proxy (127.0.0.1:8787) → provider API
```

```bash
tokens-compress proxy --upstream https://api.openai.com

# Opt-in keep-alive (login + restart on crash)
tokens-compress proxy install-service --upstream https://api.openai.com
tokens-compress proxy status | stop | uninstall-service
```

| Provider | `--upstream` | Client base URL |
|---|---|---|
| OpenAI | `https://api.openai.com` | `http://127.0.0.1:8787/v1` |
| Anthropic | `https://api.anthropic.com` | `http://127.0.0.1:8787` (`ANTHROPIC_BASE_URL`) |
| OpenRouter | `https://openrouter.ai/api` | `http://127.0.0.1:8787/v1` |
| Groq | `https://api.groq.com/openai` | `http://127.0.0.1:8787/v1` |
| DeepSeek | `https://api.deepseek.com` | `http://127.0.0.1:8787/v1` |
| Together | `https://api.together.xyz` | `http://127.0.0.1:8787/v1` |
| Mistral | `https://api.mistral.ai` | `http://127.0.0.1:8787/v1` |
| xAI (Grok) | `https://api.x.ai` | `http://127.0.0.1:8787/v1` |
| Google Gemini (OpenAI compat) | `https://generativelanguage.googleapis.com/v1beta/openai` | `http://127.0.0.1:8787/v1` |
| Fireworks | `https://api.fireworks.ai/inference` | `http://127.0.0.1:8787/v1` |
| Perplexity | `https://api.perplexity.ai` | `http://127.0.0.1:8787/v1` |
| Ollama (local) | `http://127.0.0.1:11434` | `http://127.0.0.1:8787/v1` |

Cursor / Windsurf / Zed chat usually have no custom base URL — use MCP instead.

```python
from openai import OpenAI
client = OpenAI(api_key="sk-...", base_url="http://127.0.0.1:8787/v1")
```

---

## Command cheat sheet

| Command | Purpose |
|---|---|
| `tokens-compress` | Interactive TUI |
| `tokens-compress setup` | Optional model download |
| `tokens-compress setup --cursor --opencode` | Model check + agent MCP/rules |
| `tokens-compress install-mcp --target …` | MCP + rules/hooks for one agent |
| `tokens-compress install-mcp --no-rules --no-hooks` | MCP entry only |
| `tokens-compress install-mcp --remove` | Remove MCP + our rules/hooks |
| `tokens-compress mcp` | MCP server (stdio; started by the agent) |
| `tokens-compress proxy` | Foreground rewrite proxy |
| `tokens-compress proxy install-service` | Opt-in keep-alive |
| `tokens-compress history` / `stats` | Local compression history |
| `tokens-compress "text" --rate 0.5` | One-shot compress |

### Stats history

CLI, MCP, TUI, and proxy compressions append to a local history file (macOS example: `~/Library/Application Support/TokensCompressor/stats_history.json`). Each entry has a `source` (`cli`, `mcp`, `tui`, `proxy`). Cap: **500** entries. Override with `TC_STATS_HISTORY_FILE`.

---

## Troubleshooting

| Symptom | What to try |
|---|---|
| Agent has no `prompt-compressor` | Re-run `install-mcp`, restart/reload MCP, check PATH to the binary |
| Compression errors about missing model | Curl install should bundle the default; otherwise `tokens-compress setup` |
| Proxy not responding | Run `tokens-compress proxy` or `proxy status`; confirm client base URL |
| Want MCP only, no rules/hooks | `install-mcp --no-rules --no-hooks` |

---

## Build from source

**Requirements:** Rust (stable via [rustup](https://rustup.rs)). Python 3.10+ only if you re-export ONNX models. Runtime binaries need nothing else.

```bash
cd terminal_app && cargo build --release
./target/release/tokens-compress setup          # downloads bert-base-multilingual (~178 MB)
./target/release/tokens-compress                # TUI
./target/release/tokens-compress setup --cursor # or: ./scripts/install_mcp.sh
```

Optional higher-quality model: `tokens-compress setup --model xlm-roberta-large`.

```bash
# Engine workspace (tc-server, tc-mcp, token-compressor)
cd engine && cargo build --release && cargo test

# Local CI (same checks as GitHub Actions)
./scripts/check.sh           # fmt, clippy, release build, tests
./scripts/check.sh --fast    # skip release builds
./scripts/check.sh --fix     # apply rustfmt, then the rest
```

### Project layout

```
tokens_compressor/
├── engine/crates/
│   ├── core/         # shared types, tiktoken, policy
│   ├── compressor/   # ort inference + LLMLingua-2 + downloads
│   ├── server/       # axum HTTP API (tc-server)
│   ├── mcp/          # rmcp MCP server
│   └── cli/          # clap CLI + install-mcp + proxy
├── terminal_app/     # Ratatui TUI (tokens-compress)
├── scripts/          # installer, check.sh, ONNX export
└── models_onnx/      # exported ONNX (gitignored)
```

### Model search path

1. `$TC_MODELS_DIR`
2. Per-user `TokensCompressor/models` (from `setup`)
3. `./models_onnx` (local export)

**Re-export ONNX (contributors only):**

```bash
python3 -m venv .venv && source .venv/bin/activate
pip install -e ".[compress]"
python scripts/export_onnx.py --model bert-base-multilingual
python scripts/validate_parity.py   # optional
```

### Local HTTP API (`tc-server`)

```bash
cd engine && cargo run -p tc-server   # 127.0.0.1:8765
```

| Method | Path | Purpose |
|---|---|---|
| `GET` | `/health` | Liveness |
| `GET` | `/status` | Model state |
| `GET` / `POST` | `/models`, `/models/{id}/…` | List, download, select |
| `POST` | `/warmup` | Preload active model |
| `POST` | `/compress` | `{text, rate?, target_tokens?}` → result + diff |

### Environment variables

| Variable | Default | Purpose |
|---|---|---|
| `PROMPT_COMPRESSOR_HOST` / `PORT` | `127.0.0.1` / `8765` | HTTP API bind |
| `TC_MODELS_DIR` | _(search order)_ | `<model_id>/` folders |
| `TC_MODEL_BASE_URL` | Hugging Face buckets | On-demand downloads |
| `TC_STATS_HISTORY_FILE` | under app data dir | Compression history JSON |

### Implementation notes

- MCP tools: `compress_prompt` / `compress_prompt_with_stats`; under-threshold inputs (~200 tokens / ~800 chars) return unchanged.
- Installer: `engine/crates/cli/src/install_mcp.rs` + `agent_guidance.rs`.
- Proxy injects `REPLY_STYLE_HINT`; keep-alive via LaunchAgent / systemd user / Windows task.
- Token counts use tiktoken (`o200k_base`). LLMLingua-2 is **extractive** (drops tokens). Inference is CPU-only (INT8 ONNX, statically linked).

---

## Requirements

**To run:** nothing extra — binaries are self-contained.

**To build:** Rust (stable), then `tokens-compress setup` after clone. Python only for ONNX re-export.

---

If you found this project helpful, consider supporting future development:

<a href="https://buy.polar.sh/polar_cl_VpglM7Q5dOnCoTy4elSR5EzDJCC7WsXzBgN8h43M7K9">
  <img
    src="./buy_me_a_coffee_transparent.png"
    alt="Buy Me A Coffee"
    style="height:40px; width:auto; vertical-align:middle; border:1px solid #ddd; border-radius:6px; box-shadow:0 1px 4px #eee;"
  />
</a>

## License

MIT
