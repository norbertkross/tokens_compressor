"""Word-level diff between the original and compressed prompt.

Produces a GitHub-style segment list (equal / delete / insert) for UIs that
render removed text in red and added text in green.
"""
from __future__ import annotations

import re
from difflib import SequenceMatcher
from typing import List

from .models import DiffOp

# Split into tokens that preserve whitespace so the diff can be re-joined exactly.
_TOKEN_RE = re.compile(r"\s+|[^\s]+")


def _tokenize(text: str) -> List[str]:
    return _TOKEN_RE.findall(text)


def _coalesce(ops: List[DiffOp]) -> List[DiffOp]:
    """Merge adjacent ops of the same type into single segments."""
    merged: List[DiffOp] = []
    for op in ops:
        if op.text == "":
            continue
        if merged and merged[-1].type == op.type:
            merged[-1].text += op.text
        else:
            merged.append(DiffOp(type=op.type, text=op.text))
    return merged


def word_diff(original: str, compressed: str) -> List[DiffOp]:
    a = _tokenize(original)
    b = _tokenize(compressed)

    ops: List[DiffOp] = []
    matcher = SequenceMatcher(a=a, b=b, autojunk=False)
    for tag, i1, i2, j1, j2 in matcher.get_opcodes():
        if tag == "equal":
            ops.append(DiffOp("equal", "".join(a[i1:i2])))
        elif tag == "delete":
            ops.append(DiffOp("delete", "".join(a[i1:i2])))
        elif tag == "insert":
            ops.append(DiffOp("insert", "".join(b[j1:j2])))
        elif tag == "replace":
            ops.append(DiffOp("delete", "".join(a[i1:i2])))
            ops.append(DiffOp("insert", "".join(b[j1:j2])))

    return _coalesce(ops)
