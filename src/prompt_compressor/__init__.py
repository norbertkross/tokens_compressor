"""Prompt/token compression toolkit built on LLMLingua-2.

Public surface kept import-light: importing this package must NOT pull in
torch/llmlingua. Those are imported lazily inside :mod:`prompt_compressor.compressor`.
"""
from .models import CompressionResult, DiffOp, TokenStats

__all__ = ["CompressionResult", "DiffOp", "TokenStats", "__version__"]
__version__ = "0.1.0"
