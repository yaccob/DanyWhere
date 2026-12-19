#!/usr/bin/env bash
# Fails when a Linux program of DanyWhere's needs OpenSSL from the system: a library libssl.so.* or libcrypto.so.*
# among the ELF file's NEEDED entries (readelf -d). DanyWhere builds OpenSSL into its programs on Linux (native-tls's
# feature "vendored", src-tauri/Cargo.toml), since a distribution may ship another OpenSSL than the one the package
# was built against (Fedora 45: OpenSSL 4, no libssl.so.3), and the package then installs but doesn't start.
#
#   scripts/ci/linux-system-openssl-check.sh <file or folder>...
#
# Only the NEEDED entries are read, what the program asks for at its start: a library it opens itself while it runs
# (dlopen, as .NET's runtime does for OpenSSL in the helpers where they use it) isn't seen.
# A file is read whatever it is and must be ELF; a folder is searched for ELF files (by their first four bytes),
# and one without any is no failure. scripts/ci/linux-package-audit.sh runs it on each package's own programs.
# It needs readelf (binutils).
# Exit code: 0 no program needs it, 1 one does or a file couldn't be read, 2 nothing was named.
set -euo pipefail

if [ "$#" -eq 0 ]; then
  echo "usage: $0 <file or folder>..." >&2
  exit 2
fi

is_elf() {
  [ "$(head -c 4 "$1" 2> /dev/null | od -An -tx1 | tr -d ' \n')" = 7f454c46 ]
}

failed=0 checked=0
check_file() {
  local file="$1" dynamic needed
  if ! dynamic=$(readelf -d --wide "$file" 2>&1); then
    echo "ERROR: readelf can't read ${file}: ${dynamic}" >&2
    failed=1
    return
  fi
  checked=$((checked + 1))
  needed=$(grep -Eo '\(NEEDED\).*\[lib(ssl|crypto)\.so[^]]*\]' <<< "$dynamic" | grep -Eo 'lib(ssl|crypto)\.so[^]]*' | paste -s -d, - || true)
  if [ -n "$needed" ]; then
    echo "ERROR: ${file} needs OpenSSL from the system: ${needed//,/, }" >&2
    failed=1
  fi
}

for path in "$@"; do
  if [ -d "$path" ]; then
    while IFS= read -r -d '' file; do
      if is_elf "$file"; then check_file "$file"; fi
    done < <(find "$path" -type f -print0)
  elif [ -e "$path" ]; then
    check_file "$path"
  else
    echo "ERROR: ${path} doesn't exist" >&2
    failed=1
  fi
done

if [ "$failed" != 0 ]; then
  exit 1
fi
echo "no system OpenSSL needed: ${checked} ELF file(s) in $*"
