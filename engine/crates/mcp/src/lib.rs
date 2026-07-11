//! Model Context Protocol server exposing prompt compression over stdio.
//!
//! Same two tools as the legacy Python FastMCP server: `compress_prompt` and
//! `compress_prompt_with_stats`.

use std::sync::Arc;

use rmcp::handler::server::router::tool::ToolRouter;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::model::{CallToolResult, Content, ErrorData as McpError, ServerCapabilities, ServerInfo};
use rmcp::{schemars, tool, tool_handler, tool_router, ServerHandler, ServiceExt};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::json;
use tc_compressor::{is_available, model_info, model_missing_message, Engine, DEFAULT_MODEL_ID};
use tc_core::{
    append_stats_history, should_compress, sources, StatsHistoryEntry, COMPRESS_GUIDANCE,
    DEFAULT_ENCODING, REPLY_STYLE_HINT,
};

/// Server-wide guidance read by MCP clients at initialization.
const MCP_INSTRUCTIONS: &str = COMPRESS_GUIDANCE;
#[derive(Debug, Deserialize, JsonSchema)]
struct CompressArgs {
    /// The prompt/context to compress.
    text: String,
    /// Fraction of tokens to keep, 0-1 (lower = more aggressive). Default 0.5.
    #[serde(default = "default_rate")]
    rate: f64,
    /// Aim for this many tokens instead of a rate (optional).
    #[serde(default)]
    target_tokens: Option<i64>,
}

fn default_rate() -> f64 {
    0.5
}

#[derive(Clone)]
struct PromptCompressor {
    engine: Arc<Engine>,
    #[allow(dead_code)]
    tool_router: ToolRouter<Self>,
}

#[tool_router]
impl PromptCompressor {
    fn new() -> Self {
        Self {
            engine: Arc::new(Engine::new()),
            tool_router: Self::tool_router(),
        }
    }

    /// Under-threshold inputs return unchanged without loading the model.
    fn skip_result(
        text: &str,
        rate: f64,
        target_tokens: Option<i64>,
    ) -> tc_core::CompressionResult {
        tc_core::CompressionResult::build(text, text, Some(rate), target_tokens, DEFAULT_ENCODING)
    }

    async fn run_compress(
        &self,
        args: CompressArgs,
    ) -> Result<(tc_core::CompressionResult, bool), McpError> {
        if !should_compress(&args.text) {
            return Ok((
                Self::skip_result(&args.text, args.rate, args.target_tokens),
                true,
            ));
        }

        if !is_available(DEFAULT_MODEL_ID) {
            return Err(McpError::internal_error(
                model_missing_message(DEFAULT_MODEL_ID),
                None,
            ));
        }

        let engine = self.engine.clone();
        let result = tokio::task::spawn_blocking(move || {
            engine.compress(&args.text, args.rate, args.target_tokens, None, true)
        })
        .await
        .map_err(|e| McpError::internal_error(e.to_string(), None))?
        .map_err(|e| McpError::internal_error(e.to_string(), None))?;

        Self::save_stats_history(&result);
        Ok((result, false))
    }

    fn save_stats_history(result: &tc_core::CompressionResult) {
        let model_name = model_info(DEFAULT_MODEL_ID)
            .map(|m| m.label)
            .unwrap_or(DEFAULT_MODEL_ID);
        let entry =
            StatsHistoryEntry::from_result(result, sources::MCP, DEFAULT_MODEL_ID, model_name);
        if let Err(e) = append_stats_history(entry) {
            tracing::warn!("failed to save stats history: {e}");
        }
    }

    #[tool(
        description = "REQUIRED for long prompts/documents/context (>~200 tokens or ~800 chars): \
compress with LLMLingua-2 before reasoning. Safe on short input (returns text unchanged). \
Returns compressed prompt text only. After using compressed context, reply tersely."
    )]
    async fn compress_prompt(
        &self,
        Parameters(args): Parameters<CompressArgs>,
    ) -> Result<CallToolResult, McpError> {
        let (result, _skipped) = self.run_compress(args).await?;
        Ok(CallToolResult::success(vec![Content::text(
            result.compressed_text,
        )]))
    }

    #[tool(
        description = "Compress a prompt and return JSON with compressed_text, token stats, \
skipped (true when under ~800 chars / ~200 tokens), and reply_style. Prefer compress_prompt unless you \
need savings numbers. Safe on short input."
    )]
    async fn compress_prompt_with_stats(
        &self,
        Parameters(args): Parameters<CompressArgs>,
    ) -> Result<CallToolResult, McpError> {
        let (result, skipped) = self.run_compress(args).await?;
        let payload = json!({
            "compressed_text": result.compressed_text,
            "original_tokens": result.original.tokens,
            "compressed_tokens": result.compressed.tokens,
            "tokens_saved": result.tokens_saved,
            "tokens_saved_ratio": result.tokens_saved_ratio,
            "encoding": result.encoding,
            "skipped": skipped,
            "reply_style": REPLY_STYLE_HINT,
        });
        Ok(CallToolResult::success(vec![Content::text(
            serde_json::to_string(&payload)
                .map_err(|e| McpError::internal_error(e.to_string(), None))?,
        )]))
    }
}

#[tool_handler]
impl ServerHandler for PromptCompressor {
    fn get_info(&self) -> ServerInfo {
        ServerInfo::new(ServerCapabilities::builder().enable_tools().build())
            .with_instructions(MCP_INSTRUCTIONS)
    }
}

/// Run the MCP server on stdio (stdout = JSON-RPC, stderr = logs).
pub async fn run_stdio_server() -> anyhow::Result<()> {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let service = PromptCompressor::new()
        .serve(rmcp::transport::stdio())
        .await?;
    service.waiting().await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tc_core::{MIN_COMPRESS_CHARS, MIN_COMPRESS_TOKENS};

    #[test]
    fn mcp_instructions_cover_input_and_output() {
        assert!(MCP_INSTRUCTIONS.contains("compress_prompt"));
        assert!(MCP_INSTRUCTIONS.contains("terse") || MCP_INSTRUCTIONS.contains("tersely"));
        assert!(MCP_INSTRUCTIONS.contains("MUST") || MCP_INSTRUCTIONS.contains("REQUIRED"));
    }

    #[test]
    fn reply_style_hint_is_non_empty() {
        assert!(!REPLY_STYLE_HINT.is_empty());
    }

    #[test]
    fn skip_result_preserves_short_text() {
        let text = "short prompt";
        let result = PromptCompressor::skip_result(text, 0.5, None);
        assert_eq!(result.compressed_text, text);
        assert_eq!(result.tokens_saved, 0);
    }

    #[test]
    fn under_threshold_detected() {
        assert!(!should_compress("tiny"));
        assert!(should_compress(&"word ".repeat(MIN_COMPRESS_TOKENS + 20)));
        assert_eq!(MIN_COMPRESS_CHARS, 800);
    }
}
