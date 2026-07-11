#!/usr/bin/env bash
# Dev helper: build from source, download model, register Cursor MCP.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN="$ROOT/engine/target/release/token-compressor"

cd "$ROOT/engine"
cargo build --release -p tc-cli

if [[ "${1:-}" == "--skip-setup" ]]; then
  shift
  "$BIN" install-mcp "$@"
else
  "$BIN" setup --cursor "$@"
fi
