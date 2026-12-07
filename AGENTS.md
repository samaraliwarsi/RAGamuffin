# Agent guide

RAGamuffin is a native Windows desktop RAG application: Rust + Slint, SQLite (FTS5), Ollama.
The earlier Python prototype has been removed. This file lists the conventions that are easy to
break when changing the code.

Read in this order: [architecture.md](architecture.md), [app/README.md](app/README.md), then this
file.

## Commands

```bash
cd app
cargo build
cargo test
cargo build --release
cargo run
```

```powershell
cd app
.\package.ps1   # portable zip in ..\dist
.\install.ps1   # build, copy to D:\Apps (or %LOCALAPPDATA%\Programs), shortcuts + icon
```

```bash
cd app
./package-mac.sh   # macOS .app, zip and dmg in ../dist (run on macOS)
./install-mac.sh   # build, copy to ~/Applications, open
```

CLI, for indexing and headless queries:

```bash
target\release\ragamuffin-cli.exe --selftest
target\release\ragamuffin-cli.exe --index
target\release\ragamuffin-cli.exe --stats
target\release\ragamuffin-cli.exe --ask "question"
```

Useful environment variables: `RAGAMUFFIN_VAULT` (override vault), `RAGAMUFFIN_DATA_DIR`
(override AppData for tests), `RAGAMUFFIN_DEMO`, `RAGAMUFFIN_SETTINGS`, `RAGAMUFFIN_TRACE`
(startup trace file).

## Repository map

- `app/` - the product. `src/main.rs` is the GUI, `src/bin/cli.rs` the CLI, `src/lib.rs` the
  shared library. `src/db.rs` (schema), `src/indexer.rs` (walk + chunking), `src/retrieve.rs`
  (hybrid search), `src/ollama.rs` (HTTP), `src/markdown.rs` (chat blocks), `src/paths.rs`
  (state locations, migrations), `src/settings.rs`.
- `app/ui/` - Slint markup. `main-window` equivalent is `main.slint`; settings overlay is
  `settings-panel.slint`. `ui/icon.icns` and `macos/Info.plist` are the macOS bundle icon and
  metadata.
- `app/tests/repo.rs` - repository checks wired into `cargo test`.
- `.github/workflows/release.yml` - on GitHub Release published: tests, then Windows setup/zip
  and Apple Silicon macOS zip/DMG, attached to the release.

## Invariants

1. **UI thread only for UI updates.** Worker threads send `Ev` values over an mpsc channel; the
   40 ms `slint::Timer` in `gui()` applies them. Never touch `AppWindow` from a spawned thread.
2. **Slint `StyledText` rejects headings, fenced code blocks, block quotes and horizontal
   rules.** `markdown.rs` splits those, plus subheads (`**…**` on its own line) and lists, into
   blocks; `BlockView` renders each kind with a dedicated element. Paragraphs and list items keep
   `StyledText` for inline formatting; headings strip surrounding bold markers.
3. **ComboBox quirks.** Replacing its model after startup resets the selection
   (slint-ui/slint#11970), so `model-options` is static in `main.slint` and set before the value.
   The widget also regains focus when its popup closes, which is why focus moves to the input on
   a short timer.
4. **Bump `CHUNKER_VERSION` in `indexer.rs` whenever chunking changes** (chunk sizes, symbols,
   extensions). It is part of the content hash and forces re-indexing; without it, files are
   skipped as unchanged.
5. **Schema changes need a migration.** `db.rs` uses `PRAGMA user_version`; version 2 is the
   search-text FTS schema. Migrate in place, rebuild FTS with
   `INSERT INTO chunks_fts(chunks_fts) VALUES('rebuild')`, and bump the version.
6. **Ignore rules use the `ignore` crate.** `.muffinignore` (custom, highest precedence) >
   `.ignore` > `.gitignore` > `.git/info/exclude` > global. Reconciliation in `sync()` deletes
   notes that are gone or newly ignored; keep it working.
7. **One index per vault.** `<vault>\.muffinindex\index.db`; chat lives separately in
    `<vault>\.muffindata\messages.json`. First sync creates both folders with self-ignoring
    `.gitignore` files, seeds `<vault>\.muffinignore` with both folder paths (never overwriting an
    existing file), and the walker skips both explicitly. Never commit generated data, never write
    into a vault except those folders and the ignore file, and never delete user notes.
8. **Single instance.** `acquire_instance_lock()` holds a file lock in AppData; a second process
   focuses the existing window and exits. Keep the lock alive for the process lifetime, and keep
   the window title in `main.slint` matching `focus_running_window()`.
9. **CLI is a separate binary** because the release GUI uses the `windows` subsystem and has no
   console. Don't put `println!`-based flows in the GUI binary.
10. **Preferences are per vault, keep-alive is global.** Model, `num_ctx`, mode and system prompt
    live in `settings.json` under `vaults` (flat fields mirror the active vault; `defaults` seeds
    new vaults). `keep_alive` is a top-level global field. Switch through `Settings::switch_to` /
    `store_active_prefs` so nothing leaks between vaults.
11. **Command palette actions come from one table.** Add entries in `palette_commands()`
    (`src/main.rs`) and dispatch them in the `palette-run` handler; the keyboard shortcuts in
    `ui/main.slint` call the same actions. Destructive actions must go through `ClearConfirm`,
    never fire directly.
12. **Style only through `Theme`.** `ui/theme.slint` holds colors, type scale, spacing, control
    sizes and radii. No raw hex values or ad-hoc `font-size`/`padding` numbers in components. The
    Allo font files are imported in `main.slint` and embedded at compile time; changing typeface
    is a file replacement plus the import/`default-font-family` name. Use the custom controls in
    `ui/controls.slint` (`AppButton`, `AppInput`, `AppTextArea`, `AppComboBox`, `AppScrollView`)
    instead of `std-widgets` ones.
    Buttons use `variant`: `secondary` (default), `primary`, `danger`, `quiet`, `quiet-danger`;
    disabled state is neutral surface + faint text, not reduced opacity.
    Icons are Lucide SVGs in `ui/icons/` (ISC), tinted with `colorize` from `Theme`; add new
    icons there rather than glyphs.
13. **Appearance is global.** `settings.theme` (`dark`/`light`/`system`) drives `Theme.light`;
    the switch lives in Global settings → Appearance and applies immediately. `system` reads the
    Windows `AppsUseLightTheme` value and re-checks every two seconds. Never branch on the theme
    in components — they must read tokens only. The native title bar is themed separately with
    the DWM dark-mode attribute.
14. **Survey is explicit and separate from generation mode.** `/survey <question>` extracts
    headings and a relevant excerpt from every indexed note, then answers from one compact map.
    It does not make a model call per file. Strict/Creative controls generation only; normal chat
    stays on fast top-k retrieval. The composer exposes per-message
    Quick/Deep/Survey depth; Survey resets to Quick after sending. Answers carry a compact
    coverage summary. Deep expands into several local queries and runs a bounded
    search/read/outline/grep planner before answering. Answers cite `[source: path]`; coverage
    reports verified/total citations. A per-message Think toggle enables and streams model
    reasoning; it is off by default.

## Common tasks

- **Add a language:** extend `CODE_EXTENSIONS` and `symbol_for_line` in `indexer.rs`; add a test;
  bump `CHUNKER_VERSION`; mention it in `app/README.md`.
- **Change chunk sizes:** `TARGET_CHARS`/`MAX_CHARS` in `indexer.rs`, bump `CHUNKER_VERSION`,
  update the measured numbers in `app/README.md`.
- **Add a setting:** `settings.rs` (field + default), `settings-panel.slint`, `main.slint`
  (property + callback), `main.rs` (`sync_settings_to_ui` and the save handler).
- **Change retrieval:** `retrieve.rs`; keep anchored notes first and deduplicated, and keep RRF
  k=60 unless you have a reason.
- **Add a chat block type:** `markdown.rs` (parse), `main.slint` (struct + `BlockView`), and
  `to_message_data` in `main.rs`.
- **Add a palette command:** add a row in `palette_commands()`, dispatch its id in the
  `palette-run` handler, and add a matching shortcut if it deserves one.
- **Change the app icon:** the vector master is `ui/icon.svg` (Lucide cupcake, used for the
  in-app window icon). Regenerate `ui/icon.png`/`ui/icon.ico` (Windows, embedded by `build.rs`)
  and `ui/icon.icns` (macOS bundle) from it.

## Testing and data

`cargo test` must stay green; it includes repository checks (no empty documentation code blocks,
no private data tracked by git). Normal pushes run no Actions; the Release workflow runs the
suite on Windows and macOS. `app/tests/retrieval_recall.rs` tracks expected source recall with
fixed embeddings, so it does not need Ollama.

Model-level evaluation is manual: `cargo run --example model_eval -- ../eval/story.json` from
`app/`; it needs Ollama and checks expected source citations.

Never use a real vault for automated tests. Use `RAGAMUFFIN_DATA_DIR` and a temporary folder.
Do not commit anything inside the user's vault repositories; `.muffinindex`/`.muffindata` are
self-ignored.

## Documentation

Update these together when behaviour changes: `Readme.md` (user-facing), `architecture.md`
(structure and flow), `app/README.md` (build, CLI, chunking, packaging), and this file
(conventions). The repo test fails on empty code fences, so keep examples real.
