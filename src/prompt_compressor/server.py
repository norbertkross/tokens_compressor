"""Local HTTP API around the compression engine.

Binds to 127.0.0.1 only — this is not meant to be exposed to a network.
"""
import os
from typing import List, Optional

from .compressor import get_engine, set_active_model
from .model_registry import MODELS, get_manager, is_downloaded, model_by_repo
from .models import CompressionResult


def create_app():
    from fastapi import FastAPI, HTTPException
    from fastapi.middleware.cors import CORSMiddleware
    from pydantic import BaseModel, Field

    app = FastAPI(title="Prompt Compressor", version="0.1.0")

    # Allow browser-based local clients (e.g. dev UIs on http://localhost).
    app.add_middleware(
        CORSMiddleware,
        allow_origins=["*"],
        allow_methods=["*"],
        allow_headers=["*"],
    )

    class CompressRequest(BaseModel):
        text: str = Field(..., description="Prompt text to compress.")
        rate: float = Field(0.5, gt=0.0, le=1.0,
                            description="Fraction of tokens to keep (lower == more aggressive).")
        target_tokens: Optional[int] = Field(
            None, gt=0, description="Aim for this many tokens (overrides rate).")
        force_tokens: Optional[List[str]] = Field(
            None, description="Tokens that must never be dropped.")
        force_digits: bool = Field(True, description="Preserve digits verbatim.")

    @app.get("/health")
    def health():
        return {"status": "ok"}

    @app.get("/status")
    def status():
        eng = get_engine()
        active = model_by_repo(eng.model_name)
        return {
            "model_loaded": eng.is_loaded,
            "model_name": eng.model_name,
            "active_model_id": active.id if active else None,
            "device": eng.device,
            "encoding": eng.encoding,
        }

    @app.get("/models")
    def list_models():
        eng = get_engine()
        active = model_by_repo(eng.model_name)
        return {
            "active_model_id": active.id if active else None,
            "model_loaded": eng.is_loaded,
            "models": get_manager().snapshot(),
        }

    @app.post("/models/{model_id}/download")
    def download_model(model_id: str):
        if model_id not in MODELS:
            raise HTTPException(status_code=404, detail=f"Unknown model '{model_id}'.")
        return get_manager().start(model_id).to_dict()

    @app.get("/models/{model_id}/progress")
    def model_progress(model_id: str):
        if model_id not in MODELS:
            raise HTTPException(status_code=404, detail=f"Unknown model '{model_id}'.")
        return get_manager().state(model_id).to_dict()

    @app.post("/models/{model_id}/select")
    def select_model(model_id: str):
        info = MODELS.get(model_id)
        if info is None:
            raise HTTPException(status_code=404, detail=f"Unknown model '{model_id}'.")
        if not is_downloaded(info.repo):
            raise HTTPException(
                status_code=409,
                detail=f"Model '{model_id}' is not downloaded yet. Download it first.",
            )
        eng = set_active_model(info.repo)
        try:
            eng.load()
        except Exception as exc:  # surface load/backend errors to the UI
            raise HTTPException(status_code=500, detail=str(exc))
        return {"active_model_id": model_id, "model_loaded": eng.is_loaded}

    @app.post("/warmup")
    def warmup():
        get_engine().load()
        return {"model_loaded": True}

    @app.post("/compress")
    def compress(req: CompressRequest) -> dict:
        try:
            result: CompressionResult = get_engine().compress(
                text=req.text,
                rate=req.rate,
                target_tokens=req.target_tokens,
                force_tokens=req.force_tokens,
                force_digits=req.force_digits,
            )
        except Exception as exc:  # surface model/backend errors to the UI
            raise HTTPException(status_code=500, detail=str(exc))
        return result.to_dict()

    return app


def run() -> None:
    import uvicorn

    host = os.environ.get("PROMPT_COMPRESSOR_HOST", "127.0.0.1")
    port = int(os.environ.get("PROMPT_COMPRESSOR_PORT", "8765"))
    uvicorn.run(create_app(), host=host, port=port, log_level="info")


if __name__ == "__main__":
    run()
