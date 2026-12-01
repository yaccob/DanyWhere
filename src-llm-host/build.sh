#!/usr/bin/env bash
# Publishes danywhere-llm-host for one platform into a folder the app bundles as
# a whole, as <resources>/danywhere-llm-host/, where
# local_llm::engine::sharplight_locations looks: on macOS
# Contents/Resources/danywhere-llm-host/ (through bundle.macOS.files; not
# Contents/Helpers/, where codesign takes the JIT build's .NET assemblies for
# unsigned nested code), on Windows and Linux through
# src-tauri/tauri.windows.conf.json and tauri.linux.conf.json, which map
# src-tauri/llm-host/ there. The CI (.github/workflows/build.yml) and the local
# release and test builds call it.
#
#   src-llm-host/build.sh --rid <rid> --out <dir> [--publish jit|aot]
#                         [--sign <identity> [--hardened] [--identifier <id>]]
#
#   --rid         osx-arm64, win-x64, win-arm64, linux-x64, linux-arm64
#   --out         the folder to fill; it is emptied first
#   --publish     jit (self-contained + ReadyToRun) or aot (Native AOT); default:
#                 DANYWHERE_LLM_HOST_PUBLISH, else DanyWhereHostPublish in
#                 DanyWhere.LlmHost.csproj. Native AOT builds only for the
#                 system it runs on.
#   --sign        macOS: sign every Mach-O file in <dir> with this identity, the
#                 libraries first and the executable last (Tauri does not sign
#                 what bundle.macOS.files puts into the app)
#   --hardened    with the hardened runtime and a secure timestamp (Developer
#                 ID, notarization); the JIT build's executable then gets the
#                 entitlement allow-jit (Entitlements.jit.plist), an AOT build
#                 none
#   --identifier  the executable's signing identifier (default:
#                 danywhere-llm-host)
#
# Leaves out what DanyWhere never uses: createdump (.NET's crash dump writer)
# and debug symbols. Needs the .NET SDK of global.json: `dotnet` on PATH (as
# actions/setup-dotnet puts it there), else DOTNET_ROOT, else ~/.dotnet. Lines
# starting with PHASE mark progress; the last line printed is the folder.
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
rid=""
out=""
publish=${DANYWHERE_LLM_HOST_PUBLISH:-}
identity=""
hardened=false
identifier=danywhere-llm-host
while [ $# -gt 0 ]; do
  case "$1" in
    --rid) rid=${2:-}; shift 2 ;;
    --out) out=${2:-}; shift 2 ;;
    --publish) publish=${2:-}; shift 2 ;;
    --sign) identity=${2:-}; shift 2 ;;
    --hardened) hardened=true; shift ;;
    --identifier) identifier=${2:-}; shift 2 ;;
    *) echo "unknown argument: $1" >&2; exit 2 ;;
  esac
done
if [ -z "$rid" ] || [ -z "$out" ]; then
  echo "usage: $0 --rid <rid> --out <dir> [--publish jit|aot] [--sign <identity> [--hardened] [--identifier <id>]]" >&2
  exit 2
fi
case "$publish" in
  ""|jit|aot) ;;
  *) echo "--publish must be jit or aot, not $publish" >&2; exit 2 ;;
esac

if command -v dotnet >/dev/null 2>&1; then
  dotnet=$(command -v dotnet)
elif [ -n "${DOTNET_ROOT:-}" ] && [ -x "$DOTNET_ROOT/dotnet" ]; then
  dotnet="$DOTNET_ROOT/dotnet"
elif [ -x "$HOME/.dotnet/dotnet" ]; then
  dotnet="$HOME/.dotnet/dotnet"
else
  echo "No .NET SDK found (DOTNET_ROOT, PATH, ~/.dotnet)" >&2
  exit 1
fi
export DOTNET_CLI_TELEMETRY_OPTOUT=1 DOTNET_NOLOGO=1

mkdir -p "$out"
out=$(cd "$out" && pwd)
rm -rf "$out"
mkdir -p "$out"

echo "PHASE publish $rid ${publish:-csproj default} $(date +%T)" >&2
args=(publish DanyWhere.LlmHost.csproj -c Release -r "$rid" -o "$out" -v minimal)
if [ -n "$publish" ]; then
  args+=("-p:DanyWhereHostPublish=$publish")
fi
# From this folder, so that the SDK of global.json is used.
(cd "$here" && "$dotnet" "${args[@]}") >&2

# What was built: a JIT build carries the .NET runtime (coreclr), an AOT build
# does not.
if [ -n "$(find "$out" -maxdepth 1 \( -name 'libcoreclr.*' -o -name 'coreclr.dll' \) -print -quit)" ]; then
  built=jit
else
  built=aot
fi
if [ -n "$publish" ] && [ "$publish" != "$built" ]; then
  echo "Asked for a $publish build, but $out holds a $built build" >&2
  exit 1
fi
echo "PHASE built $built $(date +%T)" >&2

rm -rf "$out/createdump" "$out/createdump.exe"
find "$out" \( -name '*.dSYM' -o -name '*.dbg' -o -name '*.pdb' \) -prune -exec rm -rf {} +

if [ -n "$identity" ]; then
  if [ "$(uname -s)" != Darwin ]; then
    echo "--sign works on macOS only" >&2
    exit 2
  fi
  echo "PHASE sign $(date +%T)" >&2
  exe="$out/danywhere-llm-host"
  flags=(--force --sign "$identity")
  if $hardened; then
    flags+=(--options runtime --timestamp)
  fi
  # Libraries (and any other Mach-O file) first, the executable last: a
  # signature covers what it seals, so the inner parts come before it.
  find "$out" -type f ! -path "$exe" -print0 | while IFS= read -r -d '' file; do
    if file -b "$file" | grep '^Mach-O' >/dev/null; then
      codesign "${flags[@]}" "$file" >&2
    fi
  done
  exe_flags=("${flags[@]}" --identifier "$identifier")
  if $hardened && [ "$built" = jit ]; then
    exe_flags+=(--entitlements "$here/Entitlements.jit.plist")
  fi
  codesign "${exe_flags[@]}" "$exe" >&2
  find "$out" -type f -print0 | while IFS= read -r -d '' file; do
    if file -b "$file" | grep '^Mach-O' >/dev/null; then
      codesign --verify --strict "$file" >&2
    fi
  done
fi

echo "PHASE done $(du -sk "$out" | cut -f1) KiB, $(find "$out" -type f | wc -l | tr -d ' ') files $(date +%T)" >&2
echo "$out"
