//! Standalone MCP binary (`tc-mcp`). Prefer `token-compressor mcp` for new installs.

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    tc_mcp::run_stdio_server().await
}
