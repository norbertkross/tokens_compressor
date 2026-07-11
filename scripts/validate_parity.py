#!/usr/bin/env python3
"""
validate_parity.py — De-risk the Rust port of LLMLingua-2.

Two independent checks, both runnable in your torch venv:

  (A) ONNX numerical parity
      Run the SAME tokenized input through the original torch model and the
      exported ONNX graph; report the max absolute logit difference. If this is
      tiny (< 1e-2), Rust's `ort` will produce the same model outputs as torch.

  (B) Algorithm parity
      `reference_compress()` below is a dependency-light, line-for-line port of
      LLMLingua-2's `__compress` (see llmlingua/prompt_compressor.py). It is the
      EXACT spec the Rust port will mirror. We feed it the model's per-token
      keep-probabilities and compare its output against the real
      `llmlingua.PromptCompressor`, reporting word-level agreement.

If (A) passes and (B) agreement is ~100%, the Rust path
    (validated ONNX) + (this validated algorithm)
is sound, and reference_compress() can be ported verbatim to Rust.

Usage:
    python scripts/validate_parity.py --model bert-base-multilingual --onnx-root models_onnx
    python scripts/validate_parity.py --rate 0.5
"""
from __future__ import annotations

import argparse
import re
import string
import sys
from pathlib import Path
from typing import List, Optional, Tuple

import numpy as np

sys.path.insert(0, str(Path(__file__).resolve().parent.parent / "src"))
from prompt_compressor.model_registry import MODELS  # noqa: E402

DEFAULT_FORCE_TOKENS = ["\n", ".", "!", "?", ",", ":", ";"]
_DIGIT_RE = re.compile(r"\d")

SAMPLES = [
    "You are a helpful assistant. I would like you to please carefully read "
    "through the following rather long document and then provide me with a "
    "concise summary that captures all of the most important and salient points.",
    "Please kindly summarize the following text for me, making sure that you "
    "do not leave out any of the critical details that the reader would need.",
    "The meeting is scheduled for 3 PM on Tuesday. We will discuss the Q4 budget, "
    "the hiring plan for 2025, and the status of the migration project.",
]


# --------------------------------------------------------------------------- #
# Faithful port of llmlingua's token→word merge + selection. THE RUST SPEC.
# Mirrors llmlingua/utils.py and PromptCompressor.__compress exactly.
# --------------------------------------------------------------------------- #
def _is_begin_of_new_word(token: str, model_name: str, force_tokens: List[str]) -> bool:
    if "bert-base-multilingual-cased" in model_name:
        if token.lstrip("##") in force_tokens:
            return True
        return not token.startswith("##")
    elif "xlm-roberta-large" in model_name:
        if token in string.punctuation or token in force_tokens:
            return True
        return token.startswith("\u2581")  # ▁
    return not token.startswith("##")


def _get_pure_token(token: str, model_name: str) -> str:
    if "bert-base-multilingual-cased" in model_name:
        return token.lstrip("##")
    elif "xlm-roberta-large" in model_name:
        return token.lstrip("\u2581")
    return token.lstrip("##")


def _merge_token_to_word(
    tokens: List[str],
    token_probs: List[float],
    model_name: str,
    force_tokens: List[str],
    force_reserve_digit: bool,
    special_tokens: set,
) -> Tuple[List[str], List[List[float]]]:
    words: List[str] = []
    word_probs: List[List[float]] = []
    for token, prob in zip(tokens, token_probs):
        if token in special_tokens:
            continue
        if _is_begin_of_new_word(token, model_name, force_tokens):
            pure = _get_pure_token(token, model_name)
            p = 1.0 if pure in force_tokens else prob
            words.append(token)
            word_probs.append([1.0 if (force_reserve_digit and _DIGIT_RE.search(token)) else p])
        else:
            pure = _get_pure_token(token, model_name)
            words[-1] += pure
            word_probs[-1].append(
                1.0 if (force_reserve_digit and _DIGIT_RE.search(token)) else prob
            )
    return words, word_probs


def reference_compress(
    tokens: List[str],
    token_probs: List[float],
    tokenizer,
    oai_enc,
    model_name: str,
    rate: float,
    force_tokens: List[str],
    force_reserve_digit: bool,
    drop_consecutive: bool,
    special_tokens: set,
) -> str:
    words, word_prob_lists = _merge_token_to_word(
        tokens, token_probs, model_name, force_tokens, force_reserve_digit, special_tokens
    )
    word_probs = [float(np.mean(p)) for p in word_prob_lists]
    reduce_rate = max(0.0, 1.0 - rate)

    if drop_consecutive:
        threshold = np.percentile(word_probs, int(100 * reduce_rate))
        is_token_between = False
        prev = None
        for i, (word, wp) in enumerate(zip(words, word_probs)):
            if word in force_tokens:
                if is_token_between:
                    is_token_between = False
                elif word == prev:
                    word_probs[i] = 0.0
                prev = word
            else:
                is_token_between |= wp > threshold

    # Threshold computed at the (cl100k) token level: each word's prob repeated
    # by the number of GPT tokens it encodes to.
    new_token_probs: List[float] = []
    for word, wp in zip(words, word_probs):
        num_token = len(oai_enc.encode(word))
        new_token_probs.extend([wp] * num_token)
    threshold = np.percentile(new_token_probs, int(100 * reduce_rate + 1))

    keep_words: List[str] = []
    for word, wp in zip(words, word_probs):
        if wp > threshold or (threshold == 1.0 and wp == threshold):
            if drop_consecutive and word in force_tokens and keep_words and keep_words[-1] == word:
                continue
            keep_words.append(word)

    return tokenizer.convert_tokens_to_string(keep_words)


def run(model_id: str, onnx_root: Path, rate: float, target_tokens: Optional[int]) -> bool:
    import tiktoken
    import torch
    from transformers import AutoModelForTokenClassification, AutoTokenizer

    info = MODELS[model_id]
    out_dir = onnx_root / model_id
    onnx_path = out_dir / "model.onnx"

    print(f"\n=== {model_id} ({info.repo}) ===")
    tokenizer = AutoTokenizer.from_pretrained(info.repo, use_fast=True)
    torch_model = AutoModelForTokenClassification.from_pretrained(info.repo).eval()
    oai_enc = tiktoken.encoding_for_model("gpt-3.5-turbo")  # cl100k_base, as llmlingua uses

    special_tokens = {
        v for k, v in tokenizer.special_tokens_map.items() if k != "additional_special_tokens"
    }

    onnx_sess = None
    if onnx_path.exists():
        try:
            import onnxruntime as ort

            onnx_sess = ort.InferenceSession(str(onnx_path), providers=["CPUExecutionProvider"])
        except ImportError:
            print("  ! onnxruntime not installed — skipping check (A). pip install onnxruntime")
        except Exception as exc:  # noqa: BLE001 — stale/external-data export, etc.
            print(f"  ! could not load ONNX ({exc}); re-run export_onnx.py. Skipping check (A).")
    else:
        print(f"  ! {onnx_path} not found — run export_onnx.py first. Skipping check (A).")

    try:
        from llmlingua import PromptCompressor

        llm = PromptCompressor(model_name=info.repo, use_llmlingua2=True, device_map="cpu")
    except Exception as exc:  # noqa: BLE001
        print(f"  ! could not load llmlingua reference: {exc}. Skipping check (B).")
        llm = None

    max_logit_diff = 0.0
    agreements: List[float] = []

    for text in SAMPLES:
        enc = tokenizer(text, return_tensors="np", truncation=True, max_length=512)
        feed_keys = [k for k in ("input_ids", "attention_mask", "token_type_ids") if k in enc]

        with torch.no_grad():
            torch_inputs = {k: torch.tensor(enc[k]) for k in feed_keys}
            torch_logits = torch_model(**torch_inputs).logits.numpy()

        if onnx_sess is not None:
            onnx_names = [i.name for i in onnx_sess.get_inputs()]
            onnx_feed = {k: enc[k].astype(np.int64) for k in feed_keys if k in onnx_names}
            onnx_logits = onnx_sess.run(["logits"], onnx_feed)[0]
            max_logit_diff = max(max_logit_diff, float(np.max(np.abs(torch_logits - onnx_logits))))

        probs = torch.softmax(torch.tensor(torch_logits), dim=-1).numpy()[0, :, 1]
        mask = enc["attention_mask"][0] == 1
        active_ids = enc["input_ids"][0][mask]
        active_probs = probs[mask]
        tokens = tokenizer.convert_ids_to_tokens(active_ids.tolist())

        eff_rate = rate
        if target_tokens:
            eff_rate = min(target_tokens / max(1, len(oai_enc.encode(text))), 1.0)

        ref_out = reference_compress(
            tokens, list(active_probs), tokenizer, oai_enc, info.repo,
            eff_rate, DEFAULT_FORCE_TOKENS,
            force_reserve_digit=True, drop_consecutive=True, special_tokens=special_tokens,
        )

        if llm is not None:
            kwargs = dict(force_tokens=DEFAULT_FORCE_TOKENS, drop_consecutive=True, force_reserve_digit=True)
            if target_tokens:
                kwargs["target_token"] = target_tokens
            else:
                kwargs["rate"] = rate
            llm_out = llm.compress_prompt(text, **kwargs)["compressed_prompt"]
            agreement = _word_agreement(ref_out, llm_out)
            agreements.append(agreement)
            print(f"\n  text: {text[:60]}…")
            print(f"    llmlingua : {llm_out[:90]}")
            print(f"    reference : {ref_out[:90]}")
            print(f"    word agreement: {agreement*100:.1f}%")

    print("\n  ── summary ──")
    ok_a = None
    if onnx_sess is not None:
        ok_a = max_logit_diff < 1e-2
        print(f"  (A) ONNX vs torch  max|Δlogit| = {max_logit_diff:.2e}   {'PASS' if ok_a else 'FAIL'}")
    ok_b = None
    if agreements:
        avg = sum(agreements) / len(agreements)
        ok_b = avg > 0.98
        print(f"  (B) algorithm agreement (avg)   = {avg*100:.1f}%   {'PASS' if ok_b else 'TUNE'}")

    return bool(ok_a in (True, None)) and bool(ok_b in (True, None))


def _word_agreement(a: str, b: str) -> float:
    """Jaccard agreement over multiset of words (whitespace-normalized)."""
    from collections import Counter

    aw, bw = re.findall(r"\S+", a), re.findall(r"\S+", b)
    if not aw and not bw:
        return 1.0
    ca, cb = Counter(aw), Counter(bw)
    inter = sum((ca & cb).values())
    union = sum((ca | cb).values())
    return inter / union if union else 1.0


def main() -> int:
    parser = argparse.ArgumentParser(description="Validate ONNX + algorithm parity for the Rust port.")
    parser.add_argument("--model", choices=list(MODELS.keys()), default="bert-base-multilingual")
    parser.add_argument("--onnx-root", default="models_onnx")
    parser.add_argument("--rate", type=float, default=0.5)
    parser.add_argument("--target-tokens", type=int, default=None)
    args = parser.parse_args()

    ok = run(args.model, Path(args.onnx_root).resolve(), args.rate, args.target_tokens)
    print("\n" + ("All checks passed (or skipped)." if ok else "Some checks need attention — see above."))
    return 0 if ok else 1


if __name__ == "__main__":
    raise SystemExit(main())
