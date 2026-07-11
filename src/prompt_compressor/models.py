"""Serializable result types shared by the server, MCP server and CLI."""
from __future__ import annotations

from dataclasses import asdict, dataclass, field
from typing import List, Literal, Optional

DiffType = Literal["equal", "delete", "insert"]


@dataclass
class DiffOp:
    """A single word-level diff segment between the original and compressed text.

    - ``equal``  -> text kept by the compressor (rendered neutral)
    - ``delete`` -> text removed by the compressor (rendered red)
    - ``insert`` -> text the compressor added (rare; rendered green)
    """

    type: DiffType
    text: str

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class TokenStats:
    """Counts for a single piece of text, using the target-LLM tokenizer."""

    characters: int
    words: int
    tokens: int

    def to_dict(self) -> dict:
        return asdict(self)


@dataclass
class CompressionResult:
    original_text: str
    compressed_text: str

    original: TokenStats
    compressed: TokenStats

    # Fraction of tokens removed, 0..1 (e.g. 0.62 == 62% fewer tokens).
    tokens_saved: int = 0
    tokens_saved_ratio: float = 0.0

    # The compression "rate" target that was requested (0..1, lower == more aggressive).
    requested_rate: Optional[float] = None
    target_tokens: Optional[int] = None

    # Tokenizer used for the headline token counts (e.g. "o200k_base").
    encoding: str = "o200k_base"

    diff: List[DiffOp] = field(default_factory=list)

    def to_dict(self) -> dict:
        d = asdict(self)
        return d
