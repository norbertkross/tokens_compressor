#!/usr/bin/env bash
# Stage the default model into a tokens-compress release bundle directory.
#
# Uses models_onnx/ when present (local builds); otherwise downloads from the
# configured Hugging Face bucket (CI releases).
#
# Usage: scripts/stage_terminal_release.sh <bundle_dir> [model_id ...]
#   bundle_dir must already contain the tokens-compress binary.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BUNDLE_DIR="${1:?usage: stage_terminal_release.sh <bundle_dir> [model_id ...]}"
shift

MODEL_IDS=("$@")
if [ ${#MODEL_IDS[@]} -eq 0 ]; then
  MODEL_IDS=("bert-base-multilingual")
fi

MODELS_SRC="$ROOT/models_onnx"
BASE_URL="${TC_MODEL_BASE_URL:-https://huggingface.co/buckets/norbertaberor/tokens-compressor/resolve}"
MODEL_FILES=(export_meta.json tokenizer.json model.int8.onnx)

stage_model() {
  local id="$1"
  local src="$MODELS_SRC/$id"
  local dst="$BUNDLE_DIR/models/$id"
  mkdir -p "$dst"

  if [ -d "$src" ] && [ -f "$src/export_meta.json" ]; then
    cp "$src/export_meta.json" "$src/tokenizer.json" "$dst/"
    if [ -f "$src/model.int8.onnx" ]; then
      cp "$src/model.int8.onnx" "$dst/"
    elif [ -f "$src/model.onnx" ]; then
      cp "$src/model.onnx" "$dst/"
    else
      echo "!! missing ONNX file in $src" >&2
      exit 1
    fi
    echo "==> staged model from models_onnx: $id"
    return
  fi

  echo "==> downloading model: $id"
  for f in "${MODEL_FILES[@]}"; do
    curl -fsSL "$BASE_URL/$id/$f" -o "$dst/$f"
  done
}

for id in "${MODEL_IDS[@]}"; do
  stage_model "$id"
done

echo "==> bundle ready: $BUNDLE_DIR"
