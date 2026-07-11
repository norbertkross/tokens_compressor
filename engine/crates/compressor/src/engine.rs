//! Process-wide engine state shared by the server, MCP server, and CLI.
//!
//! Mirrors the singleton `CompressionEngine` + `DownloadManager` wiring in
//! `compressor.py` / `model_registry.py`: tracks the active model, lazily loads
//! its `Compressor`, and exposes model download/selection.

use std::sync::{Arc, Mutex, RwLock};

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

use crate::download::DownloadManager;
use crate::registry::{is_available, model_dir, model_info, ModelInfo, DEFAULT_MODEL_ID, MODELS};
use crate::{CompressionResult, Compressor, DEFAULT_ENCODING};

pub struct Engine {
    active_id: Mutex<String>,
    loaded: RwLock<Option<(String, Arc<Compressor>)>>,
    downloads: DownloadManager,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            active_id: Mutex::new(DEFAULT_MODEL_ID.to_string()),
            loaded: RwLock::new(None),
            downloads: DownloadManager::new(),
        }
    }

    pub fn active_id(&self) -> String {
        self.active_id.lock().unwrap().clone()
    }

    pub fn is_loaded(&self) -> bool {
        let active = self.active_id();
        matches!(&*self.loaded.read().unwrap(), Some((id, _)) if *id == active)
    }

    /// Repo string of the active model (used as `model_name`).
    pub fn model_name(&self) -> String {
        let id = self.active_id();
        model_info(&id).map(|m| m.repo.to_string()).unwrap_or(id)
    }

    /// Ensure the active model's `Compressor` is loaded; returns it.
    pub fn load(&self) -> Result<Arc<Compressor>> {
        let active = self.active_id();
        if let Some((id, c)) = &*self.loaded.read().unwrap() {
            if *id == active {
                return Ok(c.clone());
            }
        }
        let dir = model_dir(&active).ok_or_else(|| {
            anyhow!("model '{active}' is not available locally. Download it first.")
        })?;
        let compressor = Arc::new(Compressor::load(&dir)?);
        *self.loaded.write().unwrap() = Some((active, compressor.clone()));
        Ok(compressor)
    }

    /// Switch the active model. Does not load it (call `load`/`compress`).
    pub fn set_active(&self, model_id: &str) -> Result<()> {
        if model_info(model_id).is_none() {
            return Err(anyhow!("unknown model '{model_id}'"));
        }
        let mut active = self.active_id.lock().unwrap();
        if *active != model_id {
            *active = model_id.to_string();
            *self.loaded.write().unwrap() = None;
        }
        Ok(())
    }

    pub fn compress(
        &self,
        text: &str,
        rate: f64,
        target_tokens: Option<i64>,
        force_tokens: Option<&[String]>,
        force_digits: bool,
    ) -> Result<CompressionResult> {
        let compressor = self.load()?;
        compressor.compress(text, rate, target_tokens, force_tokens, force_digits)
    }

    pub fn start_download(&self, model_id: &str) -> Value {
        self.downloads.start(model_id).to_json()
    }

    pub fn download_state(&self, model_id: &str) -> Value {
        self.downloads.state(model_id).to_json()
    }

    pub fn status(&self) -> Value {
        let id = self.active_id();
        json!({
            "model_loaded": self.is_loaded(),
            "model_name": self.model_name(),
            "active_model_id": id,
            "device": "cpu",
            "encoding": DEFAULT_ENCODING,
        })
    }

    fn model_snapshot(&self, info: &ModelInfo) -> Value {
        json!({
            "id": info.id,
            "repo": info.repo,
            "label": info.label,
            "description": info.description,
            "approx_bytes": info.approx_bytes,
            "bundled": info.bundled,
            "downloaded": is_available(info.id),
            "download": self.downloads.state(info.id).to_json(),
        })
    }

    pub fn models_snapshot(&self) -> Value {
        let id = self.active_id();
        let models: Vec<Value> = MODELS.iter().map(|m| self.model_snapshot(m)).collect();
        json!({
            "active_model_id": id,
            "model_loaded": self.is_loaded(),
            "models": models,
        })
    }
}
