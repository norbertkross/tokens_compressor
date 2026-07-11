//! Port of `PromptCompressor.__chunk_context`.
//!
//! Long inputs are split into chunks of at most `max_seq_len - 2` subword tokens
//! (leaving room for CLS/SEP), preferring to break at a sentence-ending token
//! (`.` or `\n`). Each chunk is decoded back to a string; the caller re-encodes
//! and compresses it independently, then concatenates the results.

use anyhow::Result;

use crate::tokenizer::Tokenizer;

const MAX_SEQ_LEN: usize = 512;

/// `chunk_end_tokens` default in llmlingua is `[".", "\n"]`. (`"\n"` does not
/// survive WordPiece/SentencePiece tokenization, so in practice `.` is the
/// effective break token — matching the reference.)
const CHUNK_END_TOKENS: &[&str] = &[".", "\n"];

pub fn chunk_context(tokenizer: &Tokenizer, text: &str) -> Result<Vec<String>> {
    let max_len = MAX_SEQ_LEN - 2;
    let origin_tokens = tokenizer.tokenize(text)?;
    let n = origin_tokens.len();
    let mut chunks: Vec<String> = Vec::new();
    let mut st = 0usize;

    let is_end = |tok: &str| CHUNK_END_TOKENS.contains(&tok);

    while st < n {
        // `st + max_len > n - 1`  <=>  the remainder fits in a single chunk.
        if st + max_len > n.saturating_sub(1) {
            chunks.push(tokenizer.convert_tokens_to_string(&origin_tokens[st..n])?);
            break;
        }
        let mut ed = st + max_len;
        for j in 0..(ed - st) {
            if is_end(&origin_tokens[ed - j]) {
                ed -= j;
                break;
            }
        }
        chunks.push(tokenizer.convert_tokens_to_string(&origin_tokens[st..=ed])?);
        st = ed + 1;
    }
    Ok(chunks)
}
