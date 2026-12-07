//! Command-line companion for indexing and querying without the GUI.
//!
//! Usage:
//!   ragamuffin-cli --selftest
//!   ragamuffin-cli --index
//!   ragamuffin-cli --stats
//!   ragamuffin-cli --ask "How does indexing work?"

use ragamuffin::{db, indexer, ollama, paths, retrieve, settings};
use std::sync::atomic::AtomicBool;

fn main() -> anyhow::Result<()> {
    paths::migrate_legacy_location();
    paths::migrate_index_to_vault(&settings::load());
    let args: Vec<String> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        Some("--selftest") => selftest(),
        Some("--index") => index(),
        Some("--stats") => stats(),
        Some("--ask") => {
            let query = args.iter().skip(2).cloned().collect::<Vec<_>>().join(" ");
            ask(&query)
        }
        _ => {
            eprintln!(
                "usage: ragamuffin-cli [--selftest|--index|--stats|--ask <question>]"
            );
            std::process::exit(2);
        }
    }
}

fn selftest() -> anyhow::Result<()> {
    let store = db::Store::in_memory()?;
    store.conn.execute(
        "INSERT INTO notes(path, title, hash, mtime) VALUES('a.md', 'A', 'h', 0)",
        [],
    )?;
    store.conn.execute(
        "INSERT INTO chunks(note_id, heading, ord, text, search_text, embedding)
         VALUES(1, '', 0, 'Example note text', 'Example note text', X'00000000')",
        [],
    )?;
    let found: String = store.conn.query_row(
        "SELECT search_text FROM chunks_fts WHERE chunks_fts MATCH 'example' LIMIT 1",
        [],
        |r| r.get(0),
    )?;
    println!("selftest: FTS5 available, query returned: {found}");
    Ok(())
}

fn index() -> anyhow::Result<()> {
    let settings = settings::load();
    let db_path = paths::current_db(&settings);
    paths::migrate_legacy_db(&db_path);
    let mut store = db::Store::open(&db_path)?;
    let started = std::time::Instant::now();
    let stats = indexer::sync(&mut store, &settings::vault_path(&settings), |path| {
        println!("indexing {path}")
    })?;
    let (notes, chunks) = store.stats()?;
    println!(
        "done in {:.1}s: {} changed, {} chunks, {} unchanged, {} removed -> {} notes / {} chunks",
        started.elapsed().as_secs_f32(),
        stats.files,
        stats.chunks,
        stats.skipped,
        stats.removed,
        notes,
        chunks
    );
    Ok(())
}

fn stats() -> anyhow::Result<()> {
    let settings = settings::load();
    let db_path = paths::current_db(&settings);
    paths::migrate_legacy_db(&db_path);
    let store = db::Store::open(&db_path)?;
    let (notes, chunks) = store.stats()?;
    println!("data: {}", paths::data_dir().display());
    println!("vault: {}", settings::vault_path(&settings).display());
    println!("notes={notes} chunks={chunks}");
    for source in store.sources()? {
        println!("  {source}");
    }
    Ok(())
}

fn ask(query: &str) -> anyhow::Result<()> {
    if query.trim().is_empty() {
        anyhow::bail!("usage: ragamuffin-cli --ask <question>");
    }
    let settings = settings::load();
    let db_path = paths::current_db(&settings);
    paths::migrate_legacy_db(&db_path);
    let store = db::Store::open(&db_path)?;

    let started = std::time::Instant::now();
    let (context, sources, hit_count) = retrieve(&store, query, 6, &[])?;
    println!(
        "retrieved {hit_count} hits in {}ms",
        started.elapsed().as_millis()
    );
    println!("sources: {}\n", sources.join(", "));

    let messages = vec![ollama::ChatMessage {
        role: "user".into(),
        content: format!("Context from the novel's notes:\n{context}\n\nUser Question: {query}"),
    }];
    let cancel = AtomicBool::new(false);
    let finish = ollama::chat_stream(
        &settings.model,
        &settings.system_prompt,
        &messages,
        settings::temperature(&settings.mode),
        settings.num_ctx,
        800,
        false,
        &settings.keep_alive,
        &cancel,
        |_| {},
        |chunk| {
            use std::io::Write;
            print!("{chunk}");
            std::io::stdout().flush().ok();
        },
    )?;
    if finish == "length" {
        eprintln!("\n[stopped at model length limit]");
    }
    println!();
    Ok(())
}
