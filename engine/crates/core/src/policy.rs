//! Shared compression policy used by MCP, agent guidance, hooks, and the proxy.

use crate::tokens::{count_tokens, DEFAULT_ENCODING};

/// Token threshold above which compression should run.
pub const MIN_COMPRESS_TOKENS: usize = 200;

/// Character heuristic paired with [`MIN_COMPRESS_TOKENS`] (~4 chars/token).
/// Used by the proxy `--min-chars` default and fast length checks.
pub const MIN_COMPRESS_CHARS: usize = 800;

/// Documented token threshold (alias of [`MIN_COMPRESS_TOKENS`]).
pub const MIN_COMPRESS_TOKENS_HINT: usize = MIN_COMPRESS_TOKENS;

/// Whether `text` is long enough to benefit from compression (tiktoken count).
pub fn should_compress(text: &str) -> bool {
    count_tokens(text, DEFAULT_ENCODING) >= MIN_COMPRESS_TOKENS
}

/// Imperative guidance shared by MCP server instructions and agent rules.
pub const COMPRESS_GUIDANCE: &str = "\
Save tokens on input and output.\n\
\n\
REQUIRED — long context:\n\
- If the user prompt, pasted document, or context block is long \
(>~200 tokens or ~800 characters), you MUST call the compress_prompt MCP tool \
before reasoning over that text.\n\
- Prefer compress_prompt (returns compressed text only). Use \
compress_prompt_with_stats only when you need savings numbers.\n\
- compress_prompt is safe on short input: under-threshold text is returned unchanged.\n\
\n\
Do NOT compress:\n\
- Short prompts under ~800 characters\n\
- Small code-only diffs already under the threshold\n\
- Text that is already clearly compressed\n\
\n\
After using compressed context, reply tersely: no preamble, no filler, no restating \
the question, no unsolicited warnings or pleasantries. Short technical prose only; \
preserve code, paths, and numbers exactly.";

/// Compact session/hook reminder (Cursor sessionStart, etc.).
pub const COMPRESS_SESSION_HINT: &str = "\
TokensCompressor is enabled. For any long user prompt, document, or context \
(>~200 tokens / ~800 chars), call compress_prompt before reasoning. \
Short inputs are fine to pass through; the tool no-ops under the threshold. \
Keep replies terse.";

/// Output-style instruction injected by the rewrite proxy (and MCP stats tool).
/// Proxy-only: no MCP tool references — input compression is already applied on the wire.
pub const REPLY_STYLE_HINT: &str = "\
Reply tersely: no preamble, filler, or restating the question. \
Short technical prose only; preserve code, paths, and numbers exactly.";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_text_should_not_compress() {
        assert!(!should_compress("hello world"));
    }

    #[test]
    fn long_text_should_compress() {
        // Dense "x" runs tokenize far below char/4; use spaced words for ~200 tokens.
        let text = "word ".repeat(MIN_COMPRESS_TOKENS + 20);
        assert!(should_compress(&text));
        assert!(!should_compress("short"));
    }

    #[test]
    fn guidance_mentions_tool_and_threshold() {
        assert!(COMPRESS_GUIDANCE.contains("compress_prompt"));
        assert!(COMPRESS_GUIDANCE.contains("800"));
        assert!(COMPRESS_GUIDANCE.contains("200"));
        assert!(COMPRESS_SESSION_HINT.contains("compress_prompt"));
    }

    #[test]
    fn reply_style_hint_is_terse_only() {
        assert!(REPLY_STYLE_HINT.contains("tersely") || REPLY_STYLE_HINT.contains("terse"));
        assert!(!REPLY_STYLE_HINT.contains("compress_prompt"));
    }
}
