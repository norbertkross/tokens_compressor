#!/usr/bin/env python3
"""
export_onnx.py — Export LLMLingua-2 token-classification models to ONNX.

This is a BUILD-TIME tool. It runs once on a machine that has the Python ML
stack (torch + transformers) and produces ONNX model files that the Rust
runtime loads with `ort` (ONNX Runtime) — no torch required at runtime.

For each model it writes, into <out>/<model_id>/:
    model.onnx            float32 graph (input_ids, attention_mask -> logits)
    model.int8.onnx       dynamically quantized INT8 graph (optional, ~half size)
    tokenizer.json        fast-tokenizer spec for the Rust `tokenizers` crate
    config.json           label map / model config (kept for reference)
    export_meta.json      provenance: opset, inputs, label index for "keep"

Usage:
    python scripts/export_onnx.py                      # both models, fp32 + int8
    python scripts/export_onnx.py --model bert-base-multilingual
    python scripts/export_onnx.py --no-quantize        # skip INT8
    python scripts/export_onnx.py --out models_onnx
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

# Reuse the curated registry so the IDs/repos match the rest of the app.
sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))
from prompt_compressor.model_registry import MODELS  # noqa: E402

OPSET = 17


def _example_inputs(tokenizer):
    enc = tokenizer(
        "The quick brown fox jumps over the lazy dog.",
        return_tensors="pt",
    )
    # XLM-RoBERTa has no token_type_ids; BERT does. We export only the inputs
    # the model actually consumes.
    return enc


def export_model(model_id: str, out_root: Path, quantize: bool) -> None:
    import torch
    from transformers import AutoModelForTokenClassification, AutoTokenizer

    info = MODELS[model_id]
    out_dir = out_root / model_id
    out_dir.mkdir(parents=True, exist_ok=True)

    print(f"\n[{model_id}] loading {info.repo} …")
    tokenizer = AutoTokenizer.from_pretrained(info.repo, use_fast=True)
    model = AutoModelForTokenClassification.from_pretrained(info.repo)
    model.eval()

    enc = _example_inputs(tokenizer)
    input_names = [k for k in ("input_ids", "attention_mask", "token_type_ids") if k in enc]
    args = tuple(enc[k] for k in input_names)

    dynamic_axes = {name: {0: "batch", 1: "sequence"} for name in input_names}
    dynamic_axes["logits"] = {0: "batch", 1: "sequence"}

    fp32_path = out_dir / "model.onnx"
    print(f"[{model_id}] exporting ONNX (opset {OPSET}) → {fp32_path.name}")
    with torch.no_grad():
        torch.onnx.export(
            model,
            args,
            str(fp32_path),
            input_names=input_names,
            output_names=["logits"],
            dynamic_axes=dynamic_axes,
            opset_version=OPSET,
            do_constant_folding=True,
            # Legacy exporter writes ONE self-contained .onnx (weights inline),
            # which the Rust `ort` loader expects. The dynamo exporter spills
            # weights to an external .onnx_data sidecar (and reports 0 MB here).
            dynamo=False,
        )

    # Save tokenizer.json (fast tokenizer) for the Rust `tokenizers` crate.
    print(f"[{model_id}] saving tokenizer.json + config.json")
    tokenizer.save_pretrained(out_dir)
    # Some slow tokenizers won't emit tokenizer.json; warn loudly if so.
    if not (out_dir / "tokenizer.json").exists():
        print(
            f"  ! WARNING: {model_id} did not emit tokenizer.json. "
            f"The Rust `tokenizers` crate needs it. Convert with "
            f"`tokenizer.backend_tokenizer.save(...)`.",
            file=sys.stderr,
        )

    # The "keep" label index. LLMLingua-2 token classification uses label 1
    # for the important/keep class; confirm against the model config.
    id2label = model.config.id2label
    keep_index = 1
    meta = {
        "model_id": model_id,
        "repo": info.repo,
        "opset": OPSET,
        "inputs": input_names,
        "keep_label_index": keep_index,
        "id2label": {str(k): v for k, v in id2label.items()},
    }
    (out_dir / "export_meta.json").write_text(json.dumps(meta, indent=2))

    fp32_mb = fp32_path.stat().st_size / 1e6
    print(f"[{model_id}] fp32: {fp32_mb:.0f} MB")

    if quantize:
        try:
            from onnxruntime.quantization import QuantType, quantize_dynamic
        except ImportError:
            print(
                f"  ! onnxruntime not installed; skipping INT8 quantization.\n"
                f"    pip install onnxruntime  (then re-run with default flags)",
                file=sys.stderr,
            )
            return
        int8_path = out_dir / "model.int8.onnx"
        print(f"[{model_id}] quantizing → {int8_path.name}")
        quantize_dynamic(
            model_input=str(fp32_path),
            model_output=str(int8_path),
            weight_type=QuantType.QInt8,
        )
        int8_mb = int8_path.stat().st_size / 1e6
        print(f"[{model_id}] int8: {int8_mb:.0f} MB  ({int8_mb / fp32_mb * 100:.0f}% of fp32)")


def main() -> int:
    parser = argparse.ArgumentParser(description="Export LLMLingua-2 models to ONNX.")
    parser.add_argument(
        "--model",
        choices=list(MODELS.keys()),
        action="append",
        help="Model id(s) to export. Repeatable. Default: all.",
    )
    parser.add_argument(
        "--out",
        default="models_onnx",
        help="Output root directory (default: ./models_onnx).",
    )
    parser.add_argument("--no-quantize", action="store_true", help="Skip INT8 quantization.")
    args = parser.parse_args()

    model_ids = args.model or list(MODELS.keys())
    out_root = Path(args.out).resolve()
    print(f"Exporting {model_ids} → {out_root}")

    for mid in model_ids:
        export_model(mid, out_root, quantize=not args.no_quantize)

    print("\nDone. Next: validate parity with scripts/validate_parity.py")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
