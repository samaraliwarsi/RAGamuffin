#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"
./package-mac.sh

DEST="$HOME/Applications"
mkdir -p "$DEST"
rm -rf "$DEST/RAGamuffin.app"
cp -R "$(cd .. && pwd)/dist/RAGamuffin.app" "$DEST/"

echo "installed: $DEST/RAGamuffin.app"
open "$DEST/RAGamuffin.app"
