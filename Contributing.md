# Contributing

Thanks for wanting to improve RAGamuffin!

## Setup

Rust stable with the MSVC toolchain, Ollama, and the two models used by default:

```bash
ollama pull nomic-embed-text
ollama pull gemma4:26b
```

Build and run from the app directory:

```bash
cd app
cargo build
cargo run
```

## Before opening a pull request

```bash
cd app
cargo test
```

The test suite covers chunking, symbol detection, search-text expansion, message storage and
repository checks (no empty documentation code blocks, no private data in git). It also runs in
CI on Windows.

## Conventions

Read [AGENTS.md](AGENTS.md) before changing UI or indexing code; it lists the invariants that are
easy to break:

- UI updates must happen on the UI thread; workers only send channel events.
- Slint's `StyledText` rejects headings, code fences, quotes and rules; those render as separate
  blocks.
- Changing chunking requires bumping `CHUNKER_VERSION` in `app/src/indexer.rs`.
- Changing the database schema requires a migration guarded by `PRAGMA user_version` in
  `app/src/db.rs`.
- Ignore precedence follows the `ignore` crate; keep `.ragamuffinignore` documented.

Update the docs when behaviour changes: `Readme.md`, `architecture.md`, `app/README.md`, and
`AGENTS.md`.

## Data

Never commit an index or a vault. `.ragamuffin` is self-ignoring for git, and the repository
must not contain personal notes, `config.json` or `chat_history.json`.
