#!/bin/bash
# Builds dist/即時字幕.app
set -euo pipefail
cd "$(dirname "$0")"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

cargo build --release

app="dist/即時字幕.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp Info.plist "$app/Contents/Info.plist"
cp icons/icon.icns "$app/Contents/Resources/icon.icns"
cp target/release/st-captions "$app/Contents/MacOS/st-captions"

# macOS ties the microphone permission and saved API keys to the signature, so a real
# identity keeps them across rebuilds. "-" signs ad hoc when there is none.
identity=$(security find-identity -v -p codesigning | awk '/^ *1\)/ { print $2 }')
# The hardened runtime keeps other programs from loading code into the app and borrowing its
# microphone permission and keys; the entitlement lets it still use the microphone.
codesign --force --options runtime --entitlements entitlements.plist --sign "${identity:--}" "$app"
echo "$PWD/$app"
