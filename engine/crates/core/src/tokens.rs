//! Token counting against the target-LLM tokenizer (tiktoken).
//!
//! Mirrors `prompt_compressor.tokens`. Headline counts use o200k_base (GPT-4o
//! family) so they reflect what the downstream model is billed for. Falls back
//! to cl100k_base if an unknown encoding is requested.

use std::sync::OnceLock;
use tiktoken_rs::{cl100k_base, o200k_base, CoreBPE};

use crate::TokenStats;

pub const DEFAULT_ENCODING: &str = "o200k_base";

fn o200k() -> &'static CoreBPE {
    static ENC: OnceLock<CoreBPE> = OnceLock::new();
    ENC.get_or_init(|| o200k_base().expect("load o200k_base"))
}

fn cl100k() -> &'static CoreBPE {
    static ENC: OnceLock<CoreBPE> = OnceLock::new();
    ENC.get_or_init(|| cl100k_base().expect("load cl100k_base"))
}

fn encoder(encoding: &str) -> &'static CoreBPE {
    match encoding {
        "o200k_base" => o200k(),
        "cl100k_base" => cl100k(),
        _ => o200k(),
    }
}

pub fn count_tokens(text: &str, encoding: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    encoder(encoding).encode_with_special_tokens(text).len()
}

/// Count non-whitespace runs (matches Python's `\S+`).
pub fn count_words(text: &str) -> usize {
    text.split_whitespace().count()
}

pub fn stats_for(text: &str, encoding: &str) -> TokenStats {
    TokenStats {
        characters: text.chars().count(),
        words: count_words(text),
        tokens: count_tokens(text, encoding),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_is_zero_tokens() {
        assert_eq!(count_tokens("", DEFAULT_ENCODING), 0);
    }

    #[test]
    fn counts_are_positive_and_decrease_with_compression() {
        let long = "please kindly summarize the following document for me";
        let short = "summarize document";
        assert!(count_tokens(long, DEFAULT_ENCODING) > count_tokens(short, DEFAULT_ENCODING));
    }

    #[test]
    fn word_count_matches_whitespace_split() {
        assert_eq!(count_words("the quick  brown fox"), 4);
        assert_eq!(count_words("   "), 0);
    }

    #[test]
    fn unknown_encoding_falls_back() {
        // Should not panic; falls back to o200k.
        assert!(count_tokens("hello world", "nonexistent") > 0);
    }
}
