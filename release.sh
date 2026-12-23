#!/bin/bash
# Releases a new version: ./release.sh 0.2.0
# Pushes a version commit and tag; GitHub Actions then tests, builds and publishes it.
set -euo pipefail
cd "$(dirname "$0")"
[ -f "$HOME/.cargo/env" ] && . "$HOME/.cargo/env"

version=${1:-}
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || { echo "usage: ./release.sh 0.2.0" >&2; exit 1; }
[ "$(git branch --show-current)" = main ] || { echo "switch to main first" >&2; exit 1; }
[ -z "$(git status --porcelain)" ] || { echo "commit your changes first" >&2; exit 1; }
git fetch --quiet --tags origin
git merge-base --is-ancestor origin/main HEAD || { echo "pull origin/main first" >&2; exit 1; }
if git rev-parse --quiet --verify "refs/tags/v$version" >/dev/null; then
  echo "v$version already exists" >&2
  exit 1
fi

export version
perl -pi -e 's/^version = "[^"]+"/version = "$ENV{version}"/ && $done++ unless $done' Cargo.toml
perl -pi -e 's/"version": "[^"]+"/"version": "$ENV{version}"/' tauri.conf.json
perl -0pi -e 's/(<key>CFBundle(?:ShortVersionString|Version)<\/key>\s*<string>)[^<]+/$1$ENV{version}/g' Info.plist
cargo update --quiet --workspace --offline

git commit --quiet --message "Release v$version" Cargo.toml Cargo.lock tauri.conf.json Info.plist
git tag "v$version"
git push --atomic origin main "v$version"
