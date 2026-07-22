#!/usr/bin/env bash
# Install TokensCompress — interactive terminal app + MCP server (unified binary).
#
# Usage:
#   curl -fsSL .../install_terminal.sh | bash
#   curl -fsSL .../install_terminal.sh | bash -s -- --cursor
#   curl -fsSL .../install_terminal.sh | bash -s -- --cursor --claude-code --zed --opencode
set -euo pipefail

REPO="${TOKENS_COMPRESS_REPO:-norbertkross/tokens_compressor}"
INSTALL_DIR="${TOKENS_COMPRESS_INSTALL_DIR:-$HOME/.local/bin}"
SHARE_DIR="${TOKENS_COMPRESS_SHARE_DIR:-$HOME/.local/share/tokens-compress}"
BINARY_NAME="tokens-compress"

MCP_CURSOR=false
MCP_CLAUDE_CODE=false
MCP_CODEX=false
MCP_ANTIGRAVITY=false
MCP_WINDSURF=false
MCP_ZED=false
MCP_OPENCODE=false

usage() {
  cat <<'EOF'
TokensCompress installer

Options:
  --cursor         Register MCP + rules/hooks for Cursor
  --claude-code    Register MCP + rules/hooks for Claude Code
  --codex          Register MCP + rules for Codex
  --antigravity    Register MCP + rules for Google Antigravity
  --windsurf       Register MCP + rules for Windsurf
  --zed            Register MCP + rules for Zed
  --opencode       Register MCP + rules for OpenCode
  -h, --help       Show this help

install-mcp also writes agent rules (and hooks where supported) by default.
The default model is bundled — compression and MCP work offline after install.
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --cursor) MCP_CURSOR=true; shift ;;
    --claude-code) MCP_CLAUDE_CODE=true; shift ;;
    --codex) MCP_CODEX=true; shift ;;
    --antigravity) MCP_ANTIGRAVITY=true; shift ;;
    --windsurf) MCP_WINDSURF=true; shift ;;
    --zed) MCP_ZED=true; shift ;;
    --opencode) MCP_OPENCODE=true; shift ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 1 ;;
  esac
done

detect_target() {
  local os arch
  os="$(uname -s)"
  arch="$(uname -m)"
  case "$os" in
    Linux)
      case "$arch" in
        x86_64|amd64) echo "x86_64-unknown-linux-gnu" ;;
        aarch64|arm64) echo "aarch64-unknown-linux-gnu" ;;
        *) echo "unsupported-linux-$arch" >&2; return 1 ;;
      esac
      ;;
    Darwin)
      case "$arch" in
        x86_64) echo "x86_64-apple-darwin" ;;
        arm64|aarch64) echo "aarch64-apple-darwin" ;;
        *) echo "unsupported-macos-$arch" >&2; return 1 ;;
      esac
      ;;
    MINGW*|MSYS*|CYGWIN*)
      echo "x86_64-pc-windows-msvc"
      ;;
    *)
      echo "unsupported-os-$os" >&2
      return 1
      ;;
  esac
}

latest_release_tag() {
  curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" \
    | grep '"tag_name"' \
    | head -1 \
    | cut -d'"' -f4
}

install_bundle() {
  local bundle_name="$1"
  local extracted="$2"
  local bundle_path="$extracted/$bundle_name"

  if [[ ! -d "$bundle_path" ]]; then
    echo "Error: expected bundle directory $bundle_name in archive" >&2
    exit 1
  fi

  mkdir -p "$SHARE_DIR" "$INSTALL_DIR"
  rm -rf "$SHARE_DIR"
  cp -a "$bundle_path/." "$SHARE_DIR/"

  case "$target" in
    *windows*)
      local dest="$INSTALL_DIR/$BINARY_NAME.exe"
      rm -f "$dest"
      cp "$SHARE_DIR/$BINARY_NAME.exe" "$dest"
      ;;
    *)
      ln -sf "$SHARE_DIR/$BINARY_NAME" "$INSTALL_DIR/$BINARY_NAME"
      # Backward-compatible alias for existing MCP configs.
      ln -sf "$SHARE_DIR/$BINARY_NAME" "$INSTALL_DIR/token-compressor"
      ;;
  esac
}

register_mcp() {
  local bin="$INSTALL_DIR/$BINARY_NAME"
  case "$target" in
    *windows*) bin="$INSTALL_DIR/$BINARY_NAME.exe" ;;
  esac

  if [[ ! -x "$bin" && ! -f "$bin" ]]; then
    echo "Error: binary not found at $bin" >&2
    exit 1
  fi

  if $MCP_CURSOR; then
    echo "Registering MCP with Cursor…"
    "$bin" install-mcp --target cursor
  fi
  if $MCP_CLAUDE_CODE; then
    echo "Registering MCP with Claude Code…"
    "$bin" install-mcp --target claude-code
  fi
  if $MCP_CODEX; then
    echo "Registering MCP with Codex…"
    "$bin" install-mcp --target codex
  fi
  if $MCP_ANTIGRAVITY; then
    echo "Registering MCP with Antigravity…"
    "$bin" install-mcp --target antigravity
  fi
  if $MCP_WINDSURF; then
    echo "Registering MCP with Windsurf…"
    "$bin" install-mcp --target windsurf
  fi
  if $MCP_ZED; then
    echo "Registering MCP with Zed…"
    "$bin" install-mcp --target zed
  fi
  if $MCP_OPENCODE; then
    echo "Registering MCP with OpenCode…"
    "$bin" install-mcp --target opencode
  fi
}

main() {
  echo "TokensCompress — AI Token Optimization Terminal"
  echo

  local target
  target="$(detect_target)" || {
    echo "Error: unsupported platform. Build from source:"
    echo "  cd terminal_app && cargo build --release"
    exit 1
  }

  local tag url archive extracted bundle_name
  tag="$(latest_release_tag)"
  if [[ -z "$tag" ]]; then
    echo "Error: could not resolve latest release. Build from source:"
    echo "  cd terminal_app && cargo build --release"
    exit 1
  fi

  bundle_name="tokens-compress-${target}"

  case "$target" in
    *windows*)
      if [[ "$OSTYPE" == msys* || "$OSTYPE" == cygwin* || -n "${LOCALAPPDATA:-}" ]]; then
        SHARE_DIR="${TOKENS_COMPRESS_SHARE_DIR:-${LOCALAPPDATA:-$HOME/AppData/Local}/tokens-compress}"
      fi
      url="https://github.com/${REPO}/releases/download/${tag}/${bundle_name}.zip"
      archive="$(mktemp -t tokens-compress.XXXXXX.zip)"
      echo "Downloading ${tag} for ${target}…"
      curl -fsSL "$url" -o "$archive"
      extracted="$(mktemp -d)"
      unzip -q "$archive" -d "$extracted"
      install_bundle "$bundle_name" "$extracted"
      rm -rf "$archive" "$extracted"
      ;;
    *)
      url="https://github.com/${REPO}/releases/download/${tag}/${bundle_name}.tar.gz"
      archive="$(mktemp -t tokens-compress.XXXXXX.tar.gz)"
      echo "Downloading ${tag} for ${target}…"
      curl -fsSL "$url" -o "$archive"
      extracted="$(mktemp -d)"
      tar -xzf "$archive" -C "$extracted"
      install_bundle "$bundle_name" "$extracted"
      rm -rf "$archive" "$extracted"
      ;;
  esac

  register_mcp

  echo
  echo "Installed to: $SHARE_DIR"
  echo "Binary linked at: $INSTALL_DIR/$BINARY_NAME"
  echo "Default model bundled — ready to use offline."
  echo
  if [[ ":$PATH:" != *":$INSTALL_DIR:"* ]]; then
    echo "Add to your PATH:"
    echo "  export PATH=\"$INSTALL_DIR:\$PATH\""
    echo
  fi
  echo "Launch the terminal app:"
  echo "  tokens-compress"
  echo
  echo "Set up MCP for any supported agent (also installs rules/hooks by default):"
  echo "  tokens-compress install-mcp --target cursor"
  echo "  tokens-compress install-mcp --target claude-code"
  echo "  tokens-compress install-mcp --target codex"
  echo "  tokens-compress install-mcp --target antigravity"
  echo "  tokens-compress install-mcp --target windsurf"
  echo "  tokens-compress install-mcp --target zed"
  echo "  tokens-compress install-mcp --target opencode"
  echo
  echo "Or re-run the installer with flags:"
  echo "  curl -fsSL .../install_terminal.sh | bash -s -- --cursor --zed --opencode"
  echo
  echo "Real rewrite proxy (Codex / Claude Code / OpenAI-compatible clients):"
  echo "  tokens-compress proxy --upstream https://api.openai.com"
  echo
  echo "Optional: tokens-compress setup --model xlm-roberta-large for the higher-quality model (~560 MB)."
}

main "$@"
