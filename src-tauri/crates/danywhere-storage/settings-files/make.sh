#!/usr/bin/env bash
# Makes the settings file of one version with that version's own code:
#   settings-files/make.sh <commit> <folder>
# e.g. settings-files/make.sh 5a8268a0 0.10.1. It checks the commit out into
# a worktree of its own, runs make_file.rs there as an example of its
# danywhere-core and writes settings_store.json, defaults.json and model.txt
# into settings-files/<folder>. The worktree is removed afterwards.
set -euo pipefail
commit=$1
folder=$2
here=$(cd "$(dirname "$0")" && pwd)
repo=$(git -C "$here" rev-parse --show-toplevel)
work=$(mktemp -d)
trap 'git -C "$repo" worktree remove --force "$work/checkout" 2>/dev/null || true; rm -rf "$work"' EXIT
git -C "$repo" worktree add --detach "$work/checkout" "$commit" >/dev/null
example="$work/checkout/src-tauri/crates/danywhere-core/examples/make_settings_file"
mkdir -p "$example"
cp "$here/make_file.rs" "$example/main.rs"
cp "$here/../src/settings_disk/old_files/model.rs" "$example/model.rs"
cd "$work/checkout/src-tauri"
cargo run -q -p danywhere-core --example make_settings_file -- "$(cd "$here" && realpath -m "$folder")"
