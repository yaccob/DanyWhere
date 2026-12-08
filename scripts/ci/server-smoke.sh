#!/usr/bin/env bash
# Starts the program danywhere-server from where a build or a package put it, and says what it is. The package audits
# in .github/workflows/build.yml call it for Linux, scripts/ci/macos-helper-audit.sh for the app on a Mac, and
# scripts/ci/build-server.sh right after the build (the Windows audit checks the same in PowerShell).
#
#   scripts/ci/server-smoke.sh <program> <label> <version>
#
# The program must be a file that may be run, name <version> with --version (the app's version: a package never
# carries a server of another release), and do nothing by itself: without arguments it only says how it is called,
# and asked to listen without a configuration it refuses. Nothing here opens a port, loads a model or reads a key.
# On Linux and macOS the libraries it needs are listed, and on Linux each must be found.
set -euo pipefail

program=${1:?the program}
label=${2:?a label for the lines}
version=${3:?the version it must name}

fail() {
  echo "ERROR: $label danywhere-server: $*" >&2
  exit 1
}

[ -f "$program" ] || fail "$program is missing"
[ -x "$program" ] || fail "$program may not be run"
bytes=$(wc -c < "$program" | tr -d ' ')

named=$("$program" --version) || fail "--version failed"
[ "$named" = "danywhere-server $version" ] || fail "--version says '$named', expected 'danywhere-server $version'"

usage=$("$program") || fail "ended with an error when called without arguments"
case "$usage" in
  usage:*) ;;
  *) fail "called without arguments it does not say how it is called: $usage" ;;
esac

code=0
"$program" --listen 127.0.0.1:0 > /dev/null 2>&1 || code=$?
[ "$code" = 2 ] || fail "--listen without --config ended with $code, expected 2: it must not serve without a configuration"

echo "$label danywhere-server: $bytes bytes, '$named'; without arguments it names its usage, without a configuration it does not listen"

case "$(uname -s)" in
  Linux)
    needed=$(ldd "$program" 2>&1) || fail "ldd failed: $needed"
    echo "$needed" | sed "s|^[[:space:]]*|$label danywhere-server needs: |"
    if echo "$needed" | grep 'not found' > /dev/null; then
      fail "a library it needs is not found (see above)"
    fi
    ;;
  Darwin)
    otool -L "$program" | tail -n +2 | sed "s|^[[:space:]]*|$label danywhere-server needs: |"
    ;;
esac
