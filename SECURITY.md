# Security Policy for RAGamuffin

- **No external network access** – RAGamuffin does not connect to the internet. It makes no
  outbound HTTP requests, no telemetry, and no analytics.
- **Local communication only** – The app communicates exclusively with your local Ollama
  instance (default: `http://localhost:11434`) to generate embeddings and chat responses.
- **No data collection** – Settings and chat history are stored locally
  (`%LOCALAPPDATA%\Ragamuffin`), and each vault's index lives in `<vault>\.ragamuffin\index.db`.
  No information ever leaves your computer.
- **Sensitive local files** – The index contains chunked copies of your notes and code, and the
  chat database contains your conversations. Treat `.ragamuffin` like the vault itself: keep it
  out of cloud-sync folders and out of version control. The folder writes a self-ignoring
  `.gitignore`, but sync tools do not respect gitignore.
- **No third-party scripts** – The application only runs local Rust and Slint code. No external
  code is downloaded or executed at runtime.
- **No cloud APIs** – RAGamuffin does not store or process any cloud API keys, passwords, or
  personal information.
- **Unsigned binary** – The portable zip and installed executable are not code-signed, so Windows
  SmartScreen may warn on first launch. Build from source if you prefer.

# Reporting a Vulnerability

If you discover a possible security issue, please do not create a public issue. Instead, report
it privately using GitHub’s built‑in vulnerability reporting.

Go to the **Security** tab of this repository, and click **"Report a vulnerability"**. All
reports will be acknowledged within a week, and I’ll work with you to validate and resolve the
issue before any public disclosure. Security reports are best done privately to avoid exposing
vulnerabilities before a fix is ready.

# Privacy

RAGamuffin respects your privacy – there are no hidden trackers, no usage logging, and no
external dependencies that phone home. Your novel and your chats stay on your hard drive. The
only process it talks to is the Ollama server running on your own machine.
