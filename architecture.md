# Architecture

RAGamuffin is a native desktop RAG application: Rust + Slint front end, SQLite storage, and
Ollama for chat and embeddings.

## Layout

```text
.
├── Readme.md                  # user-facing overview and install
├── architecture.md            # this document
├── AGENTS.md                  # conventions for AI agents and contributors
├── Contributing.md
├── SECURITY.md
├── .github/workflows/ci.yml   # cargo test + release build on Windows
└── app/
    ├── Cargo.toml
    ├── build.rs               # compiles ui/main.slint
    ├── package.ps1            # release build + portable zip
    ├── installer.iss          # Inno Setup per-user installer
    ├── install.ps1            # build, install, shortcuts + icon
    ├── ui/
    │   ├── main.slint         # window, sidebar, chat, settings overlay
    │   ├── settings-panel.slint
    │   ├── icon.png           # window icon
    │   └── icon.ico           # embedded into the executables by build.rs
    ├── tests/
    │   └── repo.rs            # documentation and repository checks
    └── src/
        ├── main.rs            # GUI: callbacks, event pump, block rendering
        ├── lib.rs             # shared library for both binaries
        ├── bin/cli.rs         # ragamuffin-cli: --index/--stats/--ask/--selftest
        ├── db.rs              # SQLite schema, FTS5, embeddings, messages
        ├── indexer.rs         # ignore-aware walk, frontmatter, Markdown/code chunking
        ├── retrieve.rs        # BM25 + cosine, fused with RRF
        ├── ollama.rs          # embeddings (single + batch) and streaming chat
        ├── markdown.rs        # Markdown -> chat blocks
        ├── paths.rs           # AppData settings, per-vault index, migrations
        └── settings.rs        # settings.json model and defaults
```

## Data flow

### Sync

1. Walk the vault with the `ignore` crate. It honours `.ragamuffinignore` (custom ignore file,
   highest precedence), `.ignore`, `.gitignore`, `.git/info/exclude` and the global gitignore.
   Hidden entries, `node_modules`, `target`, `dist`, `build`, `coverage`, `vendor`, `out`,
   `Pods`, lockfiles, minified assets, binaries and files over 512 KB are skipped.
2. Filter to Markdown or the supported code extensions, read UTF-8, compute a hash that includes
   `CHUNKER_VERSION`, and skip files whose hash is unchanged.
3. Chunk:
   - Markdown: strip frontmatter, split on `#`/`##`/`###`, pack paragraphs to about 1000
     characters with a 1600 hard cap; overlong paragraphs are split with 200-char overlap.
   - Code: start chunks at symbols (keywords, methods, constructors, getters/setters, arrow
     assignments, `<script>`/`<style>`, Astro frontmatter), head them with `symbol · line N`,
     and split overlong lines.
4. Embed batches of 16 chunks through Ollama `/api/embed` with Nomic's `search_document:`
   prefix; store normalized `f32` BLOBs plus a `search_text` column that splits identifiers into
   words (`getUserById` -> `get User By Id`) for FTS.
5. Reconcile: delete notes that are gone or now ignored (cascades to chunks and FTS through
   triggers).

### Ask

1. Embed the question with the `search_query:` prefix.
2. Take the FTS5 top 30 and cosine top 30 and fuse them with Reciprocal Rank Fusion (k=60),
   keeping 6.
3. Anchored notes are added first, in reading order, and excluded from the hybrid results.
4. The answer streams from Ollama `/api/chat` on a worker thread; events travel over an mpsc
   channel and are drained by a 40 ms Slint timer on the UI thread.

## Storage

- Settings and the instance lock: `%LOCALAPPDATA%\Ragamuffin`
- One index per vault: `<vault>\.ragamuffin\index.db`; the folder writes a `.gitignore`
  containing `*` so git stays clean. Read-only vaults fall back to AppData.
- SQLite tables: `notes`, `chunks` (`text`, `search_text`, `heading`, `ord`, `embedding`),
  `chunks_fts` (FTS5 mirror with triggers), `messages` (role, content, sources, created_at).
- `PRAGMA user_version = 2` marks the search-text FTS schema; older databases are migrated in
  place with an FTS rebuild.
- Embeddings are brute-forced at query time, which is milliseconds at a few thousand chunks.

## UI composition

- `main.slint` owns the window: sidebar (settings, clear chat, vaults, anchors), header (status,
  model picker, sync), chat scroll area, and the input row.
- `MessageView` renders a list of blocks. Paragraphs go through `StyledText` for inline
  formatting; headings, code fences, quotes, rules and tables are dedicated elements.
- `SettingsPanel` is an overlay bound two-way to the window properties; Rust persists it on
  Save.
- `CommandPalette` is a Rust-backed action list: `palette_commands()` builds the rows (with
  enabled state and vault entries), the query filters them in Rust, and `palette-run` dispatches
  by command id. Shortcuts live on the root `FocusScope` as `KeyBinding`s plus a key handler for
  `Ctrl+,` and `Esc`.
- `ClearConfirm` is the destructive-action sheet; both the sidebar button and the palette route
  to it instead of clearing immediately.
- `theme.slint` is a `Theme` global with the color/type/spacing tokens; `ui/fonts/` holds the
  embedded Allo faces. `Theme.light` selects the light palette; components must consume tokens
  rather than raw values.
- Copy buttons use `arboard`; stop generation uses an `AtomicBool` checked by the stream loop;
  the instance lock is an exclusive file lock in AppData.

## Slint quirks and workarounds

- **StyledText rejects headings, fenced code blocks, block quotes and horizontal rules.** The
  app splits Markdown into blocks and renders those constructs with dedicated elements.
- **No per-span API in the bindings**, so headings must be their own element with a font size.
- **ComboBox resets its selection when its model is replaced after startup**
  (slint-ui/slint#11970). The model options are static in `main.slint` and set before the value.
- **ComboBox regains focus when its popup closes**, which keeps the focus ring; focus is handed
  to the input on a short timer after a selection.
- **UI updates must happen on the UI thread**; worker threads only send channel events.

## Design decisions

- **SQLite over a vector database:** at this scale (hundreds to a few thousand chunks) a
  brute-force cosine scan is instant, and SQLite brings FTS5 BM25 for free in the same file.
- **Heuristics over tree-sitter:** no maintained Astro grammar exists and the Svelte grammar is
  from 2022, so line-level symbol detection covers the user's stack without extra C parsers.
- **Per-vault index files:** vault switching can never mix corpora, and cloning a repository
  never carries a stale index.
- **No Python runtime:** the shipped app is a single native binary with no interpreter.

## Tests and CI

`cargo test` runs unit tests (chunking, symbols, search text, messages, deletion) and integration
checks (`app/tests/repo.rs`): documentation must not contain empty code blocks and no private
data may be tracked by git. GitHub Actions runs the same on Windows and builds the release
binary.
