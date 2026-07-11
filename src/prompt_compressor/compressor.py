"""LLMLingua-2 backed compression engine.

Heavy imports (torch / llmlingua) happen lazily on first use so that importing
this module — or running the diff/stats utilities — stays cheap.
"""
from __future__ import annotations

import os
import threading
from typing import List, Optional

from .diffing import word_diff
from .models import CompressionResult
from .tokens import DEFAULT_ENCODING, stats_for

# Recommended LLMLingua-2 checkpoint (token classification, multilingual).
DEFAULT_MODEL = os.environ.get(
    "PROMPT_COMPRESSOR_MODEL",
    "microsoft/llmlingua-2-xlm-roberta-large-meetingbank",
)

# Punctuation/structure we never want dropped — keeps prompts syntactically intact.
DEFAULT_FORCE_TOKENS: List[str] = ["\n", ".", "!", "?", ",", ":", ";"]


def _resolve_device(explicit: Optional[str] = None) -> str:
    if explicit:
        return explicit
    env = os.environ.get("PROMPT_COMPRESSOR_DEVICE")
    if env:
        return env
    try:
        import torch

        if torch.cuda.is_available():
            return "cuda"
        if getattr(torch.backends, "mps", None) and torch.backends.mps.is_available():
            return "mps"
    except Exception:
        pass
    return "cpu"


class CompressionEngine:
    """Wraps a single loaded LLMLingua-2 model. Thread-safe lazy loading."""

    def __init__(self, model_name: str = DEFAULT_MODEL, device: Optional[str] = None,
                 encoding: str = DEFAULT_ENCODING):
        self.model_name = model_name
        self.device = _resolve_device(device)
        self.encoding = encoding
        self._model = None
        self._lock = threading.Lock()

    @property
    def is_loaded(self) -> bool:
        return self._model is not None

    def load(self) -> None:
        """Load the model now (otherwise it loads on first compress)."""
        if self._model is not None:
            return
        with self._lock:
            if self._model is not None:
                return
            from llmlingua import PromptCompressor

            self._model = PromptCompressor(
                model_name=self.model_name,
                use_llmlingua2=True,
                device_map=self.device,
            )

    def compress(
        self,
        text: str,
        rate: float = 0.5,
        target_tokens: Optional[int] = None,
        force_tokens: Optional[List[str]] = None,
        force_digits: bool = True,
    ) -> CompressionResult:
        """Compress ``text`` and return rich stats + a word-level diff.

        Either ``rate`` (keep this fraction of tokens) or ``target_tokens``
        (aim for this many tokens) drives the aggressiveness. ``target_tokens``
        wins when provided.
        """
        if not text or not text.strip():
            empty = stats_for(text, self.encoding)
            return CompressionResult(
                original_text=text,
                compressed_text=text,
                original=empty,
                compressed=empty,
                tokens_saved=0,
                tokens_saved_ratio=0.0,
                requested_rate=rate,
                target_tokens=target_tokens,
                encoding=self.encoding,
                diff=[],
            )

        self.load()

        kwargs = dict(
            force_tokens=force_tokens if force_tokens is not None else DEFAULT_FORCE_TOKENS,
            drop_consecutive=True,
        )
        if force_digits:
            kwargs["force_reserve_digit"] = True
        if target_tokens is not None:
            kwargs["target_token"] = target_tokens
        else:
            kwargs["rate"] = rate

        result = self._model.compress_prompt(text, **kwargs)
        compressed_text = result["compressed_prompt"]

        return self._build_result(
            text, compressed_text, rate=rate, target_tokens=target_tokens
        )

    def _build_result(self, original: str, compressed: str, rate: Optional[float],
                      target_tokens: Optional[int]) -> CompressionResult:
        orig_stats = stats_for(original, self.encoding)
        comp_stats = stats_for(compressed, self.encoding)
        saved = max(orig_stats.tokens - comp_stats.tokens, 0)
        ratio = (saved / orig_stats.tokens) if orig_stats.tokens else 0.0
        return CompressionResult(
            original_text=original,
            compressed_text=compressed,
            original=orig_stats,
            compressed=comp_stats,
            tokens_saved=saved,
            tokens_saved_ratio=round(ratio, 4),
            requested_rate=rate,
            target_tokens=target_tokens,
            encoding=self.encoding,
            diff=word_diff(original, compressed),
        )


_ENGINE: Optional[CompressionEngine] = None
_ENGINE_LOCK = threading.Lock()


def get_engine() -> CompressionEngine:
    """Return the process-wide singleton engine (model loaded once)."""
    global _ENGINE
    if _ENGINE is None:
        with _ENGINE_LOCK:
            if _ENGINE is None:
                _ENGINE = CompressionEngine()
    return _ENGINE


def set_active_model(model_name: str) -> CompressionEngine:
    """Switch the active model. Replaces the engine if the model changed.

    The new model is *not* loaded here — call ``.load()`` (or compress) to load
    it from the local cache. Download the weights first via the model registry.
    """
    global _ENGINE
    with _ENGINE_LOCK:
        if _ENGINE is None or _ENGINE.model_name != model_name:
            _ENGINE = CompressionEngine(model_name=model_name)
    return _ENGINE
