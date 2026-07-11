#!/usr/bin/env python3
"""Print the full (untruncated) reference_compress outputs for the parity
SAMPLES, one JSON string per line — to diff against the Rust engine
(`cargo run -p tc-compressor --example parity`).

Usage: python scripts/print_ref.py [--rate 0.5] [--model bert-base-multilingual]
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent))
from validate_parity import (  # noqa: E402
    DEFAULT_FORCE_TOKENS,
    SAMPLES,
    reference_compress,
)

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))
from prompt_compressor.model_registry import MODELS  # noqa: E402


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--model", choices=list(MODELS.keys()), default="bert-base-multilingual")
    ap.add_argument("--rate", type=float, default=0.5)
    args = ap.parse_args()

    import tiktoken
    import torch
    from transformers import AutoModelForTokenClassification, AutoTokenizer

    info = MODELS[args.model]
    tokenizer = AutoTokenizer.from_pretrained(info.repo, use_fast=True)
    model = AutoModelForTokenClassification.from_pretrained(info.repo).eval()
    oai_enc = tiktoken.encoding_for_model("gpt-3.5-turbo")
    special_tokens = {
        v for k, v in tokenizer.special_tokens_map.items() if k != "additional_special_tokens"
    }

    for text in SAMPLES:
        enc = tokenizer(text, return_tensors="np", truncation=True, max_length=512)
        feed = [k for k in ("input_ids", "attention_mask", "token_type_ids") if k in enc]
        with torch.no_grad():
            logits = model(**{k: torch.tensor(enc[k]) for k in feed}).logits.numpy()
        probs = torch.softmax(torch.tensor(logits), dim=-1).numpy()[0, :, 1]
        mask = enc["attention_mask"][0] == 1
        tokens = tokenizer.convert_ids_to_tokens(enc["input_ids"][0][mask].tolist())
        out = reference_compress(
            tokens, list(probs[mask]), tokenizer, oai_enc, info.repo,
            args.rate, DEFAULT_FORCE_TOKENS,
            force_reserve_digit=True, drop_consecutive=True, special_tokens=special_tokens,
        )
        print(json.dumps(out, ensure_ascii=False))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
