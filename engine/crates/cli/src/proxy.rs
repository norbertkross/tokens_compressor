//! OpenAI- and Anthropic-compatible reverse proxy that compresses long user messages
//! and injects terse reply-style system instructions.

use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{anyhow, Context, Result};
use axum::{
    body::Body,
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    routing::any,
    Router,
};
use serde_json::{json, Value};
use tc_compressor::{is_available, model_info, Engine, DEFAULT_MODEL_ID};
use tc_core::{
    append_stats_history, sources, StatsHistoryEntry, MIN_COMPRESS_CHARS, REPLY_STYLE_HINT,
};
use tower_http::cors::{Any, CorsLayer};

/// Runtime configuration for the LLM rewrite proxy.
#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub listen: SocketAddr,
    pub upstream: String,
    pub rate: f64,
    pub min_chars: usize,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:8787".parse().expect("valid default listen"),
            upstream: "https://api.openai.com".into(),
            rate: 0.5,
            min_chars: MIN_COMPRESS_CHARS,
        }
    }
}

struct ProxyState {
    engine: Arc<Engine>,
    upstream: String,
    rate: f64,
    min_chars: usize,
    client: reqwest::Client,
}

/// Compress a single string when over the character threshold.
pub fn maybe_compress_text(
    engine: &Engine,
    text: &str,
    rate: f64,
    min_chars: usize,
) -> Result<(String, bool)> {
    if text.chars().count() < min_chars {
        return Ok((text.to_string(), false));
    }
    if !is_available(DEFAULT_MODEL_ID) {
        return Err(anyhow!(
            "compression model '{DEFAULT_MODEL_ID}' is not available"
        ));
    }
    let result = engine.compress(text, rate, None, None, true)?;
    let changed = result.compressed_text != text && result.tokens_saved > 0;
    if changed {
        save_proxy_stats(&result);
    }
    Ok((result.compressed_text, changed))
}

fn save_proxy_stats(result: &tc_core::CompressionResult) {
    let model_name = model_info(DEFAULT_MODEL_ID)
        .map(|m| m.label)
        .unwrap_or(DEFAULT_MODEL_ID);
    let entry =
        StatsHistoryEntry::from_result(result, sources::PROXY, DEFAULT_MODEL_ID, model_name);
    if let Err(e) = append_stats_history(entry) {
        tracing::warn!("failed to save proxy stats history: {e}");
    }
}

fn compress_content_value(
    engine: &Engine,
    content: &mut Value,
    rate: f64,
    min_chars: usize,
) -> Result<bool> {
    let mut any = false;
    match content {
        Value::String(s) => {
            let (out, changed) = maybe_compress_text(engine, s, rate, min_chars)?;
            if changed {
                *s = out;
                any = true;
            }
        }
        Value::Array(parts) => {
            for part in parts {
                if let Some(obj) = part.as_object_mut() {
                    let is_text = obj
                        .get("type")
                        .and_then(|t| t.as_str())
                        .map(|t| t == "text")
                        .unwrap_or(false);
                    if is_text {
                        if let Some(Value::String(text)) = obj.get_mut("text") {
                            let (out, changed) =
                                maybe_compress_text(engine, text, rate, min_chars)?;
                            if changed {
                                *text = out;
                                any = true;
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
    Ok(any)
}

/// Append [`REPLY_STYLE_HINT`] to text unless it is already present.
fn append_reply_style(existing: &str) -> String {
    if existing.contains(REPLY_STYLE_HINT) || existing.contains("Reply tersely:") {
        return existing.to_string();
    }
    if existing.is_empty() {
        REPLY_STYLE_HINT.to_string()
    } else {
        format!("{existing}\n\n{REPLY_STYLE_HINT}")
    }
}

fn append_reply_style_to_content(content: &mut Value) -> bool {
    match content {
        Value::String(s) => {
            let next = append_reply_style(s);
            if next == *s {
                return false;
            }
            *s = next;
            true
        }
        Value::Array(parts) => {
            for part in parts.iter_mut() {
                if let Some(obj) = part.as_object_mut() {
                    let is_text = obj
                        .get("type")
                        .and_then(|t| t.as_str())
                        .map(|t| t == "text")
                        .unwrap_or(false);
                    if is_text {
                        if let Some(Value::String(text)) = obj.get_mut("text") {
                            let next = append_reply_style(text);
                            if next != *text {
                                *text = next;
                                return true;
                            }
                            return false;
                        }
                    }
                }
            }
            parts.push(json!({ "type": "text", "text": REPLY_STYLE_HINT }));
            true
        }
        _ => false,
    }
}

/// Inject terse-output instructions into Anthropic `system` or OpenAI-style system messages.
pub fn inject_reply_style(body: &mut Value) -> bool {
    if let Some(system) = body.get_mut("system") {
        return append_reply_style_to_content(system);
    }

    let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) else {
        return false;
    };

    for msg in messages.iter_mut() {
        let role = msg.get("role").and_then(|r| r.as_str()).unwrap_or("");
        if role == "system" {
            if let Some(content) = msg.get_mut("content") {
                return append_reply_style_to_content(content);
            }
            return false;
        }
    }

    messages.insert(
        0,
        json!({
            "role": "system",
            "content": REPLY_STYLE_HINT
        }),
    );
    true
}

/// Rewrite OpenAI-style `messages` (and Anthropic `messages`) user content in place.
/// Also injects terse reply-style guidance into the system prompt.
pub fn rewrite_request_body(
    engine: &Engine,
    body: &mut Value,
    rate: f64,
    min_chars: usize,
) -> Result<bool> {
    let mut any = false;

    if let Some(messages) = body.get_mut("messages").and_then(|m| m.as_array_mut()) {
        for msg in messages {
            let role = msg
                .get("role")
                .and_then(|r| r.as_str())
                .unwrap_or("")
                .to_string();
            if role != "user" {
                continue;
            }
            if let Some(content) = msg.get_mut("content") {
                if compress_content_value(engine, content, rate, min_chars)? {
                    any = true;
                }
            }
        }
    }

    inject_reply_style(body);
    Ok(any)
}

fn filter_request_headers(headers: &HeaderMap) -> HeaderMap {
    let mut out = HeaderMap::new();
    const SKIP: &[&str] = &[
        "host",
        "content-length",
        "transfer-encoding",
        "connection",
        "accept-encoding",
    ];
    for (name, value) in headers.iter() {
        let lower = name.as_str();
        if SKIP.contains(&lower) {
            continue;
        }
        out.insert(name.clone(), value.clone());
    }
    out
}

async fn proxy_handler(State(state): State<Arc<ProxyState>>, req: Request) -> Response {
    match proxy_handler_inner(state, req).await {
        Ok(resp) => resp,
        Err(err) => {
            tracing::error!("proxy error: {err:#}");
            (
                StatusCode::BAD_GATEWAY,
                axum::Json(json!({ "error": { "message": err.to_string() } })),
            )
                .into_response()
        }
    }
}

async fn proxy_handler_inner(state: Arc<ProxyState>, req: Request) -> Result<Response> {
    let method = req.method().clone();
    let uri = req.uri().clone();
    let headers = req.headers().clone();
    let path_and_query = uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or(uri.path());

    let upstream_base = state.upstream.trim_end_matches('/');
    let target_url = format!("{upstream_base}{path_and_query}");

    let body_bytes = axum::body::to_bytes(req.into_body(), 64 * 1024 * 1024)
        .await
        .context("read request body")?;

    let mut compressed_flag = false;
    let forward_body = if should_rewrite_path(uri.path()) && !body_bytes.is_empty() {
        let mut value: Value = serde_json::from_slice(&body_bytes).context("parse request JSON")?;
        let engine = state.engine.clone();
        let rate = state.rate;
        let min_chars = state.min_chars;
        let (rewritten, changed) = tokio::task::spawn_blocking(move || {
            let changed = rewrite_request_body(&engine, &mut value, rate, min_chars)?;
            Ok::<_, anyhow::Error>((value, changed))
        })
        .await
        .context("join compress task")??;
        compressed_flag = changed;
        serde_json::to_vec(&rewritten)?
    } else {
        body_bytes.to_vec()
    };

    let mut builder = state.client.request(
        reqwest::Method::from_bytes(method.as_str().as_bytes()).unwrap_or(reqwest::Method::POST),
        &target_url,
    );

    let filtered = filter_request_headers(&headers);
    for (name, value) in filtered.iter() {
        if let Ok(v) = reqwest::header::HeaderValue::from_bytes(value.as_bytes()) {
            builder = builder.header(name.as_str(), v);
        }
    }

    if !forward_body.is_empty() {
        builder = builder.body(forward_body);
    }

    let upstream_resp = builder.send().await.context("upstream request")?;
    let status =
        StatusCode::from_u16(upstream_resp.status().as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);

    let mut response_builder = Response::builder().status(status);
    let resp_headers = response_builder.headers_mut().expect("builder has headers");

    for (name, value) in upstream_resp.headers().iter() {
        let lower = name.as_str();
        if lower == "transfer-encoding" || lower == "content-length" {
            continue;
        }
        if let (Ok(hn), Ok(hv)) = (
            HeaderName::from_bytes(name.as_str().as_bytes()),
            HeaderValue::from_bytes(value.as_bytes()),
        ) {
            resp_headers.insert(hn, hv);
        }
    }
    if compressed_flag {
        resp_headers.insert(
            HeaderName::from_static("x-tc-compressed"),
            HeaderValue::from_static("1"),
        );
    }

    let stream = upstream_resp.bytes_stream();
    let body = Body::from_stream(stream);
    response_builder.body(body).context("build proxy response")
}

fn should_rewrite_path(path: &str) -> bool {
    path.ends_with("/chat/completions")
        || path.ends_with("/messages")
        || path == "/v1/chat/completions"
        || path == "/v1/messages"
        || path == "/chat/completions"
        || path == "/messages"
}

async fn health() -> impl IntoResponse {
    axum::Json(json!({ "status": "ok", "service": "tokens-compress-proxy" }))
}

/// Run the rewrite proxy until the process exits.
pub async fn run_proxy(config: ProxyConfig) -> Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .try_init()
        .ok();

    if !is_available(DEFAULT_MODEL_ID) {
        tracing::warn!(
            "model '{DEFAULT_MODEL_ID}' not available — long prompts will fail to compress"
        );
    } else {
        let engine = Engine::new();
        if let Err(e) = engine.load() {
            tracing::warn!("failed to preload model: {e}");
        }
    }

    let state = Arc::new(ProxyState {
        engine: Arc::new(Engine::new()),
        upstream: config.upstream.clone(),
        rate: config.rate,
        min_chars: config.min_chars,
        client: reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(600))
            .build()
            .context("build HTTP client")?,
    });

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/health", axum::routing::get(health))
        .fallback(any(proxy_handler))
        .layer(cors)
        .with_state(state);

    tracing::info!(
        "tokens-compress proxy listening on http://{} → {}",
        config.listen,
        config.upstream
    );
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrite_skips_short_user_message() {
        let engine = Engine::new();
        let mut body = json!({
            "messages": [
                {"role": "system", "content": "you are helpful"},
                {"role": "user", "content": "hi"}
            ]
        });
        let changed = rewrite_request_body(&engine, &mut body, 0.5, MIN_COMPRESS_CHARS).unwrap();
        assert!(!changed);
        assert_eq!(body["messages"][1]["content"], "hi");
        let system = body["messages"][0]["content"].as_str().unwrap();
        assert!(system.contains(REPLY_STYLE_HINT));
        assert!(system.starts_with("you are helpful"));
    }

    #[test]
    fn rewrite_leaves_system_content_uncompressed() {
        let engine = Engine::new();
        let long = "x".repeat(MIN_COMPRESS_CHARS + 10);
        let mut body = json!({
            "messages": [
                {"role": "system", "content": long.clone()},
            ]
        });
        let changed = rewrite_request_body(&engine, &mut body, 0.5, MIN_COMPRESS_CHARS).unwrap();
        assert!(!changed);
        let system = body["messages"][0]["content"].as_str().unwrap();
        assert!(system.starts_with(&long));
        assert!(system.contains(REPLY_STYLE_HINT));
    }

    #[test]
    fn rewrite_handles_anthropic_content_blocks_structure() {
        let engine = Engine::new();
        let mut body = json!({
            "messages": [{
                "role": "user",
                "content": [{"type": "text", "text": "short"}]
            }]
        });
        let changed = rewrite_request_body(&engine, &mut body, 0.5, MIN_COMPRESS_CHARS).unwrap();
        assert!(!changed);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], REPLY_STYLE_HINT);
    }

    #[test]
    fn inject_appends_anthropic_top_level_system() {
        let mut body = json!({
            "system": "be careful",
            "messages": [{"role": "user", "content": "hi"}]
        });
        assert!(inject_reply_style(&mut body));
        let system = body["system"].as_str().unwrap();
        assert!(system.starts_with("be careful"));
        assert!(system.contains(REPLY_STYLE_HINT));
        assert_eq!(body["messages"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn inject_is_idempotent() {
        let mut body = json!({
            "messages": [{"role": "user", "content": "hi"}]
        });
        assert!(inject_reply_style(&mut body));
        assert!(!inject_reply_style(&mut body));
        assert_eq!(body["messages"].as_array().unwrap().len(), 2);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][0]["content"], REPLY_STYLE_HINT);
        assert_eq!(body["messages"][1]["content"], "hi");
    }

    #[test]
    fn should_rewrite_known_paths() {
        assert!(should_rewrite_path("/v1/chat/completions"));
        assert!(should_rewrite_path("/v1/messages"));
        assert!(!should_rewrite_path("/v1/models"));
    }
}
