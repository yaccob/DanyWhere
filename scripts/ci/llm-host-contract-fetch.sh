#!/usr/bin/env bash
# Downloads the small model of the local model helper's contract run
# (src-tauri/src/local_llm/tests/contract_run.rs, .github/workflows/llm-host-contract.yml)
# into a folder and checks its size and SHA-256, also when the file is there already (from GitHub's cache): a file that
# isn't the pinned one ends the run red, before the helper sees it.
#
#   scripts/ci/llm-host-contract-fetch.sh <dir>      prints the file's path as its last line
#
# SmolLM2-135M-Instruct in Q4_0, as bartowski converted it to GGUF, at a pinned revision of the repository: Apache 2.0,
# the licence of HuggingFaceTB/SmolLM2-135M-Instruct. The same pins are MODEL in contract_run.rs.
set -euo pipefail

dir=${1:?target directory}
name=SmolLM2-135M-Instruct-Q4_0.gguf
url=https://huggingface.co/bartowski/SmolLM2-135M-Instruct-GGUF/resolve/09816acd5d99df7be770d85ea30822623dab342c/$name
size=91893088
want=bcc3af2849ad6095af57e9b5cd43775256efdc66e306acb529172f92d0c04b03

# From standard input: given a file name with a backslash (a Windows path), sha256sum puts a backslash before the
# checksum.
sha256() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum < "$1" | cut -d' ' -f1; else shasum -a 256 < "$1" | cut -d' ' -f1; fi
}

mkdir -p "$dir"
file="$dir/$name"
if [ -f "$file" ]; then
  echo "$name: from the cache" >&2
else
  started=$SECONDS
  curl --fail --silent --show-error --location --retry 3 -A "ci-llm-host-contract/1.0" -o "$file.partial" "$url"
  mv "$file.partial" "$file"
  echo "$name: downloaded in $((SECONDS - started)) s" >&2
fi
got_size=$(wc -c < "$file" | tr -d ' ')
got=$(sha256 "$file")
if [ "$got_size" != "$size" ] || [ "$got" != "$want" ]; then
  echo "$name: $got_size bytes with checksum $got, expected $size bytes with $want" >&2
  rm -f "$file"
  exit 1
fi
echo "$name: $size bytes, checksum as pinned" >&2
echo "$file"
