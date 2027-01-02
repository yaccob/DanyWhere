#!/usr/bin/env bash
# Puts the keyboard library at the revision DanyWhere pins, with handy-keys-watchman.patch on top, into a new folder.
#
#   patched-library.sh <folder> [--for-the-app]
#
# --for-the-app also points this checkout's manifests and its Cargo.lock at that folder, so that the app is built with
# the patched library and still with --locked. That changes the checkout; it is for a throwaway one.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tauri=$(cd "$here/../../../src-tauri" && pwd)
mkdir -p "$(dirname "$1")"
to=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")

rev=$(sed -n 's/^handy-keys = .*rev = "\([0-9a-f]\{40\}\)".*/\1/p' "$tauri/Cargo.toml")
git clone --quiet https://github.com/yaccob/handy-keys "$to"
git -C "$to" checkout --quiet "$rev"
git -C "$to" log -1 --format='handy-keys %H'
git -C "$to" apply "$here/handy-keys-watchman.patch"

if [ "${2:-}" = --for-the-app ]; then
  sed -i "s|^handy-keys = { git = .*|handy-keys = { path = \"$to\" }|" \
    "$tauri/Cargo.toml" "$tauri/crates/danywhere-platform/Cargo.toml"
  sed -i '\|^source = "git+https://github.com/yaccob/handy-keys?|d' "$tauri/Cargo.lock"
  (cd "$tauri" && cargo metadata --locked --format-version 1) \
    | jq -e --arg to "$to/Cargo.toml" '[.packages[] | select(.name == "handy-keys") | .manifest_path] == [$to]' > /dev/null
  echo "the app is built with $to"
fi
