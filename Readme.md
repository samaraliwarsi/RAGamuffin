# RAGamuffin

A local, privacy-first RAG desktop application for querying notes and code with a local model.
Built for novelists and worldbuilders first, but it also indexes source repositories for code
search. Nothing leaves your machine.

The app is a single native desktop binary (Rust + Slint, Windows or macOS) that talks to a local
Ollama server.

## Screenshots

![Chat with rendered Markdown](docs/screenshots/chat.png)

![Global settings](docs/screenshots/settings.png)

## Features

- **True local execution:** Ollama for chat generation and embeddings.
- **Hybrid retrieval:** SQLite FTS5 (BM25) plus embedding cosine similarity, fused with
  Reciprocal Rank Fusion. Proper nouns and rare names are found lexically, prose semantically.
- **Markdown vaults and code repositories:** Markdown is split by heading; source files are
  chunked at symbol boundaries with identifier-aware keyword search (`getUserById` matches
  `user`).
- **Per-vault index:** `<vault>\.muffinindex\index.db`, ignored by git automatically, so projects
  can never mix. Switch vaults from the sidebar.
- **Per-vault excludes:** a `.muffinignore` file (gitignore syntax) plus any `.gitignore`
  files already in the repository.
- **Native Markdown:** headings, lists, quotes, fenced code blocks and tables, rendered without
  a webview.
- **Anchors:** force specific notes into the context window.
- **Survey mode:** `/survey <question>` reads the whole indexed vault through a bounded
  extractive map instead of only the top few chunks.
- **Think mode:** a per-message toggle that enables and streams the model's reasoning.
- **Settings:** model picker, context window, keep-alive, Strict/Creative, system prompt.
- **Per-vault settings:** prompt, mode, context window and model follow the vault you are in,
  while keep-alive and the defaults for new vaults live in Global settings.
- **Dark, light or System appearance:** switch in Global settings, applied instantly and
  remembered; System follows the Windows app theme.
- **Persistent history, stop generation, copy any message, single instance.**
- **Keyboard-first:** `Ctrl+P` command palette, `Ctrl+B` sidebar, `Ctrl+,` settings,
  `Ctrl+Shift+C` copy the last answer.
- **Lightweight:** about 80 MB working set and a 20 MB binary.

## Prerequisites

1. [Ollama](https://ollama.com/) installed and running.
2. Pull the embedding model and a chat model:
   ```bash
   ollama pull nomic-embed-text
   ollama pull gemma4:26b
   ```
   Any chat model you have pulled works; pick it in Settings.
3. Windows 10/11 x64 for the prebuilt binary, or macOS 11+ with Xcode command line tools to
   build from source.

## Install

Prebuilt (installer, recommended): download `Ragamuffin-0.1.0-setup.exe` from the
[releases page](https://github.com/samaraliwarsi/RAGamuffin/releases) and run it. It installs
per-user (no admin) and lets you choose the folder: `D:\Apps\RAGamuffin` is suggested when a
`D:` drive exists, otherwise `%LOCALAPPDATA%\Programs\RAGamuffin`. It adds a Start Menu shortcut
and an uninstaller. The setup is unsigned, so Windows shows one SmartScreen prompt; the files it
installs are not tagged, so normal launches are clean.

Portable alternative:

```text
unzip Ragamuffin-0.1.0-win64.zip
ragamuffin.exe
```

macOS: build from source (macOS 11+, Xcode command line tools, Rust, Ollama):

```bash
cd app
./package-mac.sh   # .app + .dmg in dist/
./install-mac.sh   # copy to ~/Applications and open
```

No Rust locally? Publishing a GitHub Release builds and attaches the Apple Silicon `.app`, `.dmg`
and zip. Intel Macs need a local build.

If Windows warns about the extracted exe (Mark-of-the-Web), unblock the folder once:

```powershell
Get-ChildItem -Recurse | Unblock-File
```

or right-click the exe, **Properties**, and tick **Unblock**.

If the setup reports `Setup was unable to create the directory ...\is-*.tmp` (error 5), it was
launched from a restricted folder (a sandboxed or write-protected directory). Move the installer
to your Downloads folder and run it from there.

From source:

```bash
cd app
cargo build --release
```

That produces `app\target\release\ragamuffin.exe` (GUI) and `ragamuffin-cli.exe` (indexing and
command-line queries).

Or install it with Desktop and Start Menu shortcuts:

```powershell
cd app
.\install.ps1
```

The default destination is `D:\Apps\Ragamuffin` when a `D:` drive exists, otherwise
`%LOCALAPPDATA%\Programs\Ragamuffin`; override with `-Destination`.

### Uninstalling

**Installed with the setup:** open **Settings → Apps → Installed apps**, find **RAGamuffin** and
choose **Uninstall** (or run `unins000.exe` in the install folder). This removes the program and
its shortcuts.

**Portable zip:** delete the extracted folder.

Neither removes your data: settings stay in `%LOCALAPPDATA%\Ragamuffin`, while each vault keeps
its index in `<vault>\.muffinindex` and chat history in `<vault>\.muffindata`. Delete those
folders by hand if you want a clean slate.

## Usage

1. Start Ollama.
2. Launch `ragamuffin.exe`.
3. Open **Settings**, set the vault or project path, and **Save**.
4. Press **Sync vault** to build the index.
5. Ask questions. Toggle anchors in the sidebar to force notes into context.

Press **Ctrl+P** for the command palette (search and run any action), **Ctrl+B** to toggle the
sidebar, **Ctrl+,** for settings, and **Ctrl+Shift+C** to copy the last answer. Clearing the chat
asks for confirmation.

## Excluding files

Create `.muffinignore` in the vault root using gitignore syntax:

```text
screenplay.css
*.css
!theme.css
```

`.gitignore` files are respected too. `.muffinignore` takes precedence, so it can exclude
something git tracks (like an Obsidian render stylesheet) or re-include something git ignores.
Hidden entries (names starting with `.`, plus the Windows hidden attribute) are skipped. Ignored
or deleted files are removed from the index on the next Sync. See
[app/README.md](app/README.md) for the full precedence rules.

## Where data lives

- Settings and the single-instance lock: `%LOCALAPPDATA%\Ragamuffin`
- Index for each vault: `<vault>\.muffinindex\index.db` (SQLite)
- Chat history: `<vault>\.muffindata\messages.json`

The index is local and not part of the repository. Do not let Obsidian Sync, iCloud, OneDrive or
Dropbox sync `.muffinindex`/`.muffindata`; a live database replicated by a file-sync service can
corrupt.

## Development

```bash
cd app
cargo test
cargo build --release
```

`cargo test` also runs repository checks (documentation code blocks, no private data in git).
CI builds and tests on Windows.

## Documentation

- [architecture.md](architecture.md) - modules, data flow, storage, Slint workarounds
- [AGENTS.md](AGENTS.md) - conventions for AI agents and contributors working on the code
- [app/README.md](app/README.md) - build, CLI, chunking and packaging details
- [SECURITY.md](SECURITY.md) - local-only guarantees and data locations

## License

This project is licensed under the MIT License - see the [LICENSE](LICENSE) file for details.
