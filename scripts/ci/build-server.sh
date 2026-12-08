#!/usr/bin/env bash
# Builds the program danywhere-server (src-tauri/crates/danywhere-server) for a package and puts it, alone, into a
# folder the package takes it from. Then starts it once (scripts/ci/server-smoke.sh). .github/workflows/build.yml
# calls it for every package that carries the program: on Windows and Linux with src-tauri/server as the folder, whose
# content tauri.windows.conf.json and tauri.linux.conf.json put into the resource folder itself; on a Mac with Apple
# silicon with a folder of its own, from which the build adds the file as Contents/Resources/danywhere-server through
# bundle.macOS.files. A local release build for macOS calls it the same way.
#
#   scripts/ci/build-server.sh <target triple> <out dir>
#
#   PROFILE=release|debug   cargo's profile (default: release)
#   SERVER_TARGET_DIR       cargo's target directory for this build (default: src-tauri/target/server)
#
# Only the server and what it needs is built (-p), with the features the server asks for: no Tauri, and
# transcribe-cpp without a GPU backend. That builds more than ends up in the program. What the program of the Build
# Test of 2026-12-08 (run 48085154917) needs, as scripts/ci/server-smoke.sh printed it:
#   Linux, x64 and ARM (ldd): libssl, libcrypto, libm, libgcc_s and libc, and no C++ runtime; so the linker left
#     transcribe-cpp out, which the server does not call. libssl and libcrypto come from the system for the deb and
#     the rpm, which ask for them, and from the image for the AppImage, over the program's run path.
#   macOS, Apple silicon (otool -L): system libraries only, among them libc++ and Accelerate; so some C++ is in it
#     there. What exactly was not looked at.
#   Windows: not looked at. The audit reads no imports; the program lies beside the app's, where the VC++ runtime is.
#
# A target directory of its own, out of caution: the Linux pre-build in build.yml takes the newest transcribe-cpp
# build it finds in the app's target directory for the app's, and this build makes a second one. Whether that second
# one would be found there was never tried. The target triple is handed to cargo only where it is not the
# toolchain's own, which keeps the paths short on Windows.
#
# macOS only, since Tauri does not sign what bundle.macOS.files puts into the app:
#   SIGN_IDENTITY    sign the program with this identity ("-" signs ad hoc), before it is started
#   SIGN_IDENTIFIER  its signing identifier (default: danywhere-server)
#   SIGN_HARDENED=1  with the hardened runtime and a secure timestamp (Developer ID, notarization). No entitlements:
#                    the program needs none.
set -euo pipefail

target=${1:?target triple}
out=${2:?output directory}
root="$(cd "$(dirname "$0")/../.." && pwd)"
profile=${PROFILE:-release}

# cargo on Windows wants Windows paths; Git Bash hands out /d/… ones.
native() { if command -v cygpath > /dev/null 2>&1; then cygpath -m "$1"; else printf '%s\n' "$1"; fi; }
sha256() {
  if command -v sha256sum > /dev/null 2>&1; then sha256sum < "$1" | cut -d' ' -f1; else shasum -a 256 < "$1" | cut -d' ' -f1; fi
}

if [ -n "${SIGN_IDENTITY:-}" ] && [ "$(uname -s)" != Darwin ]; then
  echo "SIGN_IDENTITY works on macOS only" >&2
  exit 2
fi
case "$profile" in
  release) profile_args=(--release) ;;
  debug) profile_args=() ;;
  *)
    echo "PROFILE must be release or debug, not $profile" >&2
    exit 2
    ;;
esac

# Relative to src-tauri/ by default: no path for Git Bash to rewrite.
if [ -n "${SERVER_TARGET_DIR:-}" ]; then
  target_dir=$(native "$SERVER_TARGET_DIR")
else
  target_dir=target/server
fi
host=$(rustc -vV | sed -n 's/^host: //p')
if [ "$target" = "$host" ]; then
  target_args=()
  built_in="$target_dir/$profile"
else
  target_args=(--target "$target")
  built_in="$target_dir/$target/$profile"
fi

# The C and C++ parts are built for the macOS the Rust parts are built for (11.0, the first one for Apple silicon),
# not for the SDK's own, as cmake would choose by itself.
if [ "$(uname -s)" = Darwin ] && [ -z "${MACOSX_DEPLOYMENT_TARGET:-}" ]; then
  export MACOSX_DEPLOYMENT_TARGET=11.0
fi

# Windows: a diagnosis for the step's comment in .github/workflows/build.yml, where it was concluded, not seen, that
# Git Bash rewrites CL=/EHsc on its way to the compiler. Three lines say what a Windows program started from here
# gets: a value like that one in a variable of this script's own, without and with Git Bash told to leave it alone
# (MSYS2_ENV_CONV_EXCL), and CL itself as the build below gets it (unset, cmd prints %CL%). The first two answer
# the question on any Windows runner, whether CL is set there or not. Never fails the build.
if command -v cygpath > /dev/null 2>&1; then
  MSYS2_ENV_CONV_EXCL='' DANYWHERE_MSYS_PROBE=/EHsc cmd //c "echo a value /EHsc, as a Windows program gets it: %DANYWHERE_MSYS_PROBE%" ||
    echo "a value /EHsc, as a Windows program gets it: could not be shown"
  MSYS2_ENV_CONV_EXCL=DANYWHERE_MSYS_PROBE DANYWHERE_MSYS_PROBE=/EHsc cmd //c "echo the same with MSYS2_ENV_CONV_EXCL naming it: %DANYWHERE_MSYS_PROBE%" ||
    echo "the same with MSYS2_ENV_CONV_EXCL naming it: could not be shown"
  cmd //c "echo CL as the build gets it: %CL%" || echo "CL as the build gets it: could not be shown"
fi

version=$(grep -o '"version": "[^"]*"' "$root/src-tauri/tauri.conf.json" | head -n 1 | cut -d'"' -f4)
started=$SECONDS
(
  cd "$root/src-tauri"
  cargo build ${profile_args[@]+"${profile_args[@]}"} --locked -p danywhere-server --bin danywhere-server \
    ${target_args[@]+"${target_args[@]}"} --target-dir "$target_dir"
  program="$built_in/danywhere-server"
  [ -f "$program.exe" ] && program="$program.exe"
  [ -f "$program" ] || {
    echo "cargo built no $program" >&2
    exit 1
  }
  rm -rf "$out"
  mkdir -p "$out"
  cp "$program" "$out/"
)
program="$out/danywhere-server"
[ -f "$program.exe" ] && program="$program.exe"
echo "danywhere-server $version for $target ($profile): built in $((SECONDS - started)) s"

# macOS: the program gets its signature here, before the app is built around it.
if [ -n "${SIGN_IDENTITY:-}" ]; then
  flags=(--force --sign "$SIGN_IDENTITY" --identifier "${SIGN_IDENTIFIER:-danywhere-server}")
  hardened=""
  if [ "${SIGN_HARDENED:-0}" = 1 ]; then
    flags+=(--options runtime --timestamp)
    hardened=", hardened runtime and timestamp"
  fi
  codesign "${flags[@]}" "$program"
  codesign --verify --strict "$program"
  echo "signed as ${SIGN_IDENTIFIER:-danywhere-server}$hardened"
fi

echo "file $(basename "$program") $(wc -c < "$program" | tr -d ' ') bytes sha256=$(sha256 "$program")"
bash "$root/scripts/ci/server-smoke.sh" "$program" "built" "$version"
