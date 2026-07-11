//! ONNX Runtime inference for the LLMLingua-2 token-classification model.
//!
//! Loads the exported `model(.int8).onnx`, runs a single sequence through it,
//! and returns the per-token "keep" probability (softmax over the 2 logits,
//! class index from `export_meta.json`).

use std::path::Path;
use std::sync::Mutex;

use anyhow::{anyhow, Context, Result};
use ort::session::{builder::GraphOptimizationLevel, Session};
use ort::value::Tensor;

use crate::tokenizer::Encoded;

pub struct Model {
    session: Mutex<Session>,
    input_names: Vec<String>,
    keep_label_index: usize,
}

impl Model {
    pub fn load(onnx_path: &Path, keep_label_index: usize) -> Result<Self> {
        let session = Session::builder()
            .map_err(|e| anyhow!("ort session builder: {e}"))?
            .with_optimization_level(GraphOptimizationLevel::Level3)
            .map_err(|e| anyhow!("ort optimization level: {e}"))?
            .commit_from_file(onnx_path)
            .map_err(|e| anyhow!("load ONNX model ({}): {e}", onnx_path.display()))?;
        let input_names = session.inputs.iter().map(|i| i.name.clone()).collect();
        Ok(Self {
            session: Mutex::new(session),
            input_names,
            keep_label_index,
        })
    }

    fn needs_type_ids(&self) -> bool {
        self.input_names.iter().any(|n| n == "token_type_ids")
    }

    /// Run inference for one encoded sequence; returns the keep-probability for
    /// every position (length == `enc.ids.len()`).
    pub fn keep_probs(&self, enc: &Encoded) -> Result<Vec<f32>> {
        let seq = enc.ids.len();
        let shape = [1_usize, seq];

        let ids = Tensor::from_array((shape, enc.ids.clone().into_boxed_slice()))
            .map_err(|e| anyhow!("input_ids tensor: {e}"))?;
        let mask = Tensor::from_array((shape, enc.attention_mask.clone().into_boxed_slice()))
            .map_err(|e| anyhow!("attention_mask tensor: {e}"))?;

        let mut session = self.session.lock().unwrap();
        let outputs = if self.needs_type_ids() {
            let type_ids = Tensor::from_array((shape, enc.type_ids.clone().into_boxed_slice()))
                .map_err(|e| anyhow!("token_type_ids tensor: {e}"))?;
            session
                .run(ort::inputs![
                    "input_ids" => ids,
                    "attention_mask" => mask,
                    "token_type_ids" => type_ids,
                ])
                .map_err(|e| anyhow!("onnx run: {e}"))?
        } else {
            session
                .run(ort::inputs![
                    "input_ids" => ids,
                    "attention_mask" => mask,
                ])
                .map_err(|e| anyhow!("onnx run: {e}"))?
        };

        let (shape, logits) = outputs["logits"]
            .try_extract_tensor::<f32>()
            .map_err(|e| anyhow!("extract logits: {e}"))?;

        // logits shape: [1, seq, num_labels]
        let dims: Vec<usize> = shape.iter().map(|&d| d as usize).collect();
        let num_labels = *dims.last().context("logits has no last dim")?;
        if self.keep_label_index >= num_labels {
            return Err(anyhow!(
                "keep_label_index {} out of range (num_labels {num_labels})",
                self.keep_label_index
            ));
        }

        let mut probs = Vec::with_capacity(seq);
        for t in 0..seq {
            let base = t * num_labels;
            // numerically stable softmax over the label dim
            let row = &logits[base..base + num_labels];
            let max = row.iter().cloned().fold(f32::NEG_INFINITY, f32::max);
            let mut sum = 0.0_f32;
            for &v in row {
                sum += (v - max).exp();
            }
            let keep = (row[self.keep_label_index] - max).exp() / sum;
            probs.push(keep);
        }
        Ok(probs)
    }
}
