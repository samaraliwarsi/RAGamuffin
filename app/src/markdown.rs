//! Minimal, dependency-free Markdown block splitter for the chat renderer.
//!
//! Slint's `StyledText` handles inline formatting (bold, italics, lists, tables)
//! but rejects headings, fenced code blocks, block quotes and horizontal rules.
//! So we peel those out into their own blocks and hand the rest to StyledText.

#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// heading | para | code | quote | hr | table
    pub kind: &'static str,
    pub level: i32,
    pub lang: String,
    pub text: String,
    /// Populated for `table` blocks: header row first.
    pub rows: Vec<Vec<String>>,
}

impl Block {
    fn new(kind: &'static str, level: i32, lang: String, text: String) -> Self {
        Self {
            kind,
            level,
            lang,
            text,
            rows: Vec::new(),
        }
    }
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.contains('-')
        && trimmed
            .chars()
            .all(|c| matches!(c, '|' | '-' | ':' | ' ' | '\t'))
}

fn split_row(line: &str) -> Vec<String> {
    let trimmed = line.trim().trim_start_matches('|').trim_end_matches('|');
    trimmed.split('|').map(|cell| cell.trim().to_string()).collect()
}

fn flush(para: &mut Vec<String>, blocks: &mut Vec<Block>) {
    if para.is_empty() {
        return;
    }
    let joined = para.join("\n").trim().to_string();
    para.clear();
    if !joined.is_empty() {
        blocks.push(Block::new("para", 0, String::new(), joined));
    }
}

pub fn split(text: &str) -> Vec<Block> {
    let lines: Vec<&str> = text.lines().collect();
    let mut blocks: Vec<Block> = Vec::new();
    let mut para: Vec<String> = Vec::new();
    let mut i = 0usize;

    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();

        // Pipe table: header row followed by a |---|---| separator.
        if line.contains('|') && i + 1 < lines.len() && is_table_separator(lines[i + 1]) {
            flush(&mut para, &mut blocks);
            let mut rows = vec![split_row(line)];
            i += 2; // header + separator
            while i < lines.len() && !lines[i].trim().is_empty() && lines[i].contains('|') {
                rows.push(split_row(lines[i]));
                i += 1;
            }
            let mut block = Block::new("table", 0, String::new(), String::new());
            block.rows = rows;
            blocks.push(block);
            continue;
        }

        // Fenced code block.
        if trimmed.starts_with("```") {
            flush(&mut para, &mut blocks);
            let lang = trimmed.trim_start_matches('`').trim().to_string();
            let mut code: Vec<&str> = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim_start().starts_with("```") {
                code.push(lines[i]);
                i += 1;
            }
            i += 1; // closing fence
            blocks.push(Block::new("code", 0, lang, code.join("\n")));
            continue;
        }

        // ATX heading.
        if let Some(rest) = trimmed.strip_prefix('#') {
            let level = 1 + rest.chars().take_while(|c| *c == '#').count();
            let body = rest.trim_start_matches('#').trim().to_string();
            if !body.is_empty() {
                flush(&mut para, &mut blocks);
                blocks.push(Block::new("heading", level as i32, String::new(), body));
                i += 1;
                continue;
            }
        }

        // Block quote.
        if trimmed.starts_with('>') {
            flush(&mut para, &mut blocks);
            let mut quote: Vec<String> = Vec::new();
            while i < lines.len() && lines[i].trim_start().starts_with('>') {
                quote.push(
                    lines[i]
                        .trim_start()
                        .trim_start_matches('>')
                        .trim()
                        .to_string(),
                );
                i += 1;
            }
            blocks.push(Block::new("quote", 0, String::new(), quote.join("\n")));
            continue;
        }

        // Horizontal rule.
        let bare = trimmed.trim_end();
        if bare == "---" || bare == "***" || bare == "___" {
            flush(&mut para, &mut blocks);
            blocks.push(Block::new("hr", 0, String::new(), String::new()));
            i += 1;
            continue;
        }

        if trimmed.trim().is_empty() {
            flush(&mut para, &mut blocks);
        } else {
            para.push(line.to_string());
        }
        i += 1;
    }

    flush(&mut para, &mut blocks);
    blocks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_headings_code_quotes() {
        let text = "# Title\n\nbody **bold**\n\n```py\nprint(1)\n```\n\n> quote\n\n---\n";
        let blocks = split(text);
        let kinds: Vec<&str> = blocks.iter().map(|b| b.kind).collect();
        assert_eq!(kinds, vec!["heading", "para", "code", "quote", "hr"]);
        assert_eq!(blocks[0].level, 1);
        assert_eq!(blocks[2].lang, "py");
        assert_eq!(blocks[2].text, "print(1)");
    }

    #[test]
    fn keeps_lists_inside_paragraphs() {
        let blocks = split("- one\n- two\n");
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].kind, "para");
    }

    #[test]
    fn parses_tables() {
        let text = "| level | purpose |\n| --- | --- |\n| first | self-control |\n| second | shared memory |\n";
        let blocks = split(text);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].kind, "table");
        assert_eq!(blocks[0].rows.len(), 3);
        assert_eq!(blocks[0].rows[0], vec!["level", "purpose"]);
        assert_eq!(blocks[0].rows[2][1], "shared memory");
    }
}
