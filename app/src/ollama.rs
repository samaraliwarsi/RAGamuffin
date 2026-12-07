//! Ollama HTTP client: embeddings and streaming chat.

use anyhow::{anyhow, Result};
use serde_json::json;
use std::io::{BufRead, BufReader, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub const OLLAMA_URL: &str = "http://127.0.0.1:11434";

#[derive(Debug, Clone)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

pub fn normalize(v: &mut [f32]) {    let norm: f32 = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in v.iter_mut() {
            *x /= norm;
        }
    }
}

pub fn embed(model: &str, text: &str) -> Result<Vec<f32>> {
    let resp = ureq::post(&format!("{OLLAMA_URL}/api/embeddings"))
        .timeout(Duration::from_secs(180))
        .send_json(json!({ "model": model, "prompt": text }))
        .map_err(|e| anyhow!("embeddings request failed: {e}"))?;

    let value: serde_json::Value = resp.into_json()?;
    let arr = value["embedding"]
        .as_array()
        .ok_or_else(|| anyhow!("response has no embedding array"))?;

    let mut out: Vec<f32> = arr.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
    if out.is_empty() {
        return Err(anyhow!("empty embedding"));
    }
    normalize(&mut out);
    Ok(out)
}

/// Embeds several inputs in one request (`/api/embed`), which is much faster than
/// one call per chunk when indexing a code repository.
pub fn embed_batch(model: &str, texts: &[String]) -> Result<Vec<Vec<f32>>> {
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let resp = ureq::post(&format!("{OLLAMA_URL}/api/embed"))
        .timeout(Duration::from_secs(600))
        .send_json(json!({ "model": model, "input": texts }))
        .map_err(|e| anyhow!("batch embeddings request failed: {e}"))?;

    let value: serde_json::Value = resp.into_json()?;
    let arr = value["embeddings"]
        .as_array()
        .ok_or_else(|| anyhow!("response has no embeddings array"))?;

    let mut out = Vec::with_capacity(arr.len());
    for item in arr {
        let values = item
            .as_array()
            .ok_or_else(|| anyhow!("malformed embedding entry"))?;
        let mut vector: Vec<f32> = values.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
        if vector.is_empty() {
            return Err(anyhow!("empty embedding"));
        }
        normalize(&mut vector);
        out.push(vector);
    }
    if out.len() != texts.len() {
        return Err(anyhow!(
            "expected {} embeddings, received {}",
            texts.len(),
            out.len()
        ));
    }
    Ok(out)
}

pub fn chat_stream<F>(
    model: &str,
    system: &str,
    history: &[ChatMessage],
    temperature: f32,
    num_ctx: u32,
    max_tokens: u32,
    think: bool,
    keep_alive: &str,
    cancel: &AtomicBool,
    mut on_thinking: impl FnMut(&str),
    mut on_chunk: F,
) -> Result<String>
where
    F: FnMut(&str),
{
    let mut messages = vec![json!({ "role": "system", "content": system })];
    for m in history {
        messages.push(json!({ "role": m.role, "content": m.content }));
    }

    let resp = ureq::post(&format!("{OLLAMA_URL}/api/chat"))
        .timeout(Duration::from_secs(300))
        .send_json(json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "think": think,
            "keep_alive": keep_alive,
            "options": {
                "temperature": temperature,
                "num_ctx": num_ctx,
                "num_predict": max_tokens
            }
        }))
        .map_err(|e| anyhow!("chat request failed: {e}"))?;

    let reader = BufReader::new(resp.into_reader());
    let max_chars = (max_tokens as usize).saturating_mul(4).max(1_000);
    let mut emitted = 0usize;
    let mut trace = std::env::var("RAGAMUFFIN_OLLAMA_TRACE")
        .ok()
        .and_then(|path| std::fs::OpenOptions::new().create(true).append(true).open(path).ok());
    let mut finish = String::from("stop");
    for line in reader.lines() {
        if cancel.load(Ordering::Relaxed) {
            break;
        }
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&line) else {
            continue;
        };
        if let Some(err) = value["error"].as_str() {
            return Err(anyhow!("ollama error: {err}"));
        }
        if let Some(thinking) = value["message"]["thinking"].as_str() {
            if !thinking.is_empty() {
                on_thinking(thinking);
            }
        }
        if let Some(content) = value["message"]["content"].as_str() {
            if !content.is_empty() {
                on_chunk(content);
                emitted += content.chars().count();
                if let Some(trace) = trace.as_mut() {
                    let _ = writeln!(trace, "content {} chars (total {emitted})", content.chars().count());
                }
                if emitted >= max_chars {
                    finish = "length".into();
                    if let Some(trace) = trace.as_mut() {
                        let _ = writeln!(trace, "char cap reached");
                    }
                    break;
                }
            }
        }
        if value["done"].as_bool() == Some(true) {
            finish = value["done_reason"]
                .as_str()
                .unwrap_or("stop")
                .to_string();
            if let Some(trace) = trace.as_mut() {
                let _ = writeln!(trace, "done reason={}", value["done_reason"].as_str().unwrap_or(""));
            }
            break;
        }
    }
    Ok(finish)
}

/// Non-streaming completion, used for survey summaries.
pub fn chat_complete(
    model: &str,
    system: &str,
    messages: &[ChatMessage],
    temperature: f32,
    num_ctx: u32,
    keep_alive: &str,
) -> Result<String> {
    let mut payload = vec![json!({ "role": "system", "content": system })];
    for message in messages {
        payload.push(json!({ "role": message.role, "content": message.content }));
    }
    let resp = ureq::post(&format!("{OLLAMA_URL}/api/chat"))
        .timeout(Duration::from_secs(180))
        .send_json(json!({
            "model": model,
            "messages": payload,
            "stream": false,
            "think": false,
            "keep_alive": keep_alive,
            "options": {
                "temperature": temperature,
                "num_ctx": num_ctx,
                "num_predict": 512
            }
        }))
        .map_err(|e| anyhow!("chat request failed: {e}"))?;
    let value: serde_json::Value = resp
        .into_json()
        .map_err(|e| anyhow!("invalid chat response: {e}"))?;
    if let Some(error) = value["error"].as_str() {
        anyhow::bail!("ollama error: {error}");
    }
    value["message"]["content"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| anyhow!("chat response had no content"))
}
