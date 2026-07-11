# User guide

Install, run, and use TokensCompressor day to day. For building from source or contributing, see the [developer guide](developer-guide.md). Back to the [main README](../README.md).

---

## Install

### Recommended (curl)

```bash
# App + bundled default model (works offline)
curl -fsSL https://raw.githubusercontent.com/norbertkross/tokens_compressor/main/scripts/install_terminal.sh | bash

# Same install, and register one or more agents in one step
curl -fsSL https://raw.githubusercontent.com/norbertkross/tokens_compressor/main/scripts/install_terminal.sh | bash -s -- --cursor
curl -fsSL https://raw.githubusercontent.com/norbertkross/tokens_compressor/main/scripts/install_terminal.sh | bash -s -- --cursor --claude-code --codex
```

Supported installer flags: `--cursor`, `--claude-code`, `--codex`, `--antigravity`, `--windsurf`, `--zed`.

Or download a `tokens-compress-<platform>` bundle from [GitHub Releases](https://github.com/norbertkross/tokens_compressor/releases) and put `tokens-compress` on your `PATH`.

### After install

```bash
tokens-compress                          # open the terminal UI
tokens-compress install-mcp --target cursor   # if you skipped agent flags
```

Restart or reload MCP in your agent, then confirm **`prompt-compressor`** appears.

You do **not** need to run the rewrite proxy unless you want wire-level compression for Codex / Claude Code / similar clients (see [Rewrite proxy](#rewrite-proxy-optional)).

---

## Terminal app (TUI)

```bash
tokens-compress
```

- Type any text + Enter — compresses with the active model (default rate `0.5`).
- Type `/` — command menu (↑/↓, Enter).
- Ctrl+shortcuts match the menu (Ctrl+H help, Ctrl+M models, Ctrl+D setup, etc.).

| Command | Description |
|---|---|
| `/help` | List commands |
| `/compress` | Hint for direct text compression |
| `/analyze [text]` | Token analysis (chars, words, tokens) |
| `/history` | Recent compression stats |
| `/stats` | Aggregate KPIs |
| `/models` | Curated models + install status |
| `/setup <model_id>` | Download an extra model (e.g. `xlm-roberta-large`) |
| `/use <model_id>` | Switch active model |
| `/rate <0-1>` | Set compression rate |
| `/export` | Print last result as JSON |
| `/clear` | Clear the terminal |
| `/quit` | Exit |

The default model (`bert-base-multilingual`) is **bundled** with the curl install. Use `/setup` only for the larger optional model.

| Model | Size (int8) | Bundled | Notes |
|---|---|---|---|
| `bert-base-multilingual` | ~178 MB | yes | Faster default |
| `xlm-roberta-large` | ~560 MB | no | Highest quality |

---

## One-shot CLI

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

### Register an agent

```bash
tokens-compress install-mcp --target cursor
tokens-compress install-mcp --target claude-code
tokens-compress install-mcp --target codex
# also: antigravity | windsurf | zed
```

Or with setup (model check + register):

```bash
tokens-compress setup --cursor --claude-code
```

By default this also installs **rules** (and **hooks** on Cursor + Claude Code). Skip with `--no-rules` / `--no-hooks`. Remove everything we wrote with `--remove`.

| Agent | Config written |
|---|---|
| [Cursor](https://cursor.com) | `~/.cursor/mcp.json` (+ rules/hooks) |
| [Claude Code](https://code.claude.com) | `~/.claude.json` (+ rules/hooks) |
| [Codex](https://developers.openai.com/codex) | `~/.codex/config.toml` (+ `AGENTS.md`) |
| [Antigravity](https://antigravity.google) | `~/.gemini/config/mcp_config.json` (+ `GEMINI.md`) |
| [Windsurf](https://windsurf.com) | `~/.codeium/windsurf/mcp_config.json` (+ rules) |
| [Zed](https://zed.dev) | Zed `settings.json` `context_servers` (+ `AGENTS.md`) |

On Windows, paths use `%APPDATA%` / `%USERPROFILE%` equivalents.

### What the agent gets

| Tool | Returns |
|---|---|
| `compress_prompt` | Compressed text only |
| `compress_prompt_with_stats` | JSON with text, savings, `reply_style` |

For long context (>~200 tokens / ~800 characters), the agent should call `compress_prompt` before reasoning. Short input is a safe no-op (returned unchanged).

### Rules and hooks

| Target | Rules | Hooks |
|---|---|---|
| Cursor | `~/.cursor/rules/tokens-compress.mdc` | `sessionStart` under `~/.cursor/hooks/` |
| Claude Code | `~/.claude/rules/tokens-compress.md` | `UserPromptSubmit` (injects compressed context when long) |
| Codex / Antigravity / Zed | Marker block in `AGENTS.md` / `GEMINI.md` | — |
| Windsurf | Always-on rules file | — |

**Limit:** most IDE chats cannot replace the user prompt before the model sees it. Rules/hooks push the agent to use MCP. For **true** savings on the API wire, use the [rewrite proxy](#rewrite-proxy-optional).

### Manual MCP config

If you prefer to edit config yourself, register a stdio server named **`prompt-compressor`** that runs `tokens-compress mcp`. Examples:

**Cursor** — `~/.cursor/mcp.json`:

```json
{
  "mcpServers": {
    "prompt-compressor": {
      "command": "/usr/local/bin/tokens-compress",
      "args": ["mcp"],
      "env": {
        "TC_MODEL_BASE_URL": "https://huggingface.co/buckets/norbertaberor/tokens-compressor/resolve"
      }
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

**Zed** — under `context_servers` (note: `args` is required):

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

Use this when a client can point at a **local** API base URL. The app starts a process on your machine (`127.0.0.1:8787` by default). You do not need a public or cloud endpoint.

```
Your client → local proxy (127.0.0.1:8787) → provider API
```

Long **user** messages are compressed; system/tool message *content* is not compressed. On every chat rewrite, the proxy also injects a short **terse-reply** instruction into the system prompt (Anthropic top-level `system`, or an OpenAI-style `system` message) so the model keeps output short. Auth headers (`Authorization`, `x-api-key`, etc.) are forwarded unchanged — use your normal provider API key in the client.

### 1. Start the proxy (pick your provider)

Foreground (stops when you close the terminal):

```bash
tokens-compress proxy --upstream https://api.openai.com
```

Opt-in keep-alive (start at login + restart on crash — **not** installed by default):

```bash
tokens-compress proxy install-service --upstream https://api.openai.com
tokens-compress proxy status
tokens-compress proxy stop
tokens-compress proxy uninstall-service
```

Swap `--upstream` for your provider:

| Provider | `tokens-compress proxy … --upstream` |
|---|---|
| [OpenAI](https://platform.openai.com) | `https://api.openai.com` |
| [Anthropic](https://www.anthropic.com) | `https://api.anthropic.com` |
| [OpenRouter](https://openrouter.ai) | `https://openrouter.ai/api` |
| [Groq](https://groq.com) | `https://api.groq.com/openai` |
| [DeepSeek](https://www.deepseek.com) | `https://api.deepseek.com` |
| [Together AI](https://www.together.ai) | `https://api.together.xyz` |
| [Mistral](https://mistral.ai) | `https://api.mistral.ai` |
| [xAI (Grok)](https://x.ai) | `https://api.x.ai` |
| [Google Gemini](https://ai.google.dev) (OpenAI-compatible) | `https://generativelanguage.googleapis.com/v1beta/openai` |
| [Fireworks](https://fireworks.ai) | `https://api.fireworks.ai/inference` |
| [Perplexity](https://www.perplexity.ai) | `https://api.perplexity.ai` |
| Local [Ollama](https://ollama.com) | `http://127.0.0.1:11434` |

Examples:

```bash
tokens-compress proxy install-service --upstream https://openrouter.ai/api
tokens-compress proxy install-service --upstream https://api.groq.com/openai
tokens-compress proxy install-service --upstream https://api.anthropic.com
tokens-compress proxy --upstream http://127.0.0.1:11434   # Ollama on this machine
```

Any other OpenAI-compatible host works the same: set `--upstream` to the provider origin (without a trailing `/v1` if your client already requests `/v1/...`).

### 2. Point your client at the local proxy

| Client / SDK style | Set base URL to | Notes |
|---|---|---|
| Codex / OpenAI SDK / most “OpenAI-compatible” apps | `http://127.0.0.1:8787/v1` | Keep your provider API key in the client |
| Claude Code / Anthropic SDK | `http://127.0.0.1:8787` | e.g. `ANTHROPIC_BASE_URL=http://127.0.0.1:8787` |
| Cursor / Windsurf / Zed chat | — | Usually no custom base URL — use [MCP](#connect-your-ai-agent-mcp) instead |

**OpenAI Python SDK example:**

```python
from openai import OpenAI

client = OpenAI(
    api_key="sk-...",  # your real provider key
    base_url="http://127.0.0.1:8787/v1",
)
```

**curl check** (proxy must be running; key is your provider key):

```bash
curl -s http://127.0.0.1:8787/v1/chat/completions \
  -H "Authorization: Bearer $OPENAI_API_KEY" \
  -H "content-type: application/json" \
  -d '{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hi"}]}'
```

Azure OpenAI and other hosts with custom path prefixes may need a matching `--upstream` (resource host only) so that the client’s `/openai/deployments/...` path still lines up — if unsure, prefer MCP for those setups.

---

## Command cheat sheet

| Command | Purpose |
|---|---|
| `tokens-compress` | Interactive TUI |
| `tokens-compress setup` | Optional model download |
| `tokens-compress setup --cursor` | Model check + Cursor MCP/rules/hooks |
| `tokens-compress install-mcp --target …` | MCP + rules/hooks for one agent |
| `tokens-compress install-mcp --no-rules --no-hooks` | MCP entry only |
| `tokens-compress install-mcp --remove` | Remove MCP + our rules/hooks |
| `tokens-compress mcp` | MCP server (stdio; usually started by the agent) |
| `tokens-compress proxy` | Foreground rewrite proxy |
| `tokens-compress proxy install-service` | Opt-in keep-alive |
| `tokens-compress history` / `stats` | Local compression history |
| `tokens-compress "text" --rate 0.5` | One-shot compress |

---

## Stats history

CLI, MCP, TUI, and proxy compressions append to a local history file (macOS example):

`~/Library/Application Support/TokensCompressor/stats_history.json`

Each entry has a `source` field: `cli`, `mcp`, `tui`, or `proxy`. History keeps up to **500** entries. Override path with `TC_STATS_HISTORY_FILE`.

```bash
tokens-compress history
tokens-compress history --json
tokens-compress stats
tokens-compress history --clear
```

`/stats` and `/history` in the TUI read the same file and show a **by source** breakdown.
---

## Troubleshooting

| Symptom | What to try |
|---|---|
| Agent has no `prompt-compressor` | Re-run `install-mcp`, restart/reload MCP, check PATH to the binary |
| Compression errors about missing model | Curl install should bundle the default; otherwise `tokens-compress setup` |
| Proxy not responding | Run `tokens-compress proxy` or `proxy status`; confirm client base URL |
| Want MCP only, no rules/hooks | `install-mcp --no-rules --no-hooks` |
