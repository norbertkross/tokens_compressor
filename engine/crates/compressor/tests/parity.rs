//! Integration parity test.
//!
//! Skipped unless `TC_TEST_MODEL_DIR` points at an exported model directory
//! (the export is ~178MB–710MB, so it isn't committed). Run with:
//!
//!   TC_TEST_MODEL_DIR=../models_onnx/bert-base-multilingual \
//!   TC_TEST_FP32=1 cargo test -p tc-compressor --test parity -- --nocapture
//!
//! With `TC_TEST_FP32=1` (model dir contains the fp32 `model.onnx` only) the
//! outputs are asserted to match the Python reference exactly. Otherwise (int8)
//! it only checks that compression happened, since quantization can flip a few
//! borderline words.

use tc_compressor::Compressor;

const SAMPLES: &[&str] = &[
    "You are a helpful assistant. I would like you to please carefully read \
through the following rather long document and then provide me with a \
concise summary that captures all of the most important and salient points.",
    "Please kindly summarize the following text for me, making sure that you \
do not leave out any of the critical details that the reader would need.",
    "The meeting is scheduled for 3 PM on Tuesday. We will discuss the Q4 budget, \
the hiring plan for 2025, and the status of the migration project.",
];

// Verified byte-for-byte against scripts/validate_parity.py's reference_compress
// (the line-for-line port of llmlingua's __compress) using the fp32 model.
const FP32_EXPECTED: &[&str] = &[
    "You helpful assistant. like carefully read long document provide concise summary captures important salient points.",
    "summarize following text for, not leave out critical details reader need.",
    "meeting 3 PM. Q4 budget, hiring plan 2025, migration project.",
];

#[test]
fn parity_against_python_reference() {
    let Ok(model_dir) = std::env::var("TC_TEST_MODEL_DIR") else {
        eprintln!("skipping: set TC_TEST_MODEL_DIR to run the parity test");
        return;
    };
    let exact = std::env::var("TC_TEST_FP32").is_ok();

    let compressor = Compressor::load(&model_dir).expect("load model");
    for (i, sample) in SAMPLES.iter().enumerate() {
        let r = compressor
            .compress(sample, 0.5, None, None, true)
            .expect("compress");
        assert!(
            !r.compressed_text.is_empty(),
            "sample {i} produced empty output"
        );
        assert!(
            r.compressed.tokens < r.original.tokens,
            "sample {i} was not compressed ({} -> {})",
            r.original.tokens,
            r.compressed.tokens
        );
        if exact {
            assert_eq!(r.compressed_text, FP32_EXPECTED[i], "sample {i} mismatch");
        }
    }
}
