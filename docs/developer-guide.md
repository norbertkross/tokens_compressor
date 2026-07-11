# Developer guide

Build, layout, models, HTTP API, and tests. For install and day-to-day use, see the [user guide](user-guide.md). Back to the [main README](../README.md).

---

## Requirements

| Requirement | Version | Needed for |
|---|---|---|
| Rust toolchain | stable ([rustup](https://rustup.rs)) | Engine + terminal app |
| Network (once) | — | `tokens-compress setup` downloads the default model after clone |
| Python | 3.10+ | **Optional** — only if you re-export ONNX from PyTorch |

Runtime binaries need no Python, torch, or system ONNX Runtime. Inference is CPU-only (INT8).

---

## Project layout

```
tokens_compressor/
├── engine/                 # pure-Rust compression engine (Cargo workspace)
│   └── crates/
│       ├── core/           # shared types, word diff, tiktoken, policy
│       ├── compressor/     # ort inference + LLMLingua-2 + registry/download
│       ├── server/         # axum HTTP API (tc-server)
│       ├── mcp/            # rmcp MCP server (tc-mcp)
│       └── cli/            # clap CLI + install-mcp + proxy (+ keep-alive service)
├── terminal_app/           # Ratatui interactive terminal (tokens-compress)
├── scripts/
│   ├── check.sh            # local CI: fmt, clippy, build, test
│   ├── export_onnx.py      # build-time: torch → ONNX + INT8
│   ├── validate_parity.py  # build-time: ONNX + algorithm parity
│   ├── install_terminal.sh # curl installer
│   └── stage_terminal_release.sh
├── models_onnx/<id>/       # exported ONNX models (gitignored, large)
├── src/prompt_compressor/  # legacy Python (build-time / reference)
├── docs/
│   ├── user-guide.md
│   └── developer-guide.md
└── pyproject.toml
```

---

## Build the Rust engine

```bash
cd engine
cargo build --release        # tc-server, tc-mcp, token-compressor
cargo test                   # unit tests
```

The first build downloads a prebuilt ONNX Runtime and links it statically.

Unified terminal binary:

```bash
cd terminal_app && cargo build --release
# → terminal_app/target/release/tokens-compress
```

### Local CI checks (before push)

Mirrors `.github/workflows/engine.yml` for `engine/` and `terminal_app/`:

```bash
./scripts/check.sh           # fmt, clippy, release build, tests
./scripts/check.sh --fast    # skip release builds (quicker)
./scripts/check.sh --fix     # apply rustfmt, then the rest
```

---

## Get a model (required after clone)

`models/` and `models_onnx/` are gitignored — a fresh clone has **no** compression weights. Pick one path:

### Option A — download (recommended)

After building `tokens-compress` (or `token-compressor` from the engine workspace):

```bash
./terminal_app/target/release/tokens-compress setup
# same as: … setup --model bert-base-multilingual   (~178 MB)

# Optional higher-quality model:
./terminal_app/target/release/tokens-compress setup --model xlm-roberta-large   # ~560 MB
```

Files land under the per-user data dir (`TokensCompressor/models/<id>/`). Override the download host with `TC_MODEL_BASE_URL` if needed.

Then run:

```bash
./terminal_app/target/release/tokens-compress
# or one-shot:
./terminal_app/target/release/tokens-compress "long prompt here" --rate 0.5
```

Dev MCP registration (after the model is present):

```bash
./terminal_app/target/release/tokens-compress setup --cursor
# or: ./scripts/install_mcp.sh
```

### Option B — export from PyTorch (contributors)

Use this only to rebuild ONNX yourself (parity checks, new models). Most users should use Option A.

```bash
python3 -m venv .venv && source .venv/bin/activate
pip install -e ".[compress]"            # torch + transformers + onnxruntime + llmlingua

python scripts/export_onnx.py --model bert-base-multilingual   # → models_onnx/<id>/
python scripts/validate_parity.py                              # optional parity check
```

Writes `model.int8.onnx`, `model.onnx`, `tokenizer.json`, and `export_meta.json` under `models_onnx/<model_id>/`.

### Model search path

At runtime the engine looks for `<model_id>/` in this order:

1. `$TC_MODELS_DIR` (explicit override)
2. Per-user `TokensCompressor/models` (downloads from `setup`)
3. `./models_onnx` (local export from Option B)

---

## Local HTTP API (`tc-server`)

```bash
cd engine && cargo run -p tc-server
# default: 127.0.0.1:8765
```

| Method | Path | Purpose |
|---|---|---|
| `GET` | `/health` | Liveness |
| `GET` | `/status` | Model state, active model, device, tokenizer |
| `GET` | `/models` | Models + download status |
| `POST` | `/models/{id}/download` | Start download |
| `GET` | `/models/{id}/progress` | Download progress |
| `POST` | `/models/{id}/select` | Activate model |
| `POST` | `/warmup` | Preload active model |
| `POST` | `/compress` | `{text, rate?, target_tokens?, force_digits?}` → result + diff |

```bash
curl -s localhost:8765/compress \
  -H 'content-type: application/json' \
  -d '{"text":"please kindly summarize this document for me","rate":0.5}' \
  | python -m json.tool
```

### Environment variables

| Variable | Default | Purpose |
|---|---|---|
| `PROMPT_COMPRESSOR_HOST` | `127.0.0.1` | HTTP API bind address |
| `PROMPT_COMPRESSOR_PORT` | `8765` | HTTP API bind port |
| `TC_MODELS_DIR` | _(resolution order)_ | Directory of `<model_id>/` folders |
| `TC_MODEL_BASE_URL` | Hugging Face buckets URL | On-demand model downloads |
| `TC_STATS_HISTORY_FILE` | under app data dir | Compression history JSON |

The rewrite proxy (`tokens-compress proxy`) is separate from `tc-server`: it speaks OpenAI/Anthropic chat shapes and rewrites long user messages before forwarding upstream. See the [user guide](user-guide.md#rewrite-proxy-optional).

---

## MCP and agent guidance (implementation notes)

- MCP crate: `engine/crates/mcp` — tools `compress_prompt` / `compress_prompt_with_stats`, server instructions from `tc_core::COMPRESS_GUIDANCE`.
- Under-threshold inputs (`MIN_COMPRESS_TOKENS` = 200, or `MIN_COMPRESS_CHARS` = 800 for proxy `--min-chars`) return unchanged and skip history.
- Installer: `engine/crates/cli/src/install_mcp.rs` + `agent_guidance.rs` (rules/hooks for all six targets).
- Proxy: `engine/crates/cli/src/proxy.rs` (compresses user messages + injects `REPLY_STYLE_HINT`); opt-in keep-alive: `proxy_service.rs` (LaunchAgent / systemd user / Windows task).

---

## Tests

```bash
cd engine && cargo test

# Algorithm parity vs original llmlingua (needs exported model + Python env for refs):
TC_TEST_MODEL_DIR="$PWD/../models_onnx/bert-base-multilingual" \
  cargo test -p tc-compressor --test parity
```

Useful focused crates:

```bash
cargo test -p tc-core -p tc-mcp -p tc-cli --lib
```

---

## Notes & limitations

- Token counts use a tiktoken port (`o200k_base`) so numbers reflect typical downstream billing, not LLMLingua’s internal tokenizer.
- LLMLingua-2 is **extractive**: mostly deletions in the diff.
- The Rust port is validated byte-for-byte against the original algorithm on the fp32 model (`scripts/validate_parity.py`). The bundled **int8** model is ~4× smaller and near-identical (quantization can flip occasional borderline words).
- Inference is CPU-only; ONNX Runtime is statically linked into the binaries.
