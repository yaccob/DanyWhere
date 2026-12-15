#!/usr/bin/env bash
# What scripts/ci/linux-install-check.sh runs inside the container of one distribution, as root, on an image with
# nothing added:
#
#   linux-install-check-inside.sh --package <.deb, .rpm or .AppImage> --commit <commit> --identifier <the app's> --image <name>
#                                 [--binary danywhere] [--lib-dir DanyWhere]
#                                 [--speech <folder> --expect "<the words spoken>"] [--reports <folder>]
#
#   1. The package is installed the way README.md tells a user: `apt-get install ./<deb>`, `dnf install ./<rpm>`, or
#      `zypper install` where there is no dnf. A package that can't be installed ends the check.
#   2. Before anything else is installed, ldd looks at the program, at each library in the app's own folder and at the
#      helpers: a library that is "not found" now is one the package doesn't say it depends on.
#   3. Only then come the check's own tools (a display without a screen, Python, awk), and the program starts: --version
#      names the commit, --list-devices lists the compute devices of the speech helper, which the app has to find where
#      its package put it.
#   4. Each Sharplight helper the package brings gets the smoke test of the package audit.
#   5. With --speech, the installed app recognizes the recording (scripts/ci/app-transcribe-check.py).
#
# An AppImage goes the same way, with two differences. Nothing installs it: it is copied, made executable and unpacked
# (a container has no FUSE), and it starts as the file itself, told to unpack itself (APPIMAGE_EXTRACT_AND_RUN). And
# it declares no dependencies: before ldd looks, the check installs the libraries of a desktop that an AppImage takes
# from the system (DESKTOP_LIBRARIES below), and ldd looks with the AppImage's own libraries on the path. A library
# that is still not found is one that neither the AppImage nor a desktop brings; the files that ask for a newer C
# library than the system's are counted in one problem.
#
# Every step after the installation runs, whatever the one before it found. Exit code 0 when nothing was wrong; 1
# otherwise; 2 on bad input. For this script's test alone: INSTALL_CHECK_ROOT is a folder that stands for /, and
# INSTALL_CHECK_MANAGERS names the package managers the distribution has, in the place of what the path holds.
set -uo pipefail

here=$(cd "$(dirname "$0")" && pwd)
root=${INSTALL_CHECK_ROOT:-}

package=""
commit=""
identifier=""
image="this distribution"
binary=danywhere
lib_dir=DanyWhere
speech=""
expect=""
reports=""
while [ $# -gt 0 ]; do
  [ $# -ge 2 ] || {
    echo "error: $1 needs a value" >&2
    exit 2
  }
  case "$1" in
    --package) package=$2 ;;
    --commit) commit=$2 ;;
    --identifier) identifier=$2 ;;
    --image) image=$2 ;;
    --binary) binary=$2 ;;
    --lib-dir) lib_dir=$2 ;;
    --speech) speech=$2 ;;
    --expect) expect=$2 ;;
    --reports) reports=$2 ;;
    *)
      echo "error: unknown argument $1" >&2
      exit 2
      ;;
  esac
  shift 2
done
if [ -z "$package" ] || [ -z "$commit" ] || [ -z "$identifier" ]; then
  echo "error: --package, --commit and --identifier are required" >&2
  exit 2
fi

problems=0
problem() {
  echo "PROBLEM: $*"
  problems=$((problems + 1))
}
finish() {
  if [ "$problems" -eq 0 ]; then
    echo "$image: passed"
    exit 0
  fi
  echo "$image: FAILED, $problems problem(s), each above after PROBLEM:"
  exit 1
}
# Whether the distribution has this package manager. The machine that runs the test has one of its own in its path,
# which is not the distribution's: there INSTALL_CHECK_MANAGERS says which ones there are.
has() {
  if [ -n "${INSTALL_CHECK_MANAGERS+set}" ]; then
    case " $INSTALL_CHECK_MANAGERS " in
      *" $1 "*) return 0 ;;
    esac
    return 1
  fi
  command -v "$1" > /dev/null 2>&1
}

# 1. The package, with the distribution's own package manager.
manager=""
case "$package" in
  *.deb)
    kind=deb
    if has apt-get; then manager=apt-get; fi
    ;;
  *.rpm)
    kind=rpm
    if has dnf; then
      manager=dnf
    elif has zypper; then
      manager=zypper
    fi
    ;;
  *.AppImage)
    kind=appimage
    # Nothing installs an AppImage; the package manager is for what the check adds.
    if has apt-get; then
      manager=apt-get
    elif has dnf; then
      manager=dnf
    elif has zypper; then
      manager=zypper
    fi
    ;;
  *)
    echo "error: --package must be a .deb, an .rpm or an .AppImage: $package" >&2
    exit 2
    ;;
esac
if [ -z "$manager" ]; then
  problem "$image has no package manager for a $kind"
  finish
fi
if [ -r "$root/etc/os-release" ]; then
  sed -n 's/^PRETTY_NAME=//p' "$root/etc/os-release"
fi

install_package() {
  case "$manager" in
    apt-get) apt-get update && DEBIAN_FRONTEND=noninteractive apt-get install -y "$package" ;;
    dnf) dnf install -y "$package" ;;
    zypper) zypper --non-interactive install --allow-unsigned-rpm "$package" ;;
  esac
}
# What the check itself needs, never the app.
install_tools() {
  case "$manager" in
    apt-get) DEBIAN_FRONTEND=noninteractive apt-get install -y "$@" ;;
    dnf) dnf install -y "$@" ;;
    zypper) zypper --non-interactive install "$@" ;;
  esac
}

# What an AppImage takes from the system: the libraries of a desktop, which no AppImage brings. The list is what
# DanyWhere's AppImage was seen to take in the bare images of nine distributions; a library beyond it shows in step 2.
DESKTOP_LIBRARIES="libEGL.so.1 libGL.so.1 libX11-xcb.so.1 libX11.so.6 libasound.so.2 libdrm.so.2 libexpat.so.1
  libfontconfig.so.1 libfreetype.so.6 libfribidi.so.0 libgbm.so.1 libharfbuzz.so.0 libvulkan.so.1
  libwayland-client.so.0 libxcb.so.1 libcom_err.so.2 libgpg-error.so.0"
# The same for apt, which takes no library's name; the package of libasound comes apart (below).
DESKTOP_DEBS="libegl1 libgl1 libx11-xcb1 libx11-6 libdrm2 libexpat1 libfontconfig1 libfreetype6 libfribidi0 libgbm1
  libharfbuzz0b libvulkan1 libwayland-client0 libxcb1 libcom-err2 libgpg-error0"
desktop_libraries() {
  local name capabilities=()
  for name in $DESKTOP_LIBRARIES; do
    capabilities+=("$name()(64bit)")
  done
  case "$manager" in
    apt-get)
      apt-get update || return 1
      # libasound2 is called libasound2t64 since Debian 13 and Ubuntu 24.04; Ubuntu has two packages that provide
      # the old name there, and apt takes neither.
      # shellcheck disable=SC2086 # a list of package names
      DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends $DESKTOP_DEBS libasound2t64 ||
        DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends $DESKTOP_DEBS libasound2
      ;;
    dnf) dnf install -y --setopt=install_weak_deps=False "${capabilities[@]}" ;;
    zypper) zypper --non-interactive install --no-recommends "${capabilities[@]}" ;;
  esac
}
# Nothing installs an AppImage. A container has no FUSE, so the copy is unpacked for ldd and the helpers, and the
# program starts as the file itself, told to unpack itself.
unpack_appimage() {
  work="$root/tmp/install-check-appimage"
  rm -rf "$work"
  mkdir -p "$work" && cp "$root$package" "$work/" && chmod +x "$work/$(basename "$package")" &&
    (cd "$work" && "./$(basename "$package")" --appimage-extract > /dev/null)
}

library_path=""
lacking="the package doesn't bring"
if [ "$kind" = appimage ]; then
  if ! unpack_appimage; then
    problem "$(basename "$package") could not be unpacked"
    finish
  fi
  echo "$(basename "$package") unpacked: an AppImage is not installed"
  export APPIMAGE_EXTRACT_AND_RUN=1
  appdir="$work/squashfs-root"
  program="$work/$(basename "$package")"
  lib="$appdir/usr/lib/$lib_dir"
  files=("$appdir/usr/bin/$binary" "$appdir"/usr/lib/*.so*)
  library_path="$appdir/usr/lib"
  lacking="that neither the AppImage nor a desktop brings"
  if ! desktop_libraries; then
    problem "the libraries of a desktop could not be installed with $manager"
  fi
else
  if ! install_package; then
    problem "$(basename "$package") could not be installed with $manager"
    finish
  fi
  echo "$(basename "$package") installed with $manager"
  program="$root/usr/bin/$binary"
  lib="$root/usr/lib/$lib_dir"
  files=("$program")
fi

# 2. The libraries, while the system holds nothing but the package and what it asked for (for an AppImage: nothing
# but a desktop's libraries, and with the AppImage's own on the path).
if [ ! -x "$program" ]; then
  problem "$program is missing or not executable"
fi
looked_at=0
newer=0
first_newer=""
for file in "${files[@]}" "$lib"/*.so* \
  "$lib/danywhere-llm-host/danywhere-llm-host" "$lib"/danywhere-llm-host/*.so* \
  "$lib/danywhere-live-host/danywhere-live-host" "$lib"/danywhere-live-host/*.so*; do
  [ -f "$file" ] || continue
  looked_at=$((looked_at + 1))
  found=$(LD_LIBRARY_PATH=$library_path ldd "$file" 2>&1)
  if [ "$kind" = appimage ]; then
    # The loader's own words for a C library that is too old: one problem for all files, below.
    if printf '%s\n' "$found" | grep -q ': version .GLIBC_'; then
      newer=$((newer + 1))
      if [ -z "$first_newer" ]; then
        first_newer=$(printf '%s\n' "$found" | grep ': version .GLIBC_' | head -1 | sed 's/^[[:space:]]*//')
      fi
    fi
    found=$(printf '%s\n' "$found" | grep -v 'version .GLIBC_')
  fi
  missing=$(printf '%s\n' "$found" | grep "not found" | sed 's/^[[:space:]]*//; s/ => not found.*//' | tr '\n' ' ')
  if [ -n "$missing" ]; then
    problem "$file needs libraries $lacking: $missing"
  fi
done
if [ "$newer" -gt 0 ]; then
  problem "$newer file(s) of the AppImage need a newer C library than this system's; the first: $first_newer"
fi
echo "ldd looked at $looked_at files of the package"

# 3. The program starts. GTK wants a display even to say its version.
case "$manager" in
  apt-get) tools="xvfb python3 gawk diffutils findutils" ;;
  *) tools="xorg-x11-server-Xvfb python3 gawk diffutils findutils" ;;
esac
# awk, cmp and find are for the helpers' smoke tests: openSUSE Tumbleweed's image has no awk, and without cmp or find
# (Fedora 45, openSUSE Leap 16.0) those tests said that two copies of one library differ and that the helper's folder
# holds 0 bytes.
# shellcheck disable=SC2086 # a few package names
if ! install_tools $tools; then
  problem "the check's own tools ($tools) could not be installed"
fi
Xvfb :99 -screen 0 1280x800x24 -nolisten tcp > /dev/null 2>&1 &
display=$!
trap 'kill "$display" 2> /dev/null' EXIT
waited=0
while [ ! -e "$root/tmp/.X11-unix/X99" ] && [ "$waited" -lt 75 ]; do
  sleep 0.2
  waited=$((waited + 1))
done
export DISPLAY=:99
export DANYWHERE_NO_GTK_LAYER_SHELL=1

if version=$("$program" --version 2>&1); then
  case "$version" in
    *"(commit $commit)"*) echo "$binary --version names commit $commit" ;;
    *) problem "$binary --version does not name commit $commit: $version" ;;
  esac
else
  problem "$binary --version failed: $version"
fi
if devices=$("$program" --list-devices 2>&1); then
  echo "$devices"
  # Without the helper the app says so and ends with 0.
  case "$devices" in
    *"Speech helper compute devices:"*) ;;
    *)
      if [ -d "$lib/danywhere-live-host" ]; then
        problem "$binary doesn't find the speech helper its package brings: $devices"
      fi
      ;;
  esac
else
  problem "$binary --list-devices failed: $devices"
fi

# 4. The helpers, as the package audit asks them.
if [ -d "$lib/danywhere-llm-host" ]; then
  if ! "$lib/danywhere-llm-host/danywhere-llm-host" --version; then
    problem "danywhere-llm-host --version failed"
  fi
  if ! bash "$here/llm-host-recommend-smoke.sh" "$lib/danywhere-llm-host/danywhere-llm-host" "$image"; then
    problem "danywhere-llm-host's smoke test failed"
  fi
fi
if [ -d "$lib/danywhere-live-host" ]; then
  if ! bash "$here/live-host-info-smoke.sh" "$lib/danywhere-live-host" "$image"; then
    problem "danywhere-live-host's smoke test failed"
  fi
fi

# 5. The installed app recognizes a recording.
if [ -n "$speech" ]; then
  arguments=(--app "$program" --wav "$speech/jfk.wav"
    --model-file "$speech/nemotron-3.5-asr-streaming-0.6b-Q8_0.gguf"
    --models-dir "${XDG_DATA_HOME:-$HOME/.local/share}/$identifier/models"
    --expect "$expect" --label "$image, the app out of the $kind")
  if [ -n "$reports" ]; then
    arguments+=(--report "$reports/$(printf '%s' "$image" | tr -c 'A-Za-z0-9' '-')-$kind-app.json")
  fi
  if ! python3 "$here/app-transcribe-check.py" "${arguments[@]}"; then
    problem "the app's transcription check failed"
  fi
fi

finish
