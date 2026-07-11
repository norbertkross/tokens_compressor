"""Command-line interface for quick compression / scripting.

Examples:
    prompt-compressor "long text here" --rate 0.4
    cat prompt.txt | prompt-compressor --rate 0.5
    prompt-compressor prompt.txt --target-tokens 200 --json
"""
from __future__ import annotations

import argparse
import json
import sys
from pathlib import Path
from typing import Optional


def _read_input(text_arg: Optional[str]) -> str:
    if text_arg:
        p = Path(text_arg)
        if p.exists() and p.is_file():
            return p.read_text(encoding="utf-8")
        return text_arg
    if not sys.stdin.isatty():
        return sys.stdin.read()
    return ""


def main(argv: Optional[list] = None) -> int:
    parser = argparse.ArgumentParser(
        prog="prompt-compressor",
        description="Compress LLM prompts with LLMLingua-2.",
    )
    parser.add_argument("text", nargs="?", help="Text to compress, or a path to a file. "
                                               "If omitted, reads from stdin.")
    parser.add_argument("--rate", type=float, default=0.5,
                        help="Fraction of tokens to keep (0-1, lower = more aggressive).")
    parser.add_argument("--target-tokens", type=int, default=None,
                        help="Aim for this many tokens (overrides --rate).")
    parser.add_argument("--json", action="store_true",
                        help="Emit the full result (stats + diff) as JSON.")
    parser.add_argument("--stats", action="store_true",
                        help="Print token savings to stderr.")
    args = parser.parse_args(argv)

    text = _read_input(args.text)
    if not text.strip():
        parser.error("No input text provided (pass text, a file path, or pipe via stdin).")

    from .compressor import get_engine

    result = get_engine().compress(
        text=text, rate=args.rate, target_tokens=args.target_tokens
    )

    if args.json:
        print(json.dumps(result.to_dict(), ensure_ascii=False, indent=2))
    else:
        print(result.compressed_text)

    if args.stats or args.json is False:
        pct = result.tokens_saved_ratio * 100
        print(
            f"[{result.original.tokens} -> {result.compressed.tokens} tokens | "
            f"saved {result.tokens_saved} ({pct:.1f}%)]",
            file=sys.stderr,
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
