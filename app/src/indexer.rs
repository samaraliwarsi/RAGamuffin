//! Vault walker and chunkers for Markdown notes and source code.

use crate::db::Store;
use crate::ollama;
use ignore::WalkBuilder;
use anyhow::Result;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::path::Path;

pub const EMBED_MODEL: &str = "nomic-embed-text";
const TARGET_CHARS: usize = 1000;
const MAX_CHARS: usize = 1600;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const EMBED_BATCH: usize = 16;
/// Bump when chunking changes so existing notes are re-indexed on the next sync.
const CHUNKER_VERSION: &str = "4";

/// Source-code extensions that are indexed as code rather than Markdown.
const CODE_EXTENSIONS: &[&str] = &[
    "ts", "tsx", "js", "jsx", "mjs", "cjs", "svelte", "astro", "vue", "rs", "py", "css", "scss",
    "sass", "html", "json", "toml", "yaml", "yml", "sql", "sh", "ps1",
];

#[derive(Debug, Default)]
pub struct Stats {
    pub files: usize,
    pub chunks: usize,
    pub skipped: usize,
    pub removed: usize,
}

fn is_markdown(extension: &str) -> bool {
    matches!(extension, "md" | "mdx")
}

fn is_indexable(extension: &str) -> bool {
    is_markdown(extension) || CODE_EXTENSIONS.contains(&extension)
}

pub fn sync(store: &mut Store, vault: &Path, mut progress: impl FnMut(&str)) -> Result<Stats> {
    if vault.as_os_str().is_empty() {
        anyhow::bail!("no vault path is set; choose one in Settings");
    }
    if !vault.is_dir() {
        anyhow::bail!("vault path does not exist: {}", vault.display());
    }

    let mut stats = Stats::default();
    let mut current_files: HashSet<String> = HashSet::new();

    let mut builder = WalkBuilder::new(vault);
    builder
        .hidden(true)
        .follow_links(false)
        .git_ignore(true)
        .git_global(false)
        .git_exclude(true)
        .require_git(false)
        .add_custom_ignore_filename(".muffinignore")
        .filter_entry(|entry| !is_ignored_dir(entry));

    for entry in builder.build().flatten() {
        let Some(file_type) = entry.file_type() else {
            continue;
        };
        if !file_type.is_file() {
            continue;
        }
        let path = entry.path();
        let Some(extension) = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
        else {
            continue;
        };
        if !is_indexable(&extension) || is_lockfile(path) {
            continue;
        }
        let Ok(metadata) = std::fs::metadata(path) else {
            continue;
        };
        if metadata.len() > MAX_FILE_BYTES {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(path) else {
            continue; // binary or non-UTF-8
        };

        let relative = path
            .strip_prefix(vault)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        current_files.insert(relative.clone());
        let hash = format!(
            "{:x}",
            Sha256::digest(format!("{CHUNKER_VERSION}\n{raw}").as_bytes())
        );

        if store.note_hash(&relative)?.as_deref() == Some(hash.as_str()) {
            stats.skipped += 1;
            continue;
        }

        progress(&relative);
        let title = path
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();
        let markdown = is_markdown(&extension);
        let chunks = if markdown {
            chunk_sections(&strip_frontmatter(&raw))
        } else {
            chunk_code(&raw)
        };
        let context_label = if markdown {
            title.clone()
        } else {
            relative.clone()
        };

        let mut inputs = Vec::with_capacity(chunks.len());
        for (heading, text) in &chunks {
            let contextual = if heading.is_empty() {
                format!("{context_label}\n\n{text}")
            } else {
                format!("{context_label} — {heading}\n\n{text}")
            };
            inputs.push(format!("search_document: {contextual}"));
        }
        let embeddings = embed_in_batches(&inputs)?;

        let mtime = metadata
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        let note_id = store.begin_note(&relative, &title, &hash, mtime)?;
        for (index, ((heading, text), embedding)) in
            chunks.iter().zip(embeddings.iter()).enumerate()
        {
            store.insert_chunk(
                note_id,
                heading,
                index as i64,
                text,
                &search_text(text),
                embedding,
            )?;
            stats.chunks += 1;
        }
        stats.files += 1;
    }

    // Drop notes that disappeared or are now ignored, so exclusions take effect.
    for (id, path) in store.note_paths()? {
        if !current_files.contains(&path) {
            store.delete_note(id)?;
            stats.removed += 1;
        }
    }

    Ok(stats)
}

fn embed_in_batches(inputs: &[String]) -> Result<Vec<Vec<f32>>> {
    let mut out = Vec::with_capacity(inputs.len());
    for batch in inputs.chunks(EMBED_BATCH) {
        out.extend(ollama::embed_batch(EMBED_MODEL, batch)?);
    }
    Ok(out)
}

fn is_ignored_dir(entry: &ignore::DirEntry) -> bool {
    let is_dir = entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false);
    if !is_dir {
        return false; // files are filtered elsewhere
    }
    let name = entry.file_name().to_string_lossy();
    is_ignored_name(&name)
}

fn is_ignored_name(name: &str) -> bool {
    matches!(
        name,
        ".muffinindex"
            | ".muffindata"
            | ".ragamuffin"
            | ".git"
            | ".obsidian"
            | "node_modules"
            | "target"
            | "dist"
            | "build"
            | "coverage"
            | "vendor"
            | "__pycache__"
            | "out"
            | "Pods"
    )
}

fn is_lockfile(path: &Path) -> bool {
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    matches!(
        name.as_str(),
        "cargo.lock" | "yarn.lock" | "pnpm-lock.yaml" | "package-lock.json" | "composer.lock"
    ) || name.ends_with(".min.js")
        || name.ends_with(".min.css")
}

/// Removes a leading YAML frontmatter block.
pub fn strip_frontmatter(raw: &str) -> String {
    let text = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    if let Some(rest) = text.strip_prefix("---") {
        if let Some(end) = rest.find("\n---") {
            let after = &rest[end + 4..];
            return after.trim_start_matches(['\r', '\n']).to_string();
        }
    }
    text.to_string()
}

/// Splits a note into (heading, text) chunks of roughly TARGET_CHARS.
pub fn chunk_sections(body: &str) -> Vec<(String, String)> {
    let mut sections: Vec<(String, Vec<String>)> = vec![(String::new(), Vec::new())];

    for line in body.lines() {
        let trimmed = line.trim_start();
        if let Some(rest) = trimmed.strip_prefix('#') {
            let level = 1 + rest.chars().take_while(|c| *c == '#').count();
            let heading = rest.trim_start_matches('#').trim().to_string();
            if !heading.is_empty() && level <= 3 {
                sections.push((heading, Vec::new()));
                continue;
            }
        }
        sections
            .last_mut()
            .expect("sections is never empty")
            .1
            .push(line.to_string());
    }

    let mut out = Vec::new();
    for (heading, lines) in sections {
        let text = lines.join("\n");
        let mut current = String::new();
        for paragraph in text.split("\n\n") {
            let paragraph = paragraph.trim();
            if paragraph.is_empty() {
                continue;
            }
            if paragraph.chars().count() > MAX_CHARS {
                if !current.trim().is_empty() {
                    out.push((heading.clone(), current.trim().to_string()));
                    current.clear();
                }
                for piece in split_long(paragraph, TARGET_CHARS, 200) {
                    out.push((heading.clone(), piece));
                }
                continue;
            }
            if current.chars().count() + paragraph.chars().count() > TARGET_CHARS
                && !current.is_empty()
            {
                out.push((heading.clone(), current.trim().to_string()));
                current.clear();
            }
            current.push_str(paragraph);
            current.push_str("\n\n");
            if current.chars().count() > MAX_CHARS {
                out.push((heading.clone(), current.trim().to_string()));
                current.clear();
            }
        }
        if !current.trim().is_empty() {
            out.push((heading, current.trim().to_string()));
        }
    }

    out.retain(|(_, text)| !text.is_empty());
    out
}

/// Splits an overlong block into overlapping windows without breaking characters.
fn split_long(text: &str, size: usize, overlap: usize) -> Vec<String> {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let end = (start + size).min(chars.len());
        let piece = chars[start..end].iter().collect::<String>();
        let piece = piece.trim().to_string();
        if !piece.is_empty() {
            out.push(piece);
        }
        if end == chars.len() {
            break;
        }
        let next = end.saturating_sub(overlap);
        if next == start {
            break;
        }
        start = next;
    }
    out
}

/// Splits a source file into chunks, starting a new chunk at each recognizable symbol.
pub fn chunk_code(content: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut current = String::new();
    let mut symbol = String::new();
    let mut start_line = 1usize;

    for (index, line) in content.lines().enumerate() {
        let line_number = index + 1;
        if let Some(found) = symbol_for_line(line) {
            if !current.trim().is_empty() {
                out.push((location(&symbol, start_line), current.trim_end().to_string()));
                current.clear();
            }
            symbol = found;
            start_line = line_number;
        }
        if current.is_empty() {
            start_line = line_number;
        }
        if line.chars().count() > MAX_CHARS {
            if !current.trim().is_empty() {
                out.push((location(&symbol, start_line), current.trim_end().to_string()));
                current.clear();
            }
            for piece in split_long(line, TARGET_CHARS, 200) {
                out.push((location(&symbol, line_number), piece));
            }
            start_line = line_number + 1;
            continue;
        }
        if !current.is_empty() && current.chars().count() + line.chars().count() + 1 > MAX_CHARS {
            out.push((location(&symbol, start_line), current.trim_end().to_string()));
            current.clear();
            start_line = line_number;
        }
        current.push_str(line);
        current.push('\n');
        if current.chars().count() >= MAX_CHARS
            || (line.trim().is_empty() && current.chars().count() >= TARGET_CHARS)
        {
            out.push((location(&symbol, start_line), current.trim_end().to_string()));
            current.clear();
        }
    }
    if !current.trim().is_empty() {
        out.push((location(&symbol, start_line), current.trim_end().to_string()));
    }

    out.retain(|(_, text)| !text.trim().is_empty());
    out
}

fn location(symbol: &str, line: usize) -> String {
    if symbol.is_empty() {
        format!("line {line}")
    } else {
        format!("{symbol} · line {line}")
    }
}

fn symbol_for_line(line: &str) -> Option<String> {
    let trimmed = line.trim_start();
    if trimmed.is_empty()
        || trimmed.starts_with("//")
        || trimmed.starts_with("/*")
        || trimmed.starts_with('*')
        || trimmed.starts_with("<!--")
    {
        return None;
    }

    // Astro frontmatter fence at the top of the file.
    if trimmed == "---" {
        return Some("frontmatter".to_string());
    }

    for marker in ["<script", "<style"] {
        if trimmed.starts_with(marker) {
            return Some(marker.trim_start_matches('<').to_string());
        }
    }

    // Arrow-function assignments: `const load = async (id) => {`.
    for prefix in ["export const ", "const ", "let ", "var "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
                .collect();
            if !name.is_empty() && trimmed.contains("=>") {
                return Some(format!("fn {name}"));
            }
        }
    }

    // Class methods and constructors: `handleClick() {`, `async save(): Promise<void> {`.
    const CONTROL: &[&str] = &[
        "if", "for", "while", "switch", "catch", "function", "else", "try", "return", "const",
        "let", "var", "new", "do", "with",
    ];
    if trimmed.ends_with('{') && !trimmed.starts_with("return ") && !trimmed.contains('=') {
        let mut rest = trimmed;
        for qualifier in [
            "async ",
            "static ",
            "public ",
            "private ",
            "protected ",
            "get ",
            "set ",
        ] {
            if let Some(stripped) = rest.strip_prefix(qualifier) {
                rest = stripped;
            }
        }
        let name: String = rest
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
            .collect();
        if !name.is_empty() && !CONTROL.contains(&name.as_str()) {
            let after = &rest[name.len()..];
            let after = after
                .strip_prefix('<')
                .and_then(|generic| generic.find('>').map(|end| &generic[end + 1..]))
                .unwrap_or(after);
            if after.starts_with('(') {
                return Some(format!("fn {name}"));
            }
        }
    }

    const KEYWORDS: &[&str] = &[
        "export default async function",
        "export default function",
        "export async function",
        "export function",
        "async function",
        "function",
        "export default class",
        "export class",
        "class",
        "export interface",
        "interface",
        "export type",
        "type",
        "export const",
        "pub async fn",
        "pub fn",
        "async fn",
        "fn",
        "pub struct",
        "struct",
        "pub enum",
        "enum",
        "impl",
        "trait",
        "async def",
        "def",
    ];

    for keyword in KEYWORDS {
        if let Some(rest) = trimmed.strip_prefix(keyword) {
            let starts_token = rest
                .chars()
                .next()
                .map(|c| c.is_whitespace())
                .unwrap_or(false);
            if !starts_token {
                continue;
            }
            let name: String = rest
                .trim_start()
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '$')
                .collect();
            if !name.is_empty() {
                return Some(format!("{keyword} {name}"));
            }
        }
    }
    None
}

/// Text fed to FTS: the original text plus identifiers split into words, so
/// `getUserById` matches queries for `user` while still matching the full name.
pub fn search_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    for token in text.split_whitespace() {
        out.push_str(token);
        out.push(' ');
        let split = split_identifier(token);
        if split != token {
            out.push_str(&split);
            out.push(' ');
        }
    }
    out
}

fn split_identifier(token: &str) -> String {
    let mut out = String::with_capacity(token.len() + 8);
    let mut previous_is_lower = false;
    for character in token.chars() {
        if matches!(character, '_' | '-' | '.' | '/' | ':' | '\\') {
            out.push(' ');
            previous_is_lower = false;
            continue;
        }
        if character.is_uppercase() && previous_is_lower {
            out.push(' ');
        }
        out.push(character);
        previous_is_lower = character.is_lowercase() || character.is_numeric();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_frontmatter() {
        let raw = "---\ntitle: x\nstatus: draft\n---\n\nbody text";
        assert_eq!(strip_frontmatter(raw), "body text");
    }

    #[test]
    fn chunks_by_heading() {
        let body = "intro line\n\n# One\nfirst section\n\n# Two\nsecond section";
        let chunks = chunk_sections(body);
        assert_eq!(chunks.len(), 3);
        assert_eq!(chunks[1].0, "One");
        assert!(chunks[2].1.contains("second section"));
    }

    #[test]
    fn splits_overlong_paragraphs() {
        let body = "word ".repeat(1200); // ~6 KB with no paragraph breaks
        let chunks = chunk_sections(&body);
        assert!(chunks.len() > 2, "expected several chunks");
        assert!(
            chunks.iter().all(|(_, text)| text.chars().count() <= MAX_CHARS),
            "every chunk must respect MAX_CHARS"
        );
    }

    #[test]
    fn ignores_vault_internal_directories() {
        assert!(is_ignored_name(".muffinindex"));
        assert!(is_ignored_name(".muffindata"));
        assert!(is_ignored_name(".ragamuffin"));
        assert!(is_ignored_name(".git"));
        assert!(is_ignored_name(".obsidian"));
        assert!(is_ignored_name("node_modules"));
        assert!(!is_ignored_name("notes"));
    }

    #[test]
    fn splits_identifiers_for_search() {
        assert!(search_text("getUserById").contains("get User By Id"));
        assert!(search_text("max_retry_count").contains("max retry count"));
        assert_eq!(
            search_text("plain words").trim(),
            "plain words",
            "prose should not be duplicated"
        );
    }

    #[test]
    fn chunks_code_by_symbol() {
        let code = "fn main() {\n    let x = 1;\n}\n\nstruct Foo {\n    a: i32,\n}\n";
        let chunks = chunk_code(code);
        assert!(chunks.iter().any(|(heading, _)| heading.starts_with("fn main")));
        assert!(chunks.iter().any(|(heading, _)| heading.starts_with("struct Foo")));
    }

    #[test]
    fn recognizes_symbols_but_not_words() {
        assert_eq!(
            symbol_for_line("export function loadUser() {}").as_deref(),
            Some("export function loadUser")
        );
        assert_eq!(
            symbol_for_line("    def handle(self):").as_deref(),
            Some("def handle")
        );
        assert!(symbol_for_line("functionality is fine").is_none());
        assert!(symbol_for_line("// fn commented()").is_none());
    }

    #[test]
    fn recognizes_methods_arrows_and_frontmatter() {
        assert_eq!(
            symbol_for_line("    handleClick() {").as_deref(),
            Some("fn handleClick")
        );
        assert_eq!(
            symbol_for_line("constructor() {").as_deref(),
            Some("fn constructor")
        );
        assert_eq!(
            symbol_for_line("const loadUser = async (id) => {").as_deref(),
            Some("fn loadUser")
        );
        assert_eq!(symbol_for_line("---").as_deref(), Some("frontmatter"));
        assert!(symbol_for_line("if (ready) {").is_none());
        assert!(symbol_for_line("doSomething(argument);").is_none());
    }

    #[test]
    fn splits_overlong_code_lines() {
        let long_line = format!("const blob = \"{}\";", "A".repeat(5000));
        let chunks = chunk_code(&long_line);
        assert!(chunks.len() > 1, "long lines must be split");
        assert!(
            chunks.iter().all(|(_, text)| text.chars().count() <= MAX_CHARS),
            "every chunk must respect MAX_CHARS"
        );
    }
}
