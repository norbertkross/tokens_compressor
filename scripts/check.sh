#!/usr/bin/env bash
# Run the same Rust checks as .github/workflows/engine.yml locally.
#
# Usage:
#   ./scripts/check.sh           # fmt check, clippy, release build, tests
#   ./scripts/check.sh --fast    # skip release build (debug clippy/test only)
#   ./scripts/check.sh --fix    # cargo fmt (write) instead of --check
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
FAST=false
FIX=false

usage() {
  cat <<'EOF'
Run local CI checks for engine/ and terminal_app/

Options:
  --fast    Skip release builds (clippy + tests only; much quicker)
  --fix     Apply rustfmt instead of checking
  -h, --help
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --fast) FAST=true; shift ;;
    --fix) FIX=true; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 1 ;;
  esac
done

need_cmd() {
  if ! command -v "$1" >/dev/null 2>&1; then
    echo "Error: missing '$1'. Install Rust via https://rustup.rs" >&2
    exit 1
  fi
}

need_cmd cargo
need_cmd rustup

echo "==> ensuring rustfmt + clippy"
rustup component add rustfmt clippy >/dev/null

run_fmt() {
  local dir="$1"
  echo "==> fmt ($dir)"
  if $FIX; then
    (cd "$ROOT/$dir" && cargo fmt --all)
  else
    (cd "$ROOT/$dir" && cargo fmt --all -- --check)
  fi
}

run_clippy() {
  local dir="$1"
  echo "==> clippy ($dir)"
  if [[ "$dir" == "engine" ]]; then
    (cd "$ROOT/$dir" && cargo clippy --workspace --all-targets -- -D warnings)
  else
    (cd "$ROOT/$dir" && cargo clippy --all-targets -- -D warnings)
  fi
}

run_build() {
  local dir="$1"
  echo "==> build --release ($dir)"
  if [[ "$dir" == "engine" ]]; then
    (cd "$ROOT/$dir" && cargo build --workspace --release)
  else
    (cd "$ROOT/$dir" && cargo build --release)
  fi
}

run_test() {
  local dir="$1"
  echo "==> test ($dir)"
  # Parity test auto-skips without TC_TEST_MODEL_DIR (models aren't committed).
  if [[ "$dir" == "engine" ]]; then
    (cd "$ROOT/$dir" && cargo test --workspace)
  else
    (cd "$ROOT/$dir" && cargo test)
  fi
}

for dir in engine terminal_app; do
  run_fmt "$dir"
done

for dir in engine terminal_app; do
  run_clippy "$dir"
done

if ! $FAST; then
  for dir in engine terminal_app; do
    run_build "$dir"
  done
fi

for dir in engine terminal_app; do
  run_test "$dir"
done

echo
echo "All checks passed."
if $FAST; then
  echo "(used --fast: release builds were skipped)"
fi
