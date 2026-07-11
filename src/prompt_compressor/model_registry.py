"""Curated LLMLingua-2 models + an on-demand Hugging Face downloader.

Clients drive this: the user picks a model and requests a download; we pull it
from the Hugging Face Hub into the local HF cache (with live progress), and
only then is it selectable for compression. Nothing downloads silently.
"""
from __future__ import annotations

import os
import threading
from dataclasses import dataclass, field
from typing import Dict, List, Optional


@dataclass(frozen=True)
class ModelInfo:
    id: str
    repo: str
    label: str
    description: str
    approx_bytes: int


# Curated, known-good LLMLingua-2 compressors.
MODELS: Dict[str, ModelInfo] = {
    "bert-base-multilingual": ModelInfo(
        id="bert-base-multilingual",
        repo="microsoft/llmlingua-2-bert-base-multilingual-cased-meetingbank",
        label="BERT Base Multilingual",
        description="Smaller and faster. Good default for most prompts.",
        approx_bytes=710_000_000,
    ),
    "xlm-roberta-large": ModelInfo(
        id="xlm-roberta-large",
        repo="microsoft/llmlingua-2-xlm-roberta-large-meetingbank",
        label="XLM-RoBERTa Large",
        description="Highest quality compression. Larger download.",
        approx_bytes=2_240_000_000,
    ),
}

DEFAULT_MODEL_ID = "bert-base-multilingual"


def model_by_repo(repo: str) -> Optional[ModelInfo]:
    for m in MODELS.values():
        if m.repo == repo:
            return m
    return None


# --------------------------------------------------------------------------- #
# Local cache helpers
# --------------------------------------------------------------------------- #
def _cache_dir_for(repo: str) -> str:
    from huggingface_hub import constants

    folder = "models--" + repo.replace("/", "--")
    return os.path.join(constants.HF_HUB_CACHE, folder)


def _dir_size(path: str) -> int:
    total = 0
    for root, _dirs, files in os.walk(path):
        for f in files:
            try:
                total += os.path.getsize(os.path.join(root, f))
            except OSError:
                pass
    return total


def is_downloaded(repo: str) -> bool:
    """True if the full snapshot is present in the local cache (no network)."""
    try:
        from huggingface_hub import snapshot_download

        snapshot_download(repo_id=repo, local_files_only=True)
        return True
    except Exception:
        return False


def _remote_total_bytes(repo: str, fallback: int) -> int:
    try:
        from huggingface_hub import HfApi

        info = HfApi().model_info(repo, files_metadata=True)
        total = sum(s.size or 0 for s in (info.siblings or []))
        return total or fallback
    except Exception:
        return fallback


# --------------------------------------------------------------------------- #
# Download state + manager
# --------------------------------------------------------------------------- #
@dataclass
class DownloadState:
    model_id: str
    status: str = "idle"  # idle | downloading | done | error
    downloaded: int = 0
    total: int = 0
    error: Optional[str] = None

    def percent(self) -> float:
        if self.status == "done":
            return 100.0
        if self.total <= 0:
            return 0.0
        return min(100.0, round(self.downloaded / self.total * 100, 1))

    def to_dict(self) -> dict:
        return {
            "model_id": self.model_id,
            "status": self.status,
            "downloaded": self.downloaded,
            "total": self.total,
            "percent": self.percent(),
            "error": self.error,
        }


class DownloadManager:
    """Runs Hugging Face downloads in background threads with polled progress."""

    def __init__(self) -> None:
        self._states: Dict[str, DownloadState] = {}
        self._threads: Dict[str, threading.Thread] = {}
        self._lock = threading.Lock()

    def state(self, model_id: str) -> DownloadState:
        with self._lock:
            st = self._states.get(model_id)
            if st is None:
                st = DownloadState(model_id=model_id)
                # Reflect an already-cached model as done.
                info = MODELS.get(model_id)
                if info and is_downloaded(info.repo):
                    st.status = "done"
                self._states[model_id] = st
            return st

    def start(self, model_id: str) -> DownloadState:
        info = MODELS.get(model_id)
        if info is None:
            raise KeyError(model_id)

        with self._lock:
            st = self._states.get(model_id) or DownloadState(model_id=model_id)
            self._states[model_id] = st
            if st.status == "downloading":
                return st
            if is_downloaded(info.repo):
                st.status = "done"
                return st
            # (re)start
            st.status = "downloading"
            st.error = None
            st.downloaded = 0
            st.total = info.approx_bytes
            t = threading.Thread(target=self._run, args=(info,), daemon=True)
            self._threads[model_id] = t
            t.start()
            return st

    def _run(self, info: ModelInfo) -> None:
        st = self._states[info.id]
        cache_dir = _cache_dir_for(info.repo)

        # Resolve the real total in the background (network), keep approx until then.
        st.total = _remote_total_bytes(info.repo, info.approx_bytes)

        stop = threading.Event()

        def poll() -> None:
            while not stop.is_set():
                st.downloaded = _dir_size(cache_dir)
                stop.wait(0.5)

        poller = threading.Thread(target=poll, daemon=True)
        poller.start()

        try:
            from huggingface_hub import snapshot_download

            snapshot_download(repo_id=info.repo, resume_download=True)
            st.status = "done"
            st.downloaded = st.total
        except Exception as exc:  # noqa: BLE001 - surfaced to the UI
            st.status = "error"
            st.error = str(exc)
        finally:
            stop.set()

    def snapshot(self) -> List[dict]:
        """List every known model with download status (for GET /models)."""
        out: List[dict] = []
        for mid, info in MODELS.items():
            st = self.state(mid)
            out.append(
                {
                    "id": info.id,
                    "repo": info.repo,
                    "label": info.label,
                    "description": info.description,
                    "approx_bytes": info.approx_bytes,
                    "downloaded": st.status == "done" or is_downloaded(info.repo),
                    "download": st.to_dict(),
                }
            )
        return out


_MANAGER: Optional[DownloadManager] = None
_MANAGER_LOCK = threading.Lock()


def get_manager() -> DownloadManager:
    global _MANAGER
    if _MANAGER is None:
        with _MANAGER_LOCK:
            if _MANAGER is None:
                _MANAGER = DownloadManager()
    return _MANAGER
