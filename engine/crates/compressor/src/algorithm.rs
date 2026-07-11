//! Verbatim Rust port of LLMLingua-2's token selection algorithm.
//!
//! This mirrors `scripts/validate_parity.py::reference_compress` (itself a
//! line-for-line port of `llmlingua/prompt_compressor.py::__compress` plus the
//! `is_begin_of_new_word`/`get_pure_token` helpers from `llmlingua/utils.py`),
//! which was validated at 100% word agreement against the real `llmlingua`
//! reference. Treat that script as the authoritative spec; keep this in lockstep.

use crate::tokenizer::Tokenizer;

/// Punctuation/structure that must never be dropped, matching the Python
/// `DEFAULT_FORCE_TOKENS`.
pub const DEFAULT_FORCE_TOKENS: &[&str] = &["\n", ".", "!", "?", ",", ":", ";"];

/// `string.punctuation` from Python — used by the XLM-RoBERTa word-start rule.
const PY_PUNCTUATION: &str = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~";

fn has_digit(s: &str) -> bool {
    s.chars().any(|c| c.is_ascii_digit())
}

/// Mirrors `llmlingua.utils.is_begin_of_new_word`.
fn is_begin_of_new_word(token: &str, model_name: &str, force_tokens: &[String]) -> bool {
    if model_name.contains("bert-base-multilingual-cased") {
        let stripped = token.trim_start_matches('#');
        if force_tokens.iter().any(|t| t == stripped) {
            return true;
        }
        !token.starts_with("##")
    } else if model_name.contains("xlm-roberta-large") {
        if (token.chars().count() == 1 && PY_PUNCTUATION.contains(token))
            || force_tokens.iter().any(|t| t == token)
        {
            return true;
        }
        token.starts_with('\u{2581}')
    } else {
        !token.starts_with("##")
    }
}

/// Mirrors `llmlingua.utils.get_pure_token`.
fn get_pure_token(token: &str, model_name: &str) -> String {
    if model_name.contains("bert-base-multilingual-cased") {
        token.trim_start_matches('#').to_string()
    } else if model_name.contains("xlm-roberta-large") {
        token.trim_start_matches('\u{2581}').to_string()
    } else {
        token.trim_start_matches('#').to_string()
    }
}

/// A single active token feeding the merge step: its string, keep-probability,
/// and whether the tokenizer flagged it as a special token (CLS/SEP/…).
pub struct ActiveToken {
    pub token: String,
    pub prob: f32,
    pub is_special: bool,
}

/// Mirrors `PromptCompressor.__merge_token_to_word`: merge subword tokens into
/// whole words, carrying a list of per-token probabilities for each word.
fn merge_token_to_word(
    active: &[ActiveToken],
    model_name: &str,
    force_tokens: &[String],
    force_reserve_digit: bool,
) -> (Vec<String>, Vec<Vec<f64>>) {
    let mut words: Vec<String> = Vec::new();
    let mut word_probs: Vec<Vec<f64>> = Vec::new();

    for at in active {
        if at.is_special {
            continue;
        }
        if is_begin_of_new_word(&at.token, model_name, force_tokens) {
            let pure = get_pure_token(&at.token, model_name);
            let p = if force_tokens.contains(&pure) {
                1.0_f64
            } else {
                at.prob as f64
            };
            words.push(at.token.clone());
            let entry = if force_reserve_digit && has_digit(&at.token) {
                1.0
            } else {
                p
            };
            word_probs.push(vec![entry]);
        } else {
            let pure = get_pure_token(&at.token, model_name);
            if let Some(last) = words.last_mut() {
                last.push_str(&pure);
            }
            let entry = if force_reserve_digit && has_digit(&at.token) {
                1.0
            } else {
                at.prob as f64
            };
            if let Some(last) = word_probs.last_mut() {
                last.push(entry);
            }
        }
    }
    (words, word_probs)
}

/// `numpy.percentile` with the default linear interpolation. `q` is in [0, 100].
fn percentile(values: &[f64], q: f64) -> f64 {
    debug_assert!(!values.is_empty());
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let n = sorted.len();
    if n == 1 {
        return sorted[0];
    }
    let mut rank = (q / 100.0) * (n as f64 - 1.0);
    if rank < 0.0 {
        rank = 0.0;
    }
    if rank > (n as f64 - 1.0) {
        rank = n as f64 - 1.0;
    }
    let lo = rank.floor() as usize;
    let hi = rank.ceil() as usize;
    if lo == hi {
        return sorted[lo];
    }
    let frac = rank - lo as f64;
    sorted[lo] + frac * (sorted[hi] - sorted[lo])
}

/// Truncating int cast matching Python's `int()` on a non-negative float.
fn py_int(x: f64) -> f64 {
    x.trunc()
}

/// The exact selection algorithm for a single chunk.
///
/// Direct port of `reference_compress()`. `oai_token_len` returns the number of
/// cl100k (GPT-3.5/4) tokens for a word — the weighting LLMLingua-2 uses for its
/// percentile threshold.
#[allow(clippy::too_many_arguments)]
pub fn compress_chunk(
    active: &[ActiveToken],
    tokenizer: &Tokenizer,
    model_name: &str,
    rate: f64,
    force_tokens: &[String],
    force_reserve_digit: bool,
    drop_consecutive: bool,
    oai_token_len: &dyn Fn(&str) -> usize,
) -> anyhow::Result<String> {
    let (words, word_prob_lists) =
        merge_token_to_word(active, model_name, force_tokens, force_reserve_digit);

    if words.is_empty() {
        return Ok(String::new());
    }

    let mut word_probs: Vec<f64> = word_prob_lists
        .iter()
        .map(|p| p.iter().sum::<f64>() / p.len() as f64)
        .collect();

    let reduce_rate = (1.0 - rate).max(0.0);

    let is_force = |w: &str| force_tokens.iter().any(|t| t == w);

    if drop_consecutive {
        let threshold = percentile(&word_probs, py_int(100.0 * reduce_rate));
        let mut is_token_between = false;
        let mut prev: Option<&str> = None;
        for i in 0..words.len() {
            let word = words[i].as_str();
            if is_force(word) {
                if is_token_between {
                    is_token_between = false;
                } else if prev == Some(word) {
                    word_probs[i] = 0.0;
                }
                prev = Some(&words[i]);
            } else {
                is_token_between |= word_probs[i] > threshold;
            }
        }
    }

    // Threshold computed at the (cl100k) token level: each word's prob is
    // repeated by the number of GPT tokens it encodes to.
    let mut new_token_probs: Vec<f64> = Vec::new();
    for (word, wp) in words.iter().zip(word_probs.iter()) {
        let num_token = oai_token_len(word).max(1);
        for _ in 0..num_token {
            new_token_probs.push(*wp);
        }
    }
    let threshold = percentile(&new_token_probs, py_int(100.0 * reduce_rate + 1.0));

    let mut keep_words: Vec<String> = Vec::new();
    for (word, wp) in words.iter().zip(word_probs.iter()) {
        if *wp > threshold || (threshold == 1.0 && *wp == threshold) {
            if drop_consecutive
                && is_force(word)
                && keep_words.last().map(|w| w == word).unwrap_or(false)
            {
                continue;
            }
            keep_words.push(word.clone());
        }
    }

    tokenizer.convert_tokens_to_string(&keep_words)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentile_matches_numpy_linear() {
        let v = vec![0.0, 1.0, 2.0, 3.0, 4.0];
        // np.percentile([0,1,2,3,4], 50) == 2.0
        assert!((percentile(&v, 50.0) - 2.0).abs() < 1e-9);
        // np.percentile([0,1,2,3,4], 25) == 1.0
        assert!((percentile(&v, 25.0) - 1.0).abs() < 1e-9);
        // np.percentile([0,1,2,3,4], 51) == 2.04
        assert!((percentile(&v, 51.0) - 2.04).abs() < 1e-9);
    }

    #[test]
    fn percentile_single_element() {
        assert_eq!(percentile(&[0.7], 51.0), 0.7);
    }

    #[test]
    fn bert_word_start_rules() {
        let force: Vec<String> = DEFAULT_FORCE_TOKENS.iter().map(|s| s.to_string()).collect();
        let m = "microsoft/llmlingua-2-bert-base-multilingual-cased-meetingbank";
        assert!(is_begin_of_new_word("care", m, &force));
        assert!(!is_begin_of_new_word("##fully", m, &force));
        assert_eq!(get_pure_token("##fully", m), "fully");
        // A '.' force token is always a word start.
        assert!(is_begin_of_new_word(".", m, &force));
    }

    #[test]
    fn xlm_word_start_rules() {
        let force: Vec<String> = DEFAULT_FORCE_TOKENS.iter().map(|s| s.to_string()).collect();
        let m = "microsoft/llmlingua-2-xlm-roberta-large-meetingbank";
        assert!(is_begin_of_new_word("\u{2581}care", m, &force));
        assert!(!is_begin_of_new_word("fully", m, &force));
        assert!(is_begin_of_new_word(".", m, &force));
        assert_eq!(get_pure_token("\u{2581}care", m), "care");
    }
}
