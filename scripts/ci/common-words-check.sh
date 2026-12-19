#!/usr/bin/env bash
# Checks that a package carries the lists of common words as the source tree has them: every file of
# src-tauri/resources/common-words/ (the 20 lists and the README with their licence, FrequencyWords under CC BY-SA
# 4.0), byte for byte, in the package's folder resources/common-words. The choice of the collected context's names
# reads them there at run time (danywhere_core::known_terms_choice::set_common_words): the app out of its resource
# folder, danywhere-server out of the folder it lies in, which is the same one. They are never compiled into a
# program, so a package without them chooses without lists. The package audits of Linux
# (scripts/ci/linux-package-audit.sh) and macOS (scripts/ci/macos-helper-audit.sh) run it; the Windows audit in
# .github/workflows/build.yml compares the same files in PowerShell.
#
#   scripts/ci/common-words-check.sh <the folder in the unpacked package> <label>
#
# Exit code: 0 every file is there as in the source tree, 1 one is missing or differs, 2 on wrong use.
set -euo pipefail

if [ $# -ne 2 ]; then
  echo "usage: $0 <the folder in the package> <label>" >&2
  exit 2
fi
dir=$1
label=$2
words="$(cd "$(dirname "$0")/../.." && pwd)/src-tauri/resources/common-words"

[ -d "$words" ] || {
  echo "ERROR: the source tree has no $words" >&2
  exit 2
}
[ -d "$dir" ] || {
  echo "ERROR: ${label}: no lists of common words: $dir is missing" >&2
  exit 1
}
count=0
for file in "$words"/*; do
  name=$(basename "$file")
  [ -f "$dir/$name" ] || {
    echo "ERROR: ${label}: $name of the common words is missing in $dir" >&2
    exit 1
  }
  cmp -s "$file" "$dir/$name" || {
    echo "ERROR: ${label}: $dir/$name is not the source tree's" >&2
    exit 1
  }
  count=$((count + 1))
done
echo "${label}: the $count files of the common words, as in src-tauri/resources/common-words/"
