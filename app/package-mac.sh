#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "$0")"

if [[ "$(uname -s)" != "Darwin" ]]; then
    echo "package-mac.sh must run on macOS" >&2
    exit 1
fi

if [[ -f "$HOME/.cargo/env" ]]; then
    # shellcheck disable=SC1090
    source "$HOME/.cargo/env"
fi

VERSION="$(awk -F '"' '/^version = / { print $2; exit }' Cargo.toml)"
DIST="$(cd .. && pwd)/dist"
APP="$DIST/RAGamuffin.app"

echo "building RAGamuffin $VERSION for $(uname -m)"
cargo build --release

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"

cp target/release/ragamuffin "$APP/Contents/MacOS/ragamuffin"
cp target/release/ragamuffin-cli "$APP/Contents/MacOS/ragamuffin-cli"
cp ui/icon.icns "$APP/Contents/Resources/icon.icns"
sed "s/__VERSION__/$VERSION/g" macos/Info.plist > "$APP/Contents/Info.plist"
chmod +x "$APP/Contents/MacOS/ragamuffin" "$APP/Contents/MacOS/ragamuffin-cli"

# Ad-hoc signature: enough for local use. Distribution needs Developer ID + notarization.
if command -v codesign >/dev/null 2>&1; then
    codesign --force --deep --sign - "$APP"
fi

rm -rf "$DIST/dmg-root"
mkdir -p "$DIST/dmg-root"
cp -R "$APP" "$DIST/dmg-root/"
ln -s /Applications "$DIST/dmg-root/Applications"

ZIP="$DIST/Ragamuffin-$VERSION-macos.zip"
DMG="$DIST/Ragamuffin-$VERSION-macos.dmg"
rm -f "$ZIP" "$DMG"
(cd "$DIST" && ditto -c -k --keepParent RAGamuffin.app "$ZIP")
hdiutil create -volname "RAGamuffin" -srcfolder "$DIST/dmg-root" -ov -format UDZO "$DMG" >/dev/null
rm -rf "$DIST/dmg-root"

echo "app: $APP"
echo "zip: $ZIP"
echo "dmg: $DMG"
