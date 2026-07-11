//! Word-level diff producing GitHub-style segments (equal / delete / insert).
//!
//! Mirrors `prompt_compressor.diffing`: tokenize into runs of whitespace and
//! non-whitespace so the segments rejoin to the exact original text, diff the
//! token sequences, then coalesce adjacent segments of the same kind.

use crate::{DiffOp, DiffType};
use similar::{capture_diff_slices, Algorithm, DiffTag};

/// Split into tokens that alternate whitespace / non-whitespace runs.
fn tokenize(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut start = 0usize;
    let mut prev_ws: Option<bool> = None;

    for (i, ch) in text.char_indices() {
        let is_ws = ch.is_whitespace();
        match prev_ws {
            Some(p) if p != is_ws => {
                tokens.push(&text[start..i]);
                start = i;
            }
            _ => {}
        }
        prev_ws = Some(is_ws);
    }
    if start < text.len() {
        tokens.push(&text[start..]);
    }
    tokens
}

fn push(ops: &mut Vec<DiffOp>, kind: DiffType, text: String) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = ops.last_mut() {
        if last.kind == kind {
            last.text.push_str(&text);
            return;
        }
    }
    ops.push(DiffOp::new(kind, text));
}

pub fn word_diff(original: &str, compressed: &str) -> Vec<DiffOp> {
    let a = tokenize(original);
    let b = tokenize(compressed);
    let mut ops: Vec<DiffOp> = Vec::new();

    for op in capture_diff_slices(Algorithm::Myers, &a, &b) {
        let (tag, old_range, new_range) = (op.tag(), op.old_range(), op.new_range());
        match tag {
            DiffTag::Equal => push(&mut ops, DiffType::Equal, a[old_range].concat()),
            DiffTag::Delete => push(&mut ops, DiffType::Delete, a[old_range].concat()),
            DiffTag::Insert => push(&mut ops, DiffType::Insert, b[new_range].concat()),
            DiffTag::Replace => {
                push(&mut ops, DiffType::Delete, a[old_range].concat());
                push(&mut ops, DiffType::Insert, b[new_range].concat());
            }
        }
    }
    ops
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn equal_text_yields_single_equal_segment() {
        let d = word_diff("hello world", "hello world");
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].kind, DiffType::Equal);
        assert_eq!(d[0].text, "hello world");
    }

    #[test]
    fn deletions_reconstruct_original() {
        let original = "the quick brown fox";
        let compressed = "quick fox";
        let d = word_diff(original, compressed);
        let recon: String = d
            .iter()
            .filter(|o| o.kind != DiffType::Insert)
            .map(|o| o.text.as_str())
            .collect();
        assert_eq!(recon, original);
    }

    #[test]
    fn adjacent_same_kind_are_coalesced() {
        let d = word_diff("a b c d", "");
        // Everything deleted -> exactly one delete segment.
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].kind, DiffType::Delete);
        assert_eq!(d[0].text, "a b c d");
    }
}
