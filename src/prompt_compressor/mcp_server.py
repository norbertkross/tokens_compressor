"""Model Context Protocol server exposing prompt compression to Cursor et al.

Speaks MCP over stdio (the transport Cursor uses). Register it in Cursor's
`mcp.json` and the model can call ``compress_prompt`` to shrink verbose prompts
before they are sent on.
"""
from __future__ import annotations

import json
from typing import Optional

from .compressor import get_engine


def _build_server():
    from mcp.server.fastmcp import FastMCP

    mcp = FastMCP("prompt-compressor")

    @mcp.tool()
    def compress_prompt(
        text: str,
        rate: float = 0.5,
        target_tokens: Optional[int] = None,
    ) -> str:
        """Compress a verbose prompt into fewer tokens while preserving meaning.

        Uses LLMLingua-2. Call this to reduce token usage on long prompts,
        documents, or context before reasoning over them.

        Args:
            text: The prompt/context to compress.
            rate: Fraction of tokens to keep, 0-1 (lower = more aggressive). Default 0.5.
            target_tokens: Aim for this many tokens instead of a rate (optional).

        Returns:
            The compressed prompt text.
        """
        result = get_engine().compress(text=text, rate=rate, target_tokens=target_tokens)
        return result.compressed_text

    @mcp.tool()
    def compress_prompt_with_stats(
        text: str,
        rate: float = 0.5,
        target_tokens: Optional[int] = None,
    ) -> str:
        """Compress a prompt and return JSON with the compressed text + token stats.

        Returns a JSON object: compressed_text, original/compressed token counts,
        tokens_saved and tokens_saved_ratio. Use when you want to report savings.
        """
        result = get_engine().compress(text=text, rate=rate, target_tokens=target_tokens)
        payload = {
            "compressed_text": result.compressed_text,
            "original_tokens": result.original.tokens,
            "compressed_tokens": result.compressed.tokens,
            "tokens_saved": result.tokens_saved,
            "tokens_saved_ratio": result.tokens_saved_ratio,
            "encoding": result.encoding,
        }
        return json.dumps(payload, ensure_ascii=False)

    return mcp


def run() -> None:
    _build_server().run()


if __name__ == "__main__":
    run()
