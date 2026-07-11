# TokensCompressor

**Shrink LLM prompts without losing meaning.** TokensCompressor uses [LLMLingua-2](https://github.com/microsoft/LLMLingua) to keep the important tokens, cut cost and latency, and preserve semantics.

![App Screenshot](./Screenshot.png)

---

## Features

- **Meaning-preserving compression** — LLMLingua-2 keeps the important tokens; you control the rate
- **Interactive TUI** — compress in a full-screen terminal UI, or one-shot from the CLI
- **Agent-ready (MCP)** — one-command setup for Cursor, Claude Code, Codex, Windsurf, Zed, and more
- **Optional rewrite proxy** — compress long user messages before they hit OpenAI-compatible providers
- **Local HTTP API** — `tc-server` for scripts and integrations
- **Zero runtime deps** — pure Rust + statically linked ONNX Runtime; no Python, torch, or ORT install to run
- **Analyze Tokens**: - Analyze the tokens in a given prompt
- **Works offline** — default multilingual model is bundled with the curl install


---

## Quick start

```bash
# Install the app + bundled model (works offline)
curl -fsSL https://raw.githubusercontent.com/norbertkross/tokens_compressor/main/scripts/install_terminal.sh | bash

# Optional: also wire up Cursor (MCP + rules/hooks)
curl -fsSL https://raw.githubusercontent.com/norbertkross/tokens_compressor/main/scripts/install_terminal.sh | bash -s -- --cursor
```

Then:

```bash
tokens-compress                                          # interactive terminal UI
tokens-compress install-mcp --target cursor              # MCP + rules/hooks (Cursor)
tokens-compress install-mcp --target cursor --no-hooks   # MCP + rules, skip hooks
```

Hooks (and rules) install by default with `install-mcp` on Cursor and Claude Code. Use `--no-hooks` / `--no-rules` to skip. Other targets: `claude-code`, `codex`, `antigravity`, `windsurf`, `zed`.

### From source (clone)

Models are **not** in the git repo (too large). After you build:

```bash
cd terminal_app && cargo build --release
./target/release/tokens-compress setup          # downloads bert-base-multilingual (~178 MB)
./target/release/tokens-compress                # TUI
```

Optional higher-quality model: `tokens-compress setup --model xlm-roberta-large`.
Full build, layout, and ONNX re-export → **[Developer guide](docs/developer-guide.md)**

Full install, agent setup, proxy, and day-to-day usage → **[User guide](docs/user-guide.md)**

### Local checks (before push)

Run the same fmt / clippy / build / test checks as CI:

```bash
./scripts/check.sh           # full checks (matches GitHub Actions)
./scripts/check.sh --fast    # skip release builds (quicker)
./scripts/check.sh --fix     # apply rustfmt, then the rest
```

---

## How it fits your workflow

1. **Terminal / CLI** — compress text yourself in the TUI or with one-shot commands.
2. **Agents (MCP)** — register once with Cursor, Claude Code, Codex, Windsurf, Zed, or Antigravity. The agent is steered to call `compress_prompt` on long context. Rules/hooks install by default with `install-mcp`.
3. **Rewrite proxy (optional)** — for clients that can set a custom API base URL (e.g. Codex, Claude Code). Compresses long **user** messages before they hit your provider, and injects a terse-reply system instruction. Not started by a normal install; opt-in keep-alive is available if you want it.

```bash
# Example: OpenAI-compatible client → local proxy → provider
tokens-compress proxy install-service --upstream https://api.openai.com
# Point the client base URL at: http://127.0.0.1:8787/v1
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

More providers, keep-alive, and client wiring → [User guide — Rewrite proxy](docs/user-guide.md#rewrite-proxy-optional).

Details and examples: [User guide](docs/user-guide.md).

---

## Documentation

| Guide | Audience | Contents |
|---|---|---|
| **[User guide](docs/user-guide.md)** | Everyone using the app | Install, TUI, MCP agents, rules/hooks, proxy, CLI cheat sheet |
| **[Developer guide](docs/developer-guide.md)** | Contributors & integrators | Build, get models, ONNX export, HTTP API, tests, env vars |

---

## Requirements

**To run:** nothing extra — binaries are self-contained.

**To build from source:** Rust (stable), then `tokens-compress setup` to download the default model. Python 3.10+ only if you re-export ONNX models. See the [developer guide](docs/developer-guide.md).

---

## Notes

- Token counts use tiktoken (`o200k_base`) so numbers match typical downstream billing.
- LLMLingua-2 is **extractive** (drops tokens; does not rewrite prose).
- Inference is CPU-only (INT8 ONNX).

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

