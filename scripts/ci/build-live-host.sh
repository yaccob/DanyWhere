#!/usr/bin/env bash
# Builds danywhere-live-host (src-live-host/) as Native AOT against the Sharplight packages of a local feed
# (scripts/ci/sharplight-feed.sh) into a folder the app bundles as a whole, as <resources>/danywhere-live-host/, where
# app_managers::live_host_locations looks. Then starts it once with --info. .github/workflows/build.yml calls it for
# every package that carries the helper: on Windows and Linux with src-tauri/live-host as the folder, which
# tauri.windows.conf.json and tauri.linux.conf.json map there; on a Mac with Apple silicon with a folder of its own,
# which the build adds as Contents/Resources/danywhere-live-host/ through bundle.macOS.files. A local release build for
# macOS calls it the same way.
#
#   scripts/ci/build-live-host.sh <rid> <feed dir> <sharplight version> <out dir>
#
# Sharplight's packages come from the feed only, everything else (the shader compiler, the AOT compiler, Microsoft's
# packages) from nuget.org only: the nuget.config written here maps each package to one source. The folder is emptied
# first and ends up without debug symbols. With REPORT set, appends seconds, the files with their sizes and checksums,
# and the helper's --info line to that file.
#
# macOS only, since Tauri does not sign what bundle.macOS.files puts into the app:
#   SIGN_IDENTITY    sign every Mach-O file of the folder with this identity ("-" signs ad hoc), the libraries first
#                    and the executable last, before the helper is started
#   SIGN_IDENTIFIER  the executable's signing identifier (default: danywhere-live-host)
#   SIGN_HARDENED=1  with the hardened runtime and a secure timestamp (Developer ID, notarization). No entitlements:
#                    a Native AOT program needs none.
#
# Needs the .NET SDK of src-live-host/global.json: `dotnet` on PATH (as actions/setup-dotnet puts it there), else
# DOTNET_ROOT, else ~/.dotnet.
set -euo pipefail

rid=${1:?runtime identifier}
feed=${2:?feed directory}
version=${3:?Sharplight version of the feed}
out=${4:?output directory}
root="$(cd "$(dirname "$0")/../.." && pwd)"
report=${REPORT:-/dev/null}

# dotnet on Windows wants Windows paths, also inside the nuget.config; Git Bash hands out /d/… ones.
native() { if command -v cygpath > /dev/null 2>&1; then cygpath -m "$1"; else printf '%s\n' "$1"; fi; }
# From standard input: given a file name with a backslash (a Windows path), sha256sum puts a backslash before the checksum.
sha256() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum < "$1" | cut -d' ' -f1; else shasum -a 256 < "$1" | cut -d' ' -f1; fi
}

if ! command -v dotnet > /dev/null 2>&1; then
  for sdk in "${DOTNET_ROOT:-}" "$HOME/.dotnet"; do
    if [ -n "$sdk" ] && [ -x "$sdk/dotnet" ]; then
      export DOTNET_ROOT="$sdk" PATH="$sdk:$PATH"
      break
    fi
  done
fi
command -v dotnet > /dev/null 2>&1 || {
  echo "No .NET SDK found (PATH, DOTNET_ROOT, ~/.dotnet)" >&2
  exit 1
}
if [ -n "${SIGN_IDENTITY:-}" ] && [ "$(uname -s)" != Darwin ]; then
  echo "SIGN_IDENTITY works on macOS only" >&2
  exit 2
fi

project=$(native "$root/src-live-host/DanyWhere.LiveHost.csproj")
work=$(mktemp -d)
config="$work/nuget.config"
cat > "$config" << EOF
<?xml version="1.0" encoding="utf-8"?>
<configuration>
  <packageSources>
    <clear />
    <add key="nuget.org" value="https://api.nuget.org/v3/index.json" />
    <add key="sharplight" value="$(native "$feed")" />
  </packageSources>
  <packageSourceMapping>
    <packageSource key="sharplight">
      <package pattern="Sharplight" />
      <package pattern="Sharplight.*" />
    </packageSource>
    <packageSource key="nuget.org">
      <package pattern="*" />
    </packageSource>
  </packageSourceMapping>
</configuration>
EOF

started=$SECONDS
dotnet restore "$project" --configfile "$(native "$config")" -r "$rid" "-p:SharplightVersion=$version"
restored=$((SECONDS - started))
rm -rf "$out"
dotnet publish "$project" -c Release -r "$rid" --no-restore -o "$(native "$out")" --nologo "-p:SharplightVersion=$version"
published=$((SECONDS - started - restored))
echo "helper $rid against $version: restore $restored s, publish $published s" | tee -a "$report"

# Every package the helper was built from, by name and version: what licenses/config.json has to cover.
assets="$root/src-live-host/obj/project.assets.json"
if [ -f "$assets" ]; then
  { grep -oE '"[A-Za-z0-9_.-]+/[0-9][A-Za-z0-9_.+-]*": *\{' "$assets" || true; } |
    cut -d'"' -f2 | LC_ALL=C sort -u | sed 's/^/package /' | tee -a "$report"
fi

# No package carries debug symbols (as src-llm-host/build.sh leaves them out).
find "$out" \( -name '*.dSYM' -o -name '*.dbg' -o -name '*.pdb' \) -prune -exec rm -rf {} +

# macOS: every Mach-O file gets its signature here, before the app is built around the folder. Libraries (and any
# other Mach-O file) first, the executable last, as src-llm-host/build.sh signs the other helper.
if [ -n "${SIGN_IDENTITY:-}" ]; then
  program="$out/danywhere-live-host"
  flags=(--force --sign "$SIGN_IDENTITY")
  if [ "${SIGN_HARDENED:-0}" = 1 ]; then
    flags+=(--options runtime --timestamp)
  fi
  signed=0
  while IFS= read -r file; do
    [ "$file" != "$program" ] || continue
    if file -b "$file" | grep '^Mach-O' > /dev/null; then
      codesign "${flags[@]}" "$file"
      signed=$((signed + 1))
    fi
  done < <(find "$out" -type f | LC_ALL=C sort)
  codesign "${flags[@]}" --identifier "${SIGN_IDENTIFIER:-danywhere-live-host}" "$program"
  signed=$((signed + 1))
  while IFS= read -r file; do
    if file -b "$file" | grep '^Mach-O' > /dev/null; then
      codesign --verify --strict "$file"
    fi
  done < <(find "$out" -type f | LC_ALL=C sort)
  hardened=""
  [ "${SIGN_HARDENED:-0}" != 1 ] || hardened=", hardened runtime and timestamp"
  echo "signed $signed Mach-O files as ${SIGN_IDENTIFIER:-danywhere-live-host}$hardened" | tee -a "$report"
fi

shipped=0
while IFS= read -r file; do
  bytes=$(wc -c < "$file" | tr -d ' ')
  shipped=$((shipped + bytes))
  echo "file ${file#"$out"/} $bytes bytes sha256=$(sha256 "$file")" | tee -a "$report"
done < <(find "$out" -type f | LC_ALL=C sort)
echo "shipped $shipped bytes" | tee -a "$report"

# Milliseconds since the epoch: bash 5 has them, the bash 3.2 of macOS asks perl.
now_ms() {
  if [ -n "${EPOCHREALTIME:-}" ]; then
    local t=${EPOCHREALTIME/[.,]/}
    echo $((t / 1000))
  else
    perl -MTime::HiRes=time -e 'printf "%d\n", time * 1000'
  fi
}

# The very first start on this system, then a second one: what starting the program and listing the devices costs.
exe="$out/danywhere-live-host"
[ -f "$exe.exe" ] && exe="$exe.exe"
t0=$(now_ms)
info=$("$exe" --info)
t1=$(now_ms)
"$exe" --info > /dev/null
t2=$(now_ms)
echo "start: first --info $((t1 - t0)) ms, second $((t2 - t1)) ms" | tee -a "$report"
echo "$info" | tee -a "$report"

# The helper names the Sharplight build it was compiled with, which ends in the commit the lock file pins.
commit=$(awk '$1 == "commit" { print $2 }' "$root/src-live-host/sharplight.lock")
case "$info" in
  *"\"sharplight\":\""*"+${commit:0:10}\""*) ;;
  *)
    echo "--info does not name a Sharplight build of commit ${commit:0:10}, which src-live-host/sharplight.lock pins" >&2
    exit 1
    ;;
esac
