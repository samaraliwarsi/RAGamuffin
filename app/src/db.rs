//! SQLite storage: notes, chunks, embeddings, and an FTS5 index for BM25.

use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use std::path::Path;

const CORE_SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS notes (
    id      INTEGER PRIMARY KEY,
    path    TEXT UNIQUE NOT NULL,
    title   TEXT NOT NULL,
    hash    TEXT NOT NULL,
    mtime   INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS chunks (
    id        INTEGER PRIMARY KEY,
    note_id   INTEGER NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    heading   TEXT NOT NULL,
    ord       INTEGER NOT NULL,
    text      TEXT NOT NULL,
    search_text TEXT NOT NULL DEFAULT '',
    embedding BLOB NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_chunks_note ON chunks(note_id);

CREATE TABLE IF NOT EXISTS messages (
    id         INTEGER PRIMARY KEY,
    role       TEXT NOT NULL,
    content    TEXT NOT NULL,
    sources    TEXT NOT NULL DEFAULT '',
    created_at TEXT NOT NULL DEFAULT (datetime('now'))
);
"#;

const FTS_SCHEMA: &str = r#"
CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
    search_text,
    heading,
    content='chunks',
    content_rowid='id'
);

CREATE TRIGGER IF NOT EXISTS chunks_ai AFTER INSERT ON chunks BEGIN
    INSERT INTO chunks_fts(rowid, search_text, heading)
        VALUES (new.id, new.search_text, new.heading);
END;

CREATE TRIGGER IF NOT EXISTS chunks_ad AFTER DELETE ON chunks BEGIN
    INSERT INTO chunks_fts(chunks_fts, rowid, search_text, heading)
        VALUES ('delete', old.id, old.search_text, old.heading);
END;

CREATE TRIGGER IF NOT EXISTS chunks_au AFTER UPDATE ON chunks BEGIN
    INSERT INTO chunks_fts(chunks_fts, rowid, search_text, heading)
        VALUES ('delete', old.id, old.search_text, old.heading);
    INSERT INTO chunks_fts(rowid, search_text, heading)
        VALUES (new.id, new.search_text, new.heading);
END;
"#;

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let name: String = row.get(1)?;
        if name == column {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Debug, Clone)]
pub struct Hit {
    #[allow(dead_code)]
    pub id: i64,
    pub text: String,
    pub heading: String,
    pub source: String,
}

pub struct Store {
    pub conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("creating data directory {}", dir.display()))?;
        }
        let conn = Connection::open(path)
            .with_context(|| format!("opening database {}", path.display()))?;
        let store = Self { conn };
        store.conn.execute_batch("PRAGMA journal_mode=WAL;")?;
        store.conn.execute_batch("PRAGMA foreign_keys=ON;")?;
        store.conn.execute_batch(CORE_SCHEMA)?;

        // Schema version 2: the FTS index uses a search-normalized text column
        // (identifiers split into words). Older databases are upgraded in place.
        let version: i64 = store
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version < 2 {
            if !column_exists(&store.conn, "chunks", "search_text")? {
                store.conn.execute_batch(
                    "ALTER TABLE chunks ADD COLUMN search_text TEXT NOT NULL DEFAULT '';
                     UPDATE chunks SET search_text = text WHERE search_text = '';",
                )?;
            }
            store.conn.execute_batch(
                "DROP TRIGGER IF EXISTS chunks_ai;
                 DROP TRIGGER IF EXISTS chunks_ad;
                 DROP TRIGGER IF EXISTS chunks_au;
                 DROP TABLE IF EXISTS chunks_fts;",
            )?;
            store.conn.execute_batch(FTS_SCHEMA)?;
            store.conn.execute_batch(
                "INSERT INTO chunks_fts(chunks_fts) VALUES('rebuild');
                 PRAGMA user_version = 2;",
            )?;
        } else {
            store.conn.execute_batch(FTS_SCHEMA)?;
        }
        Ok(store)
    }

    pub fn in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.conn.execute_batch(CORE_SCHEMA)?;
        store.conn.execute_batch(FTS_SCHEMA)?;
        store.conn.execute_batch("PRAGMA user_version = 2;")?;
        Ok(store)
    }

    pub fn stats(&self) -> Result<(i64, i64)> {
        let notes: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM notes", [], |r| r.get(0))?;
        let chunks: i64 = self
            .conn
            .query_row("SELECT COUNT(*) FROM chunks", [], |r| r.get(0))?;
        Ok((notes, chunks))
    }

    pub fn note_hash(&self, path: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row("SELECT hash FROM notes WHERE path = ?1", params![path], |r| {
                r.get(0)
            })
            .optional()?)
    }

    /// Replaces an existing note (and its chunks) or inserts a new one.
    pub fn begin_note(&mut self, path: &str, title: &str, hash: &str, mtime: i64) -> Result<i64> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM chunks WHERE note_id IN (SELECT id FROM notes WHERE path = ?1)",
            params![path],
        )?;
        tx.execute(
            "INSERT INTO notes(path, title, hash, mtime) VALUES(?1, ?2, ?3, ?4)
             ON CONFLICT(path) DO UPDATE SET title = excluded.title, hash = excluded.hash,
                 mtime = excluded.mtime",
            params![path, title, hash, mtime],
        )?;
        let id: i64 = tx.query_row("SELECT id FROM notes WHERE path = ?1", params![path], |r| {
            r.get(0)
        })?;
        tx.commit()?;
        Ok(id)
    }

    pub fn insert_chunk(
        &mut self,
        note_id: i64,
        heading: &str,
        ord: i64,
        text: &str,
        search_text: &str,
        embedding: &[f32],
    ) -> Result<()> {
        let bytes: Vec<u8> = embedding.iter().flat_map(|f| f.to_le_bytes()).collect();
        self.conn.execute(
            "INSERT INTO chunks(note_id, heading, ord, text, search_text, embedding)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)",
            params![note_id, heading, ord, text, search_text, bytes],
        )?;
        Ok(())
    }

    /// BM25 ranked ids, best first.
    pub fn search_fts(&self, query: &str, limit: usize) -> Result<Vec<i64>> {
        let matcher = fts_query(query);
        if matcher.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            "SELECT rowid FROM chunks_fts WHERE chunks_fts MATCH ?1
             ORDER BY bm25(chunks_fts) LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![matcher, limit as i64], |r| r.get::<_, i64>(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Brute-force cosine similarity over every chunk. Fine at a few thousand rows.
    pub fn search_vec(&self, query: &[f32], limit: usize) -> Result<Vec<(i64, f32)>> {
        let mut stmt = self.conn.prepare("SELECT id, embedding FROM chunks")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Vec<u8>>(1)?)))?;
        let mut scored: Vec<(i64, f32)> = Vec::new();
        for row in rows {
            let (id, bytes) = row?;
            let vec: Vec<f32> = bytes
                .chunks_exact(4)
                .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            if vec.len() != query.len() {
                continue;
            }
            let dot: f32 = vec.iter().zip(query).map(|(a, b)| a * b).sum();
            scored.push((id, dot));
        }
        scored.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal));
        scored.truncate(limit);
        Ok(scored)
    }

    pub fn hits(&self, ids: &[i64]) -> Result<Vec<Hit>> {
        let mut out = Vec::new();
        for id in ids {
            let hit = self
                .conn
                .query_row(
                    "SELECT c.id, c.text, c.heading, n.path
                     FROM chunks c JOIN notes n ON n.id = c.note_id WHERE c.id = ?1",
                    params![id],
                    |r| {
                        Ok(Hit {
                            id: r.get(0)?,
                            text: r.get(1)?,
                            heading: r.get(2)?,
                            source: r.get(3)?,
                        })
                    },
                )
                .optional()?;
            if let Some(hit) = hit {
                out.push(hit);
            }
        }
        Ok(out)
    }

    pub fn sources(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare("SELECT path FROM notes ORDER BY path")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn note_paths(&self) -> Result<Vec<(i64, String)>> {
        let mut stmt = self.conn.prepare("SELECT id, path FROM notes")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    /// Removes a note and, through the foreign key cascade, its chunks.
    pub fn delete_note(&mut self, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM notes WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Removes the searchable note index while keeping chat history.
    pub fn clear_index(&mut self) -> Result<()> {
        self.conn.execute_batch(
            "DELETE FROM notes;
             DELETE FROM chunks;
             INSERT INTO chunks_fts(chunks_fts) VALUES('rebuild');",
        )?;
        let _ = self.conn.execute_batch("VACUUM;");
        Ok(())
    }

    pub fn has_messages(&self) -> Result<bool> {
        let count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM messages", [], |row| row.get(0))?;
        Ok(count > 0)
    }

    pub fn load_messages(&self) -> Result<Vec<(String, String, String)>> {
        let mut stmt = self
            .conn
            .prepare("SELECT role, content, sources FROM messages ORDER BY id")?;
        let rows = stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        Ok(rows.filter_map(|r| r.ok()).collect())
    }

    pub fn replace_messages(&mut self, messages: &[(String, String, String)]) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM messages", [])?;
        for (role, content, sources) in messages {
            if content.trim().is_empty() {
                continue;
            }
            tx.execute(
                "INSERT INTO messages(role, content, sources) VALUES(?1, ?2, ?3)",
                params![role, content, sources],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Every chunk of the given notes, in reading order (used by anchors).
    pub fn hits_for_sources(&self, sources: &[String]) -> Result<Vec<Hit>> {
        let mut out = Vec::new();
        for source in sources {
            let mut stmt = self.conn.prepare(
                "SELECT c.id, c.text, c.heading, n.path
                 FROM chunks c JOIN notes n ON n.id = c.note_id
                 WHERE n.path = ?1 ORDER BY c.ord",
            )?;
            let rows = stmt.query_map(params![source], |r| {
                Ok(Hit {
                    id: r.get(0)?,
                    text: r.get(1)?,
                    heading: r.get(2)?,
                    source: r.get(3)?,
                })
            })?;
            for row in rows {
                out.push(row?);
            }
        }
        Ok(out)
    }
}

/// Turns a natural-language query into a safe FTS5 MATCH expression.
pub fn fts_query(query: &str) -> String {
    let tokens: Vec<String> = query
        .split_whitespace()
        .map(|t| {
            t.trim_matches(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
                .to_string()
        })
        .filter(|t| !t.is_empty())
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .collect();
    tokens.join(" OR ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_round_trip_and_skip_empty() {
        let mut store = Store::in_memory().unwrap();
        store
            .replace_messages(&[
                ("user".into(), "How does search work?".into(), String::new()),
                ("assistant".into(), "It uses FTS5.".into(), "docs/search.md".into()),
                ("assistant".into(), "   ".into(), String::new()),
            ])
            .unwrap();
        let rows = store.load_messages().unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "user");
        assert_eq!(rows[1].2, "docs/search.md");

        store.replace_messages(&[]).unwrap();
        assert!(store.load_messages().unwrap().is_empty());
    }

    #[test]
    fn fts_query_is_quoted() {
        assert_eq!(
            fts_query("how does search work?"),
            "\"how\" OR \"does\" OR \"search\" OR \"work\""
        );
        assert_eq!(fts_query("   "), "");
    }

    #[test]
    fn deleting_a_note_removes_its_chunks() {
        let mut store = Store::in_memory().unwrap();
        store
            .conn
            .execute("PRAGMA foreign_keys=ON", [])
            .unwrap();
        store
            .conn
            .execute(
                "INSERT INTO notes(path, title, hash, mtime) VALUES('a.md', 'A', 'h', 0)",
                [],
            )
            .unwrap();
        store
            .insert_chunk(1, "", 0, "Example note text", "Example note text", &[0.0])
            .unwrap();
        store.delete_note(1).unwrap();
        assert_eq!(store.stats().unwrap(), (0, 0));
    }

    #[test]
    fn clearing_index_keeps_chat_history() {
        let mut store = Store::in_memory().unwrap();
        store
            .conn
            .execute(
                "INSERT INTO notes(path, title, hash, mtime) VALUES('a.md', 'A', 'h', 0)",
                [],
            )
            .unwrap();
        store
            .insert_chunk(1, "", 0, "Example note text", "Example note text", &[0.0])
            .unwrap();
        store
            .replace_messages(&[("user".into(), "Keep me".into(), String::new())])
            .unwrap();

        store.clear_index().unwrap();

        assert_eq!(store.stats().unwrap(), (0, 0));
        assert!(store.has_messages().unwrap());
        assert_eq!(store.load_messages().unwrap().len(), 1);
    }
}
