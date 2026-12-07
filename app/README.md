# Ragamuffin (native app)

The Windows desktop application: Rust + Slint front end, SQLite storage, and Ollama for chat and
embeddings. The earlier Python prototype has been removed; this crate is the product.

![Chat with rendered Markdown](../docs/screenshots/chat.png)

![Global settings](../docs/screenshots/settings.png)

## Features

- **Hybrid retrieval:** SQLite FTS5 BM25 plus embedding cosine, fused with Reciprocal Rank
  Fusion (k=60), top 6. Anchored notes are injected first, in reading order.
- **Markdown and code:** heading-aware Markdown chunking, symbol-aware source chunking, and
  identifier-aware keyword search (`getUserById` also matches `user`).
- **Per-vault storage:** the index is `<vault>\.muffinindex\index.db`; chat history is
  `<vault>\.muffindata\messages.json`. Both are self-ignored and skipped by the indexer.
- **Excludes:** `.muffinignore` (gitignore syntax) plus `.gitignore`, with reconciliation
  that removes deleted or newly ignored files from the index.
- **UI:** block-rendered Markdown (headings, lists, quotes, code fences, tables), thinking
  indicator, stop generation, copy buttons, anchor sidebar, vault switcher, settings panel.
- **Command palette and shortcuts:** `Ctrl+P` opens a searchable action list; `Ctrl+B` toggles
  the sidebar; `Ctrl+,` opens settings; `Ctrl+Shift+C` copies the last answer; `Esc` closes the
  palette, settings or a confirmation. Clearing the chat requires confirmation.
- **Survey mode:** `/survey <question>` extracts headings and one query-relevant excerpt from
  every indexed file, then answers from that compact map in one model call. Use it for
  whole-vault questions; normal questions stay on fast top-k retrieval. See
  [docs/retrieval-roadmap.md](../docs/retrieval-roadmap.md). The composer also has a per-message
  **Quick / Deep / Survey** depth selector and a per-message **Think** toggle; Strict/Creative
  remains the generation mode. Answers show a coverage strip with retrieved/extracted/omitted
  counts. Deep expands the
  question into several local search queries, fuses the results, caps chunks per file, and can
  call bounded `search`/`read`/`outline`/`grep` tools. Answers are asked to cite
  `[source: path]`; coverage reports verified/total citations. Think streams the model's
  reasoning into a muted panel above the answer.
- **Persistence:** per-vault chat history in `.muffindata`; settings in AppData.
- **Single instance:** a file lock in AppData.
- **Second launch focuses the running window** instead of silently exiting.

## Build and run

```bash
set CARGO_HOME=D:\cargo
set RUSTUP_HOME=D:\rust

cargo build --release
target\release\ragamuffin.exe    # GUI (no console in release)
target\release\ragamuffin-cli.exe    # terminal commands
```

The MSVC build tools (2026) and the Windows SDK (`rc.exe`) are required. `build.rs` embeds the
icon and version information into both binaries, finding `rc.exe` on `PATH` or under
`Windows Kits\10\bin`; if it is missing, the build still succeeds with a warning and an iconless
executable. A cold release build compiles Slint and takes about a minute; incremental builds are
a few seconds.

## Binaries and CLI

`ragamuffin.exe` is the app. `ragamuffin-cli.exe` is the same engine without a window, useful for
scripting, diagnostics and re-indexing:

```bash
target\release\ragamuffin-cli.exe --selftest     # FTS5 availability
target\release\ragamuffin-cli.exe --index        # sync the configured vault
target\release\ragamuffin-cli.exe --stats        # data dir, vault, notes/chunks, file list
target\release\ragamuffin-cli.exe --ask "How does indexing work?"
```

`--ask` runs retrieval and streams the answer to the terminal, so it is usable headless, not just
for background jobs.

## Environment variables

| Variable | Meaning |
|---|---|
| `RAGAMUFFIN_VAULT` | overrides the vault path for this run |
| `RAGAMUFFIN_DATA_DIR` | overrides the AppData directory (portable/testing) |
| `RAGAMUFFIN_DEMO` | preloads a formatting demo message (development) |
| `RAGAMUFFIN_SETTINGS` | opens the settings panel at launch (development) |
| `RAGAMUFFIN_TRACE` | path for startup checkpoints, for diagnosing a silent exit |

## Data locations

```
%LOCALAPPDATA%\Ragamuffin\
  settings.json
  ragamuffin.lock
```

```
<vault>\
  .muffinignore       # seeded on first open; editable
  .muffinindex\
    index.db          # notes index
    .gitignore        # contains "*"
  .muffindata\
    messages.json     # chat history
    cache\            # future KV/session caches
    .gitignore        # contains "*"
```

The index is a SQLite database (bundled, FTS5). Older AppData indexes from before the move are
copied into the vault on first run; the originals are kept as a fallback. If a vault is
read-only, the index falls back to `%LOCALAPPDATA%\Ragamuffin\vaults\<hash>`.

**Cloud-sync caveat:** never let Obsidian Sync, iCloud, OneDrive or Dropbox sync
`.muffinindex`/`.muffindata`. A live database replicated by a file-sync service can corrupt.

## Removing a vault

The `×` in the vault list asks before removing it. Two independent checkboxes delete the
`.muffinindex` and/or `.muffindata` folders; leave them off to keep them for a later re-add.
**Delete index** in Vault settings removes only `.muffinindex`; chat history and caches stay. The
notes are never deleted. The active vault can be removed too; with no vault left, set a new path
in Settings.

## Excluding files

`.muffinignore` in the vault root, using gitignore syntax:

```text
screenplay.css
*.css
!theme.css
```

The first sync creates it if missing, seeded with `.muffinindex/`, `.muffindata/` and the common editor/dependency
folders below. An existing file is never overwritten; edit it freely and press **Sync**.

Precedence, as defined by the `ignore` crate: `.muffinignore` > `.ignore` > `.gitignore` >
`.git/info/exclude` > global gitignore. Within a level, deeper files beat shallower ones and the
last matching line wins, so `!path` can re-include something. If `.gitignore` excludes a whole
directory, put the re-include in the vault-root `.muffinignore` because the walker never
descends into it.

Always skipped: hidden entries (dot names everywhere, plus the Windows hidden attribute),
`node_modules`, `target`, `dist`, `build`, `coverage`, `vendor`, `out`, `Pods`, lockfiles,
minified `.min.js`/`.min.css`, binaries, and files over 512 KB.

After changing ignore rules, press **Sync**; reconciliation deletes chunks for files that are
gone or no longer indexed.

## Chunking

- Markdown (`.md`, `.mdx`): YAML frontmatter stripped; split on `#`/`##`/`###`; paragraphs packed
  to about 1000 characters with a hard cap of 1600. Overlong paragraphs are split with 200
  characters of overlap.
- Code: `.ts`, `.tsx`, `.js`, `.jsx`, `.mjs`, `.cjs`, `.svelte`, `.astro`, `.vue`, `.rs`, `.py`,
  `.css`, `.scss`, `.sass`, `.html`, `.json`, `.toml`, `.yaml`, `.yml`, `.sql`, `.sh`, `.ps1`.
  New chunks start at symbols (`fn`, `function`, `class`, `interface`, `type`, `export const`,
  `def`, `impl`, `trait`, class methods, constructors, getters/setters, arrow assignments) and
  carry a `symbol · line N` heading. Astro frontmatter and Svelte `<script>`/`<style>` also start
  chunks. Overlong lines are split.
- `CHUNKER_VERSION` is part of the content hash, so bumping it forces a re-index of every file.

## Storage schema

`chunks` holds `text` (for display), `search_text` (identifiers split into words for FTS),
`heading`, `ord`, and a normalized `f32` embedding BLOB. `chunks_fts` is an FTS5 mirror with
triggers. `notes` tracks path/title/hash/mtime. Chat history is separate in
`.muffindata/messages.json`; it is not chunked, embedded or searched.
`PRAGMA user_version = 2` guards the FTS migration. Embeddings are 768-dimensional for
`nomic-embed-text`; queries use a brute-force cosine scan (milliseconds at a few thousand chunks).

## Settings

The settings panel has two tabs. **Vault** is scoped to the active vault (it says
"For <vault>"): vault path, prompt, mode, context window, and the model chosen in the header.
**Global** holds the Ollama keep-alive and the defaults that new vaults start from. Switching
vaults swaps the vault values only.

`%LOCALAPPDATA%\Ragamuffin\settings.json`, written on change:

```json
{
  "model": "gemma4:26b",
  "num_ctx": 8192,
  "keep_alive": "5m",
  "mode": "Strict",
  "system_prompt": "You are an expert lore keeper ...",
  "theme": "dark",
  "vault_path": "D:\\Notes\\MyVault",
  "known_vaults": ["D:\\Notes\\MyVault", "D:\\Code\\Site"],
  "defaults": { "model": "gemma4:26b", "num_ctx": 8192, "mode": "Strict", "system_prompt": "..." },
  "vaults": {
    "D:\\Notes\\MyVault": { "model": "gemma4:26b", "num_ctx": 8192, "mode": "Strict", "system_prompt": "..." },
    "D:\\Code\\Site": { "model": "qwen2.5-coder:14b", "num_ctx": 16384, "mode": "Strict", "system_prompt": "Code assistant ..." }
  }
}
```

The flat fields are the active vault's values (`keep_alive` stays global); `vaults` stores each
vault's saved preferences and `defaults` is what an unseen vault starts from. Files written
before per-vault settings are migrated on load: their flat values become `defaults`.

The header model list is static in `ui/main.slint` (`model-options`) because replacing a Slint
`ComboBox` model after startup resets its selection (slint-ui/slint#11970). Add entries there
when your Ollama models change.

## Measured on this machine (release)

| Metric | Value |
|---|---|
| Window visible after launch | 58 ms |
| Working set (steady, demo message) | ~80 MB |
| Binary | 20.8 MB |
| Re-index, 27-note vault | ~3 s, 191 chunks |
| Re-index, 62-note vault | ~11 s, 1215 chunks |
| Release build | ~1 min cold, seconds incremental |

## Packaging and install

```powershell
.\package.ps1     # dist\Ragamuffin-<version>-win64.zip
.\install.ps1     # build + install + Desktop/Start Menu shortcuts
```

Both build first. The icon and version information are embedded in the executables, so
shortcuts point at the exe's own icon and the app looks right wherever the exe is copied.

When Inno Setup (`ISCC.exe`) is on `PATH` or installed in the usual locations, `package.ps1`
also produces `dist\Ragamuffin-<version>-setup.exe` — a per-user install (no admin) that asks
for the destination, suggesting `D:\Apps\RAGamuffin` when a `D:` drive exists and otherwise
`%LOCALAPPDATA%\Programs\RAGamuffin`. It adds Start Menu and optional desktop shortcuts plus an
uninstaller. Windows shows one SmartScreen prompt for the unsigned setup; the installed files
are not tagged with Mark-of-the-Web, so later launches are clean. Install Inno Setup to build it:

```powershell
winget install --id JRSoftware.InnoSetup -e
```

The portable zip still works; after extracting a downloaded zip, unblock the files once with
`Get-ChildItem -Recurse | Unblock-File` (or the file's Properties → Unblock checkbox).

The install destination defaults to `D:\Apps\Ragamuffin` when a `D:` drive exists, otherwise
`%LOCALAPPDATA%\Programs\Ragamuffin`; pass `-Destination` to override.

### macOS

Build on the Mac itself (macOS 11+, Xcode command line tools, Rust, Ollama):

```bash
cd app
chmod +x package-mac.sh install-mac.sh
./package-mac.sh      # dist/RAGamuffin-<version>-macos.zip + .dmg
./install-mac.sh      # same build, copies to ~/Applications and opens it
```

`package-mac.sh` builds both binaries, creates `RAGamuffin.app` with `ui/icon.icns` and
`macos/Info.plist`, signs it ad-hoc, and writes a zip and a DMG with an Applications shortcut.
It builds for the host architecture; run it separately on Apple Silicon and Intel if you need
both.

No local Rust toolchain? Publishing a GitHub Release runs **Release** and attaches the
Apple Silicon `.app`/`.dmg`/zip to it. Intel Macs need a local Rust build.

The ad-hoc signature is enough to run locally. A downloaded unsigned zip can still be blocked
by Gatekeeper: right-click → Open, or `xattr -dr com.apple.quarantine RAGamuffin.app`. Proper
distribution needs a Developer ID signature and notarization.

Mac data lives in `~/Library/Application Support/Ragamuffin`.

## Design system

`ui/theme.slint` is the single source of truth for surfaces, text, accent and semantic colors,
the type scale, spacing, control sizes and radii. Components import `Theme` and must not use raw
hex values or ad-hoc font sizes; spacing follows 4/8/12/16/20/24.

Buttons, inputs, dropdowns, the multiline prompt editor and scrolling containers are custom
components in `ui/controls.slint` (`AppButton`, `AppInput`, `AppTextArea`, `AppComboBox`,
`AppScrollView`) built on those tokens — keep using them instead of the default `std-widgets`
equivalents so hover, focus and disabled states stay consistent.

The settings panel uses `SectionLabel`, `FieldLabel` and `HintText` with a 4px label-to-control
gap and 16px between groups, so both tabs share one type scale.

`AppButton` has five variants: `secondary` (default surface + border), `primary` (accent fill),
`danger` (solid red), `quiet` (borderless row, for icon-like actions) and `quiet-danger`
(outlined red, used for Clear chat in the sidebar). Disabled buttons always fall back to the
neutral surface + faint text, never an opacity trick.

Quiet buttons also take `active` (accent text on accent-soft) and `button-height` / `text-size`
overrides — the message Copy button uses these for its "Copied" state and compact size.

The UI ships with the **Allo Display** cut (OFL, see `ui/fonts/OFL.txt`), imported by
`main.slint`: six upright weights (200, 400–800) plus matching obliques for italics. Display
spacing keeps long chat answers tighter than the roomier text cut. To change the typeface,
replace the files and update the imports and `default-font-family`; Slint embeds them at compile
time (TTF/OTF/TTC only, no system install).

The switch lives in **Global settings → Appearance** (Dark / Light / System), applies immediately,
and is persisted as the top-level `theme` field. System follows the Windows
`AppsUseLightTheme` value and is re-checked every two seconds. Components read tokens only, so
adding another palette means adding values to `Theme`, not touching components.

The native Windows title bar follows the same setting through the DWM immersive dark-mode
attribute (Windows 10 1809+); no custom window chrome is drawn.

Icons are Lucide SVGs (ISC, see `ui/icons/LICENSE`) in `ui/icons/`, tinted through `colorize`
with the current `Theme` ink color. Buttons take `show-icon`, `icon`, and `icon-only`; the
combo and selection check use the same assets.

## Branching and releasing

Development happens on a temporary `dev` branch, merged into `main` when ready; delete `dev`
after the merge and recreate it for the next change. Normal pushes and PRs run no Actions;
build and test locally.

To publish:

1. Bump `version` in `Cargo.toml` on `main` and run `cargo test`.
2. Create a tag and a **GitHub Release**, then publish it.
3. Publishing triggers **Release**, which builds and attaches:
   - Windows: portable zip + Inno setup
   - macOS: Apple Silicon `.app` zip + DMG

The Release workflow tests first and only then builds/packages, so a broken test cannot publish
assets. Tags alone do not build anything. Intel Macs build locally with `package-mac.sh`.
Publishing a release is the only step that produces binaries for users.


## Tests and CI

```bash
cargo test
```

Runs unit tests for chunking, symbol detection, search-text expansion, deletion, plus
retrieval source-recall fixtures, repository-hygiene checks and no-private-data checks. The
Release workflow runs the same suite on Windows and macOS.

Model-level evaluation is manual and needs Ollama:

```bash
cargo run --example model_eval -- ../eval/story.json
```

## Known limitations

- No signed installer; the portable zip plus `install.ps1` is the distribution path.
- Symbol detection is heuristic, not tree-sitter. There is no maintained Astro grammar and the
  Svelte grammar is from 2022, so heuristics cover those deliberately.
- Tables render as a simple grid; no column alignment or overflow handling.
- Sync is on demand, not a filesystem watcher.
- One window per machine (single instance).
