#!/usr/bin/env bash
# Builds one debug package of this commit as `version`, for the update try-out (.github/workflows/update-try.yml,
# scripts/update-try-run.ts), and copies it into `out`:
#
#   update-try-build.sh <version> <bundles> <out>
#
# <bundles> is what `tauri build --bundles` takes (appimage,deb | app | nsis | nsis,msi). The version comes from a
# configuration of one line beside tauri.conf.json, so the two builds of a run differ in it alone and the second build
# compiles only the app crate again. The configuration also turns the updater's artifacts off: Tauri makes them only
# with our key, which this build never has; scripts/update-try.ts signs the package with a key made in the run.
#
# A debug build, since only a debug build opens the try-out's door and reads the try-out's address and key
# (src-tauri/src/app_ports/update_install.rs, `try_out` and `drive`); without debug information, which would make
# every package several hundred megabytes larger. macOS: the bundle is packed as the updater takes it,
# DanyWhere_<version>_<arch>.app.tar.gz, as BUILD.md says for a try by hand.
set -euo pipefail

if [ "$#" -ne 3 ]; then
  echo "Usage: update-try-build.sh <version> <bundles> <out>" >&2
  exit 2
fi
version="$1"
bundles="$2"
out="$3"
root="$(cd "$(dirname "$0")/../.." && pwd)"
mkdir -p "$out"

config="$(mktemp -d)/update-try.conf.json"
printf '{"version":"%s","bundle":{"createUpdaterArtifacts":false}}\n' "$version" > "$config"

export CARGO_PROFILE_DEV_DEBUG=0
cd "$root"
# The build's own output goes to a file beside the packages; only its end is
# printed, where it fails, so the step's log stays short.
log="$out/build-$version.log"
if ! bun run tauri build --debug --bundles "$bundles" --config "$config" -- --locked > "$log" 2>&1; then
  echo "ERROR: the build of $version failed; the end of its log:" >&2
  tail -60 "$log" >&2
  exit 1
fi
grep -E "^ *(Finished|Bundling|Built application at)" "$log" || true

bundle="$root/src-tauri/target/debug/bundle"
found=0
for kind in ${bundles//,/ }; do
  case "$kind" in
    appimage) pattern="appimage/DanyWhere_${version}_*.AppImage" ;;
    deb) pattern="deb/DanyWhere_${version}_*.deb" ;;
    nsis) pattern="nsis/DanyWhere_${version}_*-setup.exe" ;;
    msi) pattern="msi/DanyWhere_${version}_*.msi" ;;
    app)
      case "$(uname -m)" in
        arm64 | aarch64) arch="aarch64" ;;
        *) arch="x64" ;;
      esac
      tar -czf "$out/DanyWhere_${version}_${arch}.app.tar.gz" -C "$bundle/macos" DanyWhere.app
      echo "packed $out/DanyWhere_${version}_${arch}.app.tar.gz"
      found=$((found + 1))
      continue
      ;;
    *)
      echo "ERROR: no package kind $kind" >&2
      exit 2
      ;;
  esac
  mapfile -t matches < <(compgen -G "$bundle/$pattern" || true)
  if [ "${#matches[@]}" -ne 1 ]; then
    echo "ERROR: expected one $pattern, found: ${matches[*]}" >&2
    exit 1
  fi
  # An update through an MSI that may restart Windows would take the machine with it.
  if [ "$kind" = msi ]; then bun scripts/ci/msi-never-restarts-check.ts "${matches[0]}"; fi
  cp "${matches[0]}" "$out/"
  echo "copied ${matches[0]}"
  found=$((found + 1))
done
ls -l "$out"
[ "$found" -gt 0 ]
