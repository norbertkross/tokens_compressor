//! Local HTTP API around the Rust compression engine.
//!
//! Pure-Rust replacement for `src/prompt_compressor/server.py` (FastAPI). Same
//! routes, same JSON shapes, same default bind (127.0.0.1:8765). No Python required.

use std::net::SocketAddr;
use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use serde::Deserialize;
use serde_json::json;
use tc_compressor::{registry::is_available, registry::model_info, Engine, DEFAULT_MODEL_ID};
use tower_http::cors::{Any, CorsLayer};

type Shared = Arc<Engine>;

#[derive(Debug, Deserialize)]
struct CompressRequest {
    text: String,
    #[serde(default = "default_rate")]
    rate: f64,
    #[serde(default)]
    target_tokens: Option<i64>,
    #[serde(default)]
    force_tokens: Option<Vec<String>>,
    #[serde(default = "default_true")]
    force_digits: bool,
}

fn default_rate() -> f64 {
    0.5
}
fn default_true() -> bool {
    true
}

/// An error with an HTTP status, serialized as `{"detail": "..."}` to match the
/// FastAPI `HTTPException` shape.
struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({ "detail": self.1 }))).into_response()
    }
}

async fn health() -> impl IntoResponse {
    Json(json!({ "status": "ok" }))
}

async fn status(State(engine): State<Shared>) -> impl IntoResponse {
    Json(engine.status())
}

async fn list_models(State(engine): State<Shared>) -> impl IntoResponse {
    Json(engine.models_snapshot())
}

async fn download_model(
    State(engine): State<Shared>,
    Path(model_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    if model_info(&model_id).is_none() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("Unknown model '{model_id}'."),
        ));
    }
    Ok(Json(engine.start_download(&model_id)))
}

async fn model_progress(
    State(engine): State<Shared>,
    Path(model_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    if model_info(&model_id).is_none() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("Unknown model '{model_id}'."),
        ));
    }
    Ok(Json(engine.download_state(&model_id)))
}

async fn select_model(
    State(engine): State<Shared>,
    Path(model_id): Path<String>,
) -> Result<impl IntoResponse, ApiError> {
    if model_info(&model_id).is_none() {
        return Err(ApiError(
            StatusCode::NOT_FOUND,
            format!("Unknown model '{model_id}'."),
        ));
    }
    if !tc_compressor::registry::is_available(&model_id) {
        return Err(ApiError(
            StatusCode::CONFLICT,
            format!("Model '{model_id}' is not downloaded yet. Download it first."),
        ));
    }
    engine
        .set_active(&model_id)
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    // Loading happens on a blocking thread (ONNX inference is CPU-bound).
    let eng = engine.clone();
    tokio::task::spawn_blocking(move || eng.load())
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(
        json!({ "active_model_id": model_id, "model_loaded": engine.is_loaded() }),
    ))
}

async fn warmup(State(engine): State<Shared>) -> Result<impl IntoResponse, ApiError> {
    let eng = engine.clone();
    tokio::task::spawn_blocking(move || eng.load())
        .await
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
        .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(json!({ "model_loaded": true })))
}

async fn compress(
    State(engine): State<Shared>,
    Json(req): Json<CompressRequest>,
) -> Result<impl IntoResponse, ApiError> {
    let eng = engine.clone();
    let result = tokio::task::spawn_blocking(move || {
        eng.compress(
            &req.text,
            req.rate,
            req.target_tokens,
            req.force_tokens.as_deref(),
            req.force_digits,
        )
    })
    .await
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?
    .map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()))?;
    Ok(Json(result))
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let engine: Shared = Arc::new(Engine::new());

    // Preload the default model when it's already present (bundled or cached) so
    // clients see "Engine ready" immediately instead of "No model".
    let preload = engine.clone();
    tokio::task::spawn_blocking(move || {
        if is_available(DEFAULT_MODEL_ID) {
            match preload.load() {
                Ok(_) => tracing::info!("default model '{DEFAULT_MODEL_ID}' loaded"),
                Err(e) => tracing::warn!("failed to preload default model: {e}"),
            }
        }
    });

    let cors = CorsLayer::new()
        .allow_origin(Any)
        .allow_methods(Any)
        .allow_headers(Any);

    let app = Router::new()
        .route("/health", get(health))
        .route("/status", get(status))
        .route("/models", get(list_models))
        .route("/models/:model_id/download", post(download_model))
        .route("/models/:model_id/progress", get(model_progress))
        .route("/models/:model_id/select", post(select_model))
        .route("/warmup", post(warmup))
        .route("/compress", post(compress))
        .layer(cors)
        .with_state(engine);

    let host = std::env::var("PROMPT_COMPRESSOR_HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let port: u16 = std::env::var("PROMPT_COMPRESSOR_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(8765);
    let addr: SocketAddr = format!("{host}:{port}").parse()?;

    tracing::info!("prompt-compressor (rust) listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
