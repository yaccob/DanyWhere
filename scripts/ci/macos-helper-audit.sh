#!/usr/bin/env bash
# Audit of the Sharplight helpers inside a macOS app bundle, as the Linux and Windows package audits in
# .github/workflows/build.yml check theirs: danywhere-llm-host (the local post-processing model) and
# danywhere-live-host (the live preview beside any speech model). The workflow's macOS jobs run it on the app the
# build made.
#
#   macos-helper-audit.sh <app bundle> <app id> [<signing identity>]
#
#   LLM_HOST=true|false       whether the build put danywhere-llm-host into the app
#   LIVE_HOST=true|false      the same for danywhere-live-host
#   SERVER=true|false         the same for the program danywhere-server (audit_server below)
#   INPUT_METHOD=true|false   the same for DanyWhere's input method ("<product> Input.app")
#
# Both helpers get into the app as folders through bundle.macOS.files, each from a --config of its own, and Tauri
# does not sign what comes in that way. So for each helper the build put in:
#   - its folder is Contents/Resources/<name>/, where the app looks, with the executable inside and no debug symbols;
#   - every Mach-O file in it has a valid signature of its own. With a signing identity (a build that signs): from
#     that identity, with the hardened runtime and a secure timestamp, which notarization asks of every executable.
#     Without one: ad hoc;
#   - the executable's identifier is <app id>.llm-host or <app id>.live-host, and a Native AOT build has no
#     entitlements;
#   - it starts from the bundle: danywhere-llm-host --version, danywhere-live-host --info through
#     live-host-info-smoke.sh, which also compares the Sharplight build with src-live-host/sharplight.lock.
# A helper the build did not put in (an Intel Mac gets none) must not be in the app either.
#
# The input method (src-tauri/macos/input-method/) comes in the same way, through a third --config, as the bundle
# Contents/Helpers/<product> Input.app, on both architectures. It is nested code with a signature of its own, which the
# app checks before it talks to it: the bundle is there, its identifier is <app id>.inputmethod.DanyWhere, its program
# runs on both architectures, and its signature is valid, from the identity with the hardened runtime and a timestamp
# when the build signs, else ad hoc.
#
# The lists of common words (src-tauri/resources/common-words/, which the bundle takes with resources/**/*) must lie in
# Contents/Resources/resources/common-words as the source tree has them (common-words-check.sh).
#
# Last, the app's own signature must hold with all of it inside.
set -euo pipefail

if [ $# -lt 2 ] || [ $# -gt 3 ]; then
  echo "usage: $0 <app bundle> <app id> [<signing identity>]" >&2
  exit 2
fi
app=$1
app_id=$2
identity=${3:-}
here="$(cd "$(dirname "$0")" && pwd)"
resources="$app/Contents/Resources"

fail() {
  echo "ERROR: $*" >&2
  exit 1
}

[ -d "$resources" ] || fail "$app is no app bundle: no Contents/Resources"

# audit_helper <name> <identifier suffix> <true|false: the build put it in>
audit_helper() {
  local name=$1 suffix=$2 built=$3
  local dir="$resources/$name"
  local exe="$dir/$name"
  if [ "$built" != true ]; then
    [ ! -e "$dir" ] || fail "$name is in the app, but this build made none: $dir"
    echo "$name: not in this build, and not in the app"
    return 0
  fi
  [ -d "$dir" ] || fail "$name is missing in the app: no $dir"
  [ -x "$exe" ] || fail "$exe is missing or not executable"
  local symbols
  symbols=$(find "$dir" \( -name '*.dSYM' -o -name '*.dbg' -o -name '*.pdb' \) -print -quit)
  [ -z "$symbols" ] || fail "$name carries debug symbols: $symbols"

  local count=0 file details
  while IFS= read -r file; do
    file -b "$file" | grep '^Mach-O' > /dev/null || continue
    codesign --verify --strict "$file" || fail "$file: invalid signature"
    details=$(codesign -dvv "$file" 2>&1)
    if [ -n "$identity" ]; then
      echo "$details" | grep -F "Authority=$identity" > /dev/null || fail "$file is not signed with $identity"
      echo "$details" | grep 'flags=.*runtime' > /dev/null || fail "$file lacks the hardened runtime"
      echo "$details" | grep '^Timestamp=' > /dev/null || fail "$file has no secure timestamp"
    else
      echo "$details" | grep '^Signature=adhoc$' > /dev/null || fail "$file is not signed ad hoc, as a build without an identity signs"
    fi
    echo "$name: ${file#"$dir"/} $(echo "$details" | sed -n -e 's/^Identifier=//p' -e 's/^CodeDirectory .*\(flags=[^ ]*\).*/\1/p' | tr '\n' ' ')"
    count=$((count + 1))
  done < <(find "$dir" -type f | LC_ALL=C sort)

  codesign -dv "$exe" 2>&1 | grep "^Identifier=$app_id.$suffix\$" > /dev/null ||
    fail "$exe: its identifier is not $app_id.$suffix"
  # A JIT build of danywhere-llm-host (the .NET runtime inside) gets the entitlement allow-jit with the hardened
  # runtime; a Native AOT build has none.
  if [ ! -e "$dir/libcoreclr.dylib" ]; then
    if codesign -d --entitlements - --xml "$exe" 2> /dev/null | grep '<key>' > /dev/null; then
      fail "$exe (Native AOT) has entitlements it does not need"
    fi
  fi
  local how="ad hoc"
  [ -z "$identity" ] || how="by $identity, hardened, with a timestamp"
  echo "$name: Contents/Resources/$name/, $count Mach-O files, each signed $how"
}

# The program danywhere-server (src-tauri/crates/danywhere-server) comes in through a --config of its own too, as the
# one file Contents/Resources/danywhere-server, and Tauri does not sign it either. So, in a build that put it in: the
# file is a Mach-O program that may be run, with a valid signature of its own (from the identity, with the hardened
# runtime and a secure timestamp, when the build signs; else ad hoc), the identifier <app id>.server and no
# entitlements. A build that made none (an Intel Mac's) must not hold it.
#
# audit_server <true|false: the build put it in>
audit_server() {
  local built=$1
  local exe="$resources/danywhere-server"
  if [ "$built" != true ]; then
    [ ! -e "$exe" ] || fail "danywhere-server is in the app, but this build made none: $exe"
    echo "danywhere-server: not in this build, and not in the app"
    return 0
  fi
  [ -f "$exe" ] || fail "danywhere-server is missing in the app: no file $exe"
  [ -x "$exe" ] || fail "$exe may not be run"
  file -b "$exe" | grep '^Mach-O' > /dev/null || fail "$exe is no Mach-O program"
  codesign --verify --strict "$exe" || fail "$exe: invalid signature"
  local details how="ad hoc"
  details=$(codesign -dvv "$exe" 2>&1)
  if [ -n "$identity" ]; then
    echo "$details" | grep -F "Authority=$identity" > /dev/null || fail "$exe is not signed with $identity"
    echo "$details" | grep 'flags=.*runtime' > /dev/null || fail "$exe lacks the hardened runtime"
    echo "$details" | grep '^Timestamp=' > /dev/null || fail "$exe has no secure timestamp"
    how="by $identity, hardened, with a timestamp"
  else
    echo "$details" | grep '^Signature=adhoc$' > /dev/null ||
      fail "$exe is not signed ad hoc, as a build without an identity signs"
  fi
  echo "$details" | grep "^Identifier=$app_id.server\$" > /dev/null || fail "$exe: its identifier is not $app_id.server"
  if codesign -d --entitlements - --xml "$exe" 2> /dev/null | grep '<key>' > /dev/null; then
    fail "$exe has entitlements it does not need"
  fi
  echo "danywhere-server: Contents/Resources/danywhere-server, signed $how"
}

# audit_input_method <true|false: the build put it in>
audit_input_method() {
  local built=$1
  local product nested details exe archs arch
  product=$(basename "$app" .app)
  nested="$app/Contents/Helpers/$product Input.app"
  if [ "$built" != true ]; then
    [ ! -e "$nested" ] || fail "the input method is in the app, but this build made none: $nested"
    echo "input method: not in this build, and not in the app"
    return 0
  fi
  [ -d "$nested" ] || fail "the input method is missing in the app: no $nested"
  exe="$nested/Contents/MacOS/DanyWhereInput"
  [ -x "$exe" ] || fail "$exe is missing or not executable"
  archs=$(lipo -archs "$exe")
  for arch in arm64 x86_64; do
    case " $archs " in
      *" $arch "*) ;;
      *) fail "$exe does not run on $arch: it has $archs" ;;
    esac
  done
  codesign --verify --strict "$nested" || fail "$nested: invalid signature"
  details=$(codesign -dvv "$nested" 2>&1)
  echo "$details" | grep "^Identifier=$app_id.inputmethod.DanyWhere\$" > /dev/null ||
    fail "$nested: its identifier is not $app_id.inputmethod.DanyWhere"
  local how="ad hoc"
  if [ -n "$identity" ]; then
    echo "$details" | grep -F "Authority=$identity" > /dev/null || fail "$nested is not signed with $identity"
    echo "$details" | grep 'flags=.*runtime' > /dev/null || fail "$nested lacks the hardened runtime"
    echo "$details" | grep '^Timestamp=' > /dev/null || fail "$nested has no secure timestamp"
    how="by $identity, hardened, with a timestamp"
  else
    echo "$details" | grep '^Signature=adhoc$' > /dev/null ||
      fail "$nested is not signed ad hoc, as a build without an identity signs"
  fi
  echo "input method: Contents/Helpers/$product Input.app, $archs, signed $how"
}

audit_helper danywhere-llm-host llm-host "${LLM_HOST:-false}"
audit_helper danywhere-live-host live-host "${LIVE_HOST:-false}"
audit_server "${SERVER:-false}"
audit_input_method "${INPUT_METHOD:-false}"

# The lists of common words lie in Contents/Resources/resources/common-words, as the source tree has them: the app and
# danywhere-server (Contents/Resources) read them there at run time.
bash "$here/common-words-check.sh" "$resources/resources/common-words" "app"

# The helpers are sealed into the app's signature as resources, the input method as nested code: it must hold with
# them inside.
codesign --verify --deep --strict "$app" || fail "$app: its signature does not hold"
echo "the app's signature holds with what is inside"

if [ "${LLM_HOST:-false}" = true ]; then
  "$resources/danywhere-llm-host/danywhere-llm-host" --version
  echo "danywhere-llm-host --version from the app passed"
fi
if [ "${LIVE_HOST:-false}" = true ]; then
  bash "$here/live-host-info-smoke.sh" "$resources/danywhere-live-host" "app"
fi
# The server starts from the bundle and names the app's version; it serves nothing by itself (server-smoke.sh).
if [ "${SERVER:-false}" = true ]; then
  app_version=$(/usr/libexec/PlistBuddy -c 'Print :CFBundleShortVersionString' "$app/Contents/Info.plist")
  bash "$here/server-smoke.sh" "$resources/danywhere-server" "app" "$app_version"
fi
