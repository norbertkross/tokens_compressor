//! Parity helper: compress the validate_parity.py SAMPLES with the Rust engine
//! and print each result as a JSON line, so it can be diffed against the Python
//! reference (`scripts/print_ref.py`).
//!
//! Usage: cargo run -p tc-compressor --example parity -- <model_dir> [rate]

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

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args().skip(1);
    let model_dir = args.next().expect("usage: parity <model_dir> [rate]");
    let rate: f64 = args.next().map(|s| s.parse().unwrap()).unwrap_or(0.5);

    let compressor = Compressor::load(&model_dir)?;
    for s in SAMPLES {
        let r = compressor.compress(s, rate, None, None, true)?;
        println!("{}", serde_json::to_string(&r.compressed_text)?);
    }
    Ok(())
}
