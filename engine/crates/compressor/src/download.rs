//! On-demand model downloads with polled progress.
//!
//! Mirrors `DownloadManager` in `model_registry.py`. Files are fetched from
//! `<base>/<model_id>/<file>` where `base` is [`model_base_url()`] (env
//! `TC_MODEL_BASE_URL`, else [`DEFAULT_MODEL_BASE_URL`]). The bundled default
//! model needs no download; this is only exercised for extra models.

use std::collections::HashMap;
use std::io::Read;
use std::sync::{Arc, Mutex};

use serde_json::{json, Value};

use crate::registry::{download_root, is_available, model_base_url, model_info};

/// Files that make up an int8 model export.
const MODEL_FILES: &[&str] = &["export_meta.json", "tokenizer.json", "model.int8.onnx"];

#[derive(Debug, Clone)]
pub struct DownloadState {
    pub model_id: String,
    pub status: String, // idle | downloading | done | error
    pub downloaded: u64,
    pub total: u64,
    pub error: Option<String>,
}

impl DownloadState {
    fn new(model_id: &str) -> Self {
        Self {
            model_id: model_id.to_string(),
            status: "idle".into(),
            downloaded: 0,
            total: 0,
            error: None,
        }
    }

    pub fn percent(&self) -> f64 {
        if self.status == "done" {
            return 100.0;
        }
        if self.total == 0 {
            return 0.0;
        }
        let pct = self.downloaded as f64 / self.total as f64 * 100.0;
        (pct.min(100.0) * 10.0).round() / 10.0
    }

    pub fn to_json(&self) -> Value {
        json!({
            "model_id": self.model_id,
            "status": self.status,
            "downloaded": self.downloaded,
            "total": self.total,
            "percent": self.percent(),
            "error": self.error,
        })
    }
}

#[derive(Default)]
pub struct DownloadManager {
    states: Mutex<HashMap<String, Arc<Mutex<DownloadState>>>>,
}

impl DownloadManager {
    pub fn new() -> Self {
        Self::default()
    }

    fn entry(&self, model_id: &str) -> Arc<Mutex<DownloadState>> {
        let mut map = self.states.lock().unwrap();
        map.entry(model_id.to_string())
            .or_insert_with(|| Arc::new(Mutex::new(DownloadState::new(model_id))))
            .clone()
    }

    /// Current state; reflects an already-present model as `done`.
    pub fn state(&self, model_id: &str) -> DownloadState {
        let st = self.entry(model_id);
        let mut guard = st.lock().unwrap();
        if guard.status != "downloading" && is_available(model_id) {
            guard.status = "done".into();
        }
        guard.clone()
    }

    /// Start (or restart) a download in a background thread.
    pub fn start(&self, model_id: &str) -> DownloadState {
        let st = self.entry(model_id);
        {
            let mut guard = st.lock().unwrap();
            if guard.status == "downloading" {
                return guard.clone();
            }
            if is_available(model_id) {
                guard.status = "done".into();
                return guard.clone();
            }
            let info = match model_info(model_id) {
                Some(i) => i,
                None => {
                    guard.status = "error".into();
                    guard.error = Some(format!("unknown model '{model_id}'"));
                    return guard.clone();
                }
            };
            guard.status = "downloading".into();
            guard.error = None;
            guard.downloaded = 0;
            guard.total = info.approx_bytes;
        }

        let st_thread = st.clone();
        let id = model_id.to_string();
        std::thread::spawn(move || run_download(&id, st_thread));
        let snapshot = st.lock().unwrap().clone();
        snapshot
    }
}

fn fail(st: &Arc<Mutex<DownloadState>>, msg: String) {
    let mut g = st.lock().unwrap();
    g.status = "error".into();
    g.error = Some(msg);
}

fn run_download(model_id: &str, st: Arc<Mutex<DownloadState>>) {
    let base = model_base_url();
    let root = match download_root() {
        Some(r) => r.join(model_id),
        None => {
            fail(
                &st,
                "could not resolve a writable download directory".into(),
            );
            return;
        }
    };
    if let Err(e) = std::fs::create_dir_all(&root) {
        fail(&st, format!("create {}: {e}", root.display()));
        return;
    }

    let client = match reqwest::blocking::Client::builder().build() {
        Ok(c) => c,
        Err(e) => {
            fail(&st, format!("http client: {e}"));
            return;
        }
    };

    // Resolve a real total from content-length headers where possible.
    let mut sizes: Vec<Option<u64>> = Vec::with_capacity(MODEL_FILES.len());
    for file in MODEL_FILES {
        let url = format!("{base}/{model_id}/{file}");
        let len = client
            .head(&url)
            .send()
            .ok()
            .and_then(|r| r.content_length());
        sizes.push(len);
    }
    if sizes.iter().all(|s| s.is_some()) {
        let total: u64 = sizes.iter().map(|s| s.unwrap()).sum();
        st.lock().unwrap().total = total;
    }

    let mut downloaded_total: u64 = 0;
    for file in MODEL_FILES {
        let url = format!("{base}/{model_id}/{file}");
        let mut resp = match client.get(&url).send().and_then(|r| r.error_for_status()) {
            Ok(r) => r,
            Err(e) => {
                fail(&st, format!("download {url}: {e}"));
                return;
            }
        };
        let tmp = root.join(format!("{file}.part"));
        let mut out = match std::fs::File::create(&tmp) {
            Ok(f) => f,
            Err(e) => {
                fail(&st, format!("create {}: {e}", tmp.display()));
                return;
            }
        };
        let mut buf = [0u8; 1 << 16];
        loop {
            match resp.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    if let Err(e) = std::io::Write::write_all(&mut out, &buf[..n]) {
                        fail(&st, format!("write {}: {e}", tmp.display()));
                        return;
                    }
                    downloaded_total += n as u64;
                    st.lock().unwrap().downloaded = downloaded_total;
                }
                Err(e) => {
                    fail(&st, format!("read {url}: {e}"));
                    return;
                }
            }
        }
        drop(out);
        if let Err(e) = std::fs::rename(&tmp, root.join(file)) {
            fail(&st, format!("finalize {file}: {e}"));
            return;
        }
    }

    let mut g = st.lock().unwrap();
    g.status = "done".into();
    g.downloaded = g.total.max(downloaded_total);
}
