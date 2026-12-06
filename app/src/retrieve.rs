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
    let hits = retrieve_hits(store, query, k, anchors)?;
    Ok(format_hits(&hits))
}

pub fn retrieve_multi(
    store: &Store,
    queries: &[String],
    total: usize,
    per_source: usize,
    anchors: &[String],
) -> Result<(String, Vec<String>, usize)> {
    use std::collections::HashMap;

    let mut pool: Vec<crate::db::Hit> = Vec::new();
    let mut seen: HashSet<i64> = HashSet::new();
    for query in queries {
        for hit in retrieve_hits(store, query, total, anchors)? {
            if seen.insert(hit.id) {
                pool.push(hit);
            }
        }
    }

    let mut hits: Vec<crate::db::Hit> = Vec::new();
    let mut per_file: HashMap<String, usize> = HashMap::new();
    for hit in &pool {
        let count = per_file.entry(hit.source.clone()).or_default();
        if *count < per_source && hits.len() < total {
            *count += 1;
            hits.push(hit.clone());
        }
    }
    for hit in &pool {
        if hits.len() >= total {
            break;
        }
        if !hits.iter().any(|existing| existing.id == hit.id) {
            hits.push(hit.clone());
        }
    }

    Ok(format_hits(&hits))
}

pub fn retrieve_hits(
    store: &Store,
    query: &str,
    k: usize,
    anchors: &[String],
) -> Result<Vec<crate::db::Hit>> {
    let query_embedding =
        ollama::embed(crate::indexer::EMBED_MODEL, &format!("search_query: {query}"))?;
    retrieve_hits_with_embedding(store, query, &query_embedding, k, anchors)
}

pub fn retrieve_hits_with_embedding(
    store: &Store,
    query: &str,
    query_embedding: &[f32],
    k: usize,
    anchors: &[String],
) -> Result<Vec<crate::db::Hit>> {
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
        let lexical = store.search_fts(query, 30)?;
        let semantic = store.search_vec(query_embedding, 30)?;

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

    Ok(hits)
}

fn format_hits(hits: &[crate::db::Hit]) -> (String, Vec<String>, usize) {
    let mut context = String::new();
    let mut sources: Vec<String> = Vec::new();
    for hit in hits {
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

    (context, sources, hits.len())
}
