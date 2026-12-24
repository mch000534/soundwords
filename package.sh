#!/bin/bash
# Builds dist/soundwords-v<version>-macos-arm64.zip for a public release.
# Unlike build.sh it signs ad hoc and rewrites build paths, so nothing in it names the developer.
set -euo pipefail
cd "$(dirname "$0")"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

version=$(awk -F'"' '/^version = / { print $2; exit }' Cargo.toml)
for file in tauri.conf.json Info.plist; do
  grep -qE "(\"version\": \"|<string>)$version[\"<]" "$file" || { echo "$file is not at version $version" >&2; exit 1; }
done

# Different flags would otherwise throw away the normal build's cache.
export CARGO_TARGET_DIR="$PWD/target/publish"
export RUSTFLAGS="--remap-path-prefix=$HOME=/home --remap-path-prefix=$PWD=/src"
export CFLAGS="-ffile-prefix-map=$HOME=/home" CXXFLAGS="-ffile-prefix-map=$HOME=/home"
cargo build --release --locked

app="dist/release/有聲有字.app"
binary="$app/Contents/MacOS/st-captions"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp Info.plist "$app/Contents/Info.plist"
cp icons/icon.icns LICENSE "$app/Contents/Resources/"
cp "$CARGO_TARGET_DIR/release/st-captions" "$binary"
codesign --force --options runtime --entitlements entitlements.plist --sign - "$app"
codesign --verify --strict "$app"

[ "$(lipo -archs "$binary")" = arm64 ] || { echo "not an arm64 build" >&2; exit 1; }
# The prebuilt speech libraries were made on GitHub's runners, where they share this home folder.
prebuilt="/Users/runner/work/(onnxruntime-build|sherpa-onnx)/"
if [ "$(strings -a "$binary" | sed -E "s#$prebuilt##g" | grep -cF "$HOME/" || true)" != 0 ]; then
  echo "the binary contains paths from $HOME" >&2
  exit 1
fi

zip="dist/soundwords-v$version-macos-arm64.zip"
ditto -c -k --norsrc --keepParent "$app" "$zip"
echo "$zip"
