#!/usr/bin/env bash
# Makes every old settings file anew from its release commit and compares
# it with the folder: settings-files/check-all.sh [<version> …]
# Without arguments it checks every release below. A version with a folder
# of its own must give the folder's settings_store.json, defaults.json and
# model.txt; a version that shares a folder must give its model.txt.
# Started by hand, on Linux, as the files were made (the factory shortcuts
# differ by system). Each version is a build of its danywhere-core; set
# CARGO_TARGET_DIR to a folder shared by all runs to make the later ones
# fast. Exit status 1 names every file that differs.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)

# version, the commit of its tag danywhere-v<version>, the folder of its
# settings model
releases='
0.8.0  4020b18e0385ad99c92ba6a2314ac5873d443c73 0.8.0
0.9.0  342118a1a61bbe773e41a4bcc4db509631e0e49c 0.8.0
0.9.1  994604a83d82254fa5dc9e9be1e77d3d661a6da9 0.8.0
0.9.2  2eb7a2f10f2da0b707d64856389a1c68d75a2e66 0.8.0
0.9.3  d119cf0d5437d5126c4c7c0fda6398ea20f68b0a 0.9.3
0.9.4  5ae3e363b23f3b631cd36c384582b43689ff4e8d 0.9.3
0.9.5  4fe3553327f80f686ae2b53be7c886faeae00c77 0.9.5
0.9.6  1cdb430369d846f8224cd7781e3c3cdf6e0af35d 0.9.6
0.9.7  03867b34b796b7a4ddfaa0b85d12d6919fa4f1b8 0.9.7
0.9.8  7c45fb96f83ffdc10226f648e129b5fec12db645 0.9.8
0.9.9  2c49d074e47a4d5a15bbfdd0f99c8b2e33a40f6f 0.9.8
0.9.10 45dc62a671d8e14516353b5af61e1816f7f6c8d2 0.9.10
0.10.0 a50fe7e75b4a028e16dce3002b65e314ef266be8 0.10.0
0.10.1 4950a8fa3d56bc663556370ef3274b1605a5c774 0.10.0
0.11.0 5f9d166dc26487a64a6bd57700e3eee1bd75ca45 0.11.0
0.11.1 fa0da1fc0e8832e7ce9cbe61e008a2ac89981891 0.11.0
'

if [ "$(uname -s)" != Linux ]; then
  echo "The files were made on Linux; elsewhere the factory shortcuts differ." >&2
  exit 2
fi

# The request id is made at random at each first start
# (post_process_request_id), so defaults.json never has the same one twice.
same_json() {
  local filter='del(.settings.post_process_request_id)'
  cmp -s <(jq -S "$filter" "$1") <(jq -S "$filter" "$2")
}

wanted=" $* "
failed=()
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
while read -r version commit folder; do
  [ -n "$version" ] || continue
  if [ $# -gt 0 ] && [[ $wanted != *" $version "* ]]; then
    continue
  fi
  out="$work/$version"
  echo "== $version ($commit, folder $folder)"
  "$here/make.sh" "$commit" "$out"
  if ! cmp -s "$out/model.txt" "$here/$folder/model.txt"; then
    failed+=("$version: model.txt differs from $folder/model.txt")
    diff "$here/$folder/model.txt" "$out/model.txt" || true
  fi
  if [ "$version" = "$folder" ]; then
    for name in settings_store.json defaults.json; do
      if ! same_json "$out/$name" "$here/$folder/$name"; then
        failed+=("$version: $name differs")
        diff <(jq -S . "$here/$folder/$name") <(jq -S . "$out/$name") | head -40 || true
      fi
    done
  fi
done <<<"$releases"

if [ ${#failed[@]} -gt 0 ]; then
  printf '%s\n' "${failed[@]}" >&2
  exit 1
fi
echo "Every folder is what its release writes."
