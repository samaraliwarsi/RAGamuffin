//! Manual model-level evaluation: retrieval -> answer -> citation check.
//!
//! Run from `app/` with a fixture path:
//! `cargo run --example model_eval -- ../eval/story.json`

use anyhow::{Context, Result};
use ragamuffin::{db, indexer, ollama, paths, retrieve};
use serde_json::Value;
use std::path::PathBuf;

fn main() -> Result<()> {
    let fixture_path = std::env::args()
        .nth(1)
        .map(PathBuf::from)
        .context("usage: cargo run --example model_eval -- <fixture.json>")?;
    let fixture_path = fixture_path
        .canonicalize()
        .with_context(|| format!("fixture not found: {}", fixture_path.display()))?;
    let raw = std::fs::read_to_string(&fixture_path)?;
    let fixture: Value = serde_json::from_str(&raw)?;
    let base = fixture_path
        .parent()
        .context("fixture has no parent directory")?;
    let vault = base.join(
        fixture["vault"]
            .as_str()
            .context("fixture needs a vault path")?,
    );
    let model = std::env::var("RAGAMUFFIN_EVAL_MODEL")
        .ok()
        .or_else(|| fixture["model"].as_str().map(str::to_string))
        .context("fixture needs a model")?;
    let cases = fixture["cases"]
        .as_array()
        .context("fixture needs a cases array")?;

    let index_dir = vault.join(".muffinindex");
    std::fs::create_dir_all(&index_dir)?;
    std::fs::create_dir_all(vault.join(".muffindata"))?;
    let ignore = vault.join(".muffinignore");
    if !ignore.exists() {
        std::fs::write(&ignore, ".muffinindex/\n.muffindata/\n")?;
    }
    let db_path = paths::vault_local_db(vault.to_string_lossy().as_ref());
    let mut store = db::Store::open(&db_path)?;
    indexer::sync(&mut store, &vault, |path| println!("indexing {path}"))?;
    println!("model: {model}\nvault: {}\n", vault.display());

    let mut failures = 0;
    for case in cases {
        let question = case["question"].as_str().context("case needs a question")?;
        let expected: Vec<&str> = case["expected_sources"]
            .as_array()
            .context("case needs expected_sources")?
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let (context, sources, _) = retrieve(&store, question, 6, &[])?;
        let prompt = format!(
            "Context from the vault:\n{context}\n\nQuestion: {question}\n\n\
             Answer only from the context. Cite every factual claim with the source path in \
             this exact form: [source: path]."
        );
        let answer = ollama::chat_complete(
            &model,
            "You are a careful assistant. Do not invent facts or source paths.",
            &[ollama::ChatMessage {
                role: "user".into(),
                content: prompt,
            }],
            0.0,
            8192,
            "5m",
        )?;
        let missing: Vec<&str> = expected
            .iter()
            .copied()
            .filter(|path| !answer.contains(&format!("[source: {path}]")))
            .collect();
        if missing.is_empty() {
            println!("PASS  {question}");
        } else {
            failures += 1;
            println!("FAIL  {question}");
            println!("      retrieved: {sources:?}");
            println!("      missing citations: {missing:?}");
            println!(
                "      answer: {}",
                answer.chars().take(500).collect::<String>()
            );
        }
    }

    if failures > 0 {
        std::process::exit(1);
    }
    println!("\nall {} cases passed", cases.len());
    Ok(())
}
