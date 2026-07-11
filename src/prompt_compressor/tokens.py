"""Token counting against the target-LLM tokenizer (tiktoken).

These counts reflect what the *downstream* model (e.g. GPT-4o) will be billed for,
which is what users actually care about — distinct from LLMLingua's internal
XLM-RoBERTa tokenizer.
"""
from __future__ import annotations

import re
from functools import lru_cache

from .models import TokenStats

_WORD_RE = re.compile(r"\S+")

# Default to o200k_base (GPT-4o / GPT-4.1 family). cl100k_base is also supported.
DEFAULT_ENCODING = "o200k_base"


@lru_cache(maxsize=8)
def _get_encoder(encoding: str):
    import tiktoken

    try:
        return tiktoken.get_encoding(encoding)
    except Exception:
        return tiktoken.get_encoding("cl100k_base")


def count_tokens(text: str, encoding: str = DEFAULT_ENCODING) -> int:
    if not text:
        return 0
    enc = _get_encoder(encoding)
    return len(enc.encode(text))


def count_words(text: str) -> int:
    return len(_WORD_RE.findall(text))


def stats_for(text: str, encoding: str = DEFAULT_ENCODING) -> TokenStats:
    return TokenStats(
        characters=len(text),
        words=count_words(text),
        tokens=count_tokens(text, encoding),
    )
