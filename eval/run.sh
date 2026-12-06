#!/usr/bin/env bash
set -euo pipefail

if ! curl -fsS --max-time 5 http://127.0.0.1:11434/api/tags >/dev/null; then
    echo "Ollama is not reachable at 127.0.0.1:11434. Start it, then rerun." >&2
    exit 1
fi

here="$(cd "$(dirname "$0")" && pwd)"
cd "$here/../app"
cargo run --quiet --example model_eval -- "$here/story.json"
