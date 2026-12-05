//! Hybrid retrieval: anchored notes first, then dense + BM25 fused with RRF.

use crate::db::Store;
use crate::ollama;
use anyhow::Result;
use std::collections::HashSet;

pub fn retrieve(
    store: &Store,
    query: &str,
    k: usize,
    anchors: &[String],
) -> Result<(String, Vec<String>, usize)> {
    use std::collections::HashMap;

    let mut hits: Vec<crate::db::Hit> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();

    if !anchors.is_empty() {
        for hit in store.hits_for_sources(anchors)? {
            if seen.insert(hit.id) {
                hits.push(hit);
            }
        }
    }

    if hits.len() < k {
        let query_embedding =
            ollama::embed(crate::indexer::EMBED_MODEL, &format!("search_query: {query}"))?;
        let lexical = store.search_fts(query, 30)?;
        let semantic = store.search_vec(&query_embedding, 30)?;

        let mut scores: HashMap<i64, f64> = HashMap::new();
        for (rank, id) in lexical.iter().enumerate() {
            *scores.entry(*id).or_default() += 1.0 / (60.0 + rank as f64 + 1.0);
        }
        for (rank, (id, _)) in semantic.iter().enumerate() {
            *scores.entry(*id).or_default() += 1.0 / (60.0 + rank as f64 + 1.0);
        }

        let mut ranked: Vec<(i64, f64)> = scores.into_iter().collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));

        for (id, _) in ranked {
            if hits.len() >= k {
                break;
            }
            for hit in store.hits(&[id])? {
                if seen.insert(hit.id) {
                    hits.push(hit);
                }
            }
        }
    }

    let mut context = String::new();
    let mut sources: Vec<String> = Vec::new();
    for hit in &hits {
        context.push_str(&format!("--- Source: {} ---\n", hit.source));
        if !hit.heading.is_empty() {
            context.push_str(&format!("## {}\n", hit.heading));
        }
        context.push_str(&hit.text);
        context.push_str("\n\n");
        if !sources.iter().any(|s| s == &hit.source) {
            sources.push(hit.source.clone());
        }
    }

    Ok((context, sources, hits.len()))
}
