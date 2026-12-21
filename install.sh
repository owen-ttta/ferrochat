#!/bin/bash
# Build Kora and install it to /Applications (+ CLI server into ~/.cargo/bin)
set -euo pipefail
cd "$(dirname "$0")"
source "$HOME/.cargo/env"
cargo build --release

WORK=target/bundle
APP="$WORK/Kora.app"
rm -rf "$WORK"; mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp packaging/Info.plist "$APP/Contents/Info.plist"
cp target/release/ferrochat "$APP/Contents/MacOS/ferrochat"

# icon
swift packaging/make_icon.swift "$WORK/icon.png"
ICONSET="$WORK/AppIcon.iconset"; mkdir -p "$ICONSET"
for s in 16 32 128 256 512; do
  sips -z $s $s "$WORK/icon.png" --out "$ICONSET/icon_${s}x${s}.png" >/dev/null
  sips -z $((s*2)) $((s*2)) "$WORK/icon.png" --out "$ICONSET/icon_${s}x${s}@2x.png" >/dev/null
done
iconutil -c icns "$ICONSET" -o "$APP/Contents/Resources/AppIcon.icns"

codesign --force --deep --sign - "$APP"
rm -rf /Applications/FerroChat.app /Applications/Kora.app
cp -R "$APP" /Applications/
cargo install --path . --bin ferrochat-server --quiet
echo "Installed: /Applications/Kora.app and $(which ferrochat-server)"
