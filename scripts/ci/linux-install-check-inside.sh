#!/usr/bin/env bash
# What scripts/ci/linux-install-check.sh runs inside the container of one distribution, as root, on an image with
# nothing added:
#
#   linux-install-check-inside.sh --package <.deb or .rpm> --commit <commit> --identifier <the app's> --image <name>
#                                 [--binary danywhere] [--lib-dir DanyWhere]
#                                 [--speech <folder> --expect "<the words spoken>"] [--reports <folder>]
#
#   1. The package is installed the way README.md tells a user: `apt-get install ./<deb>`, `dnf install ./<rpm>`, or
#      `zypper install` where there is no dnf. A package that can't be installed ends the check.
#   2. Before anything else is installed, ldd looks at the program, at each library in the app's own folder and at the
#      helpers: a library that is "not found" now is one the package doesn't say it depends on.
#   3. Only then come the check's own tools (a display without a screen, Python, awk), and the program starts: --version
#      names the commit, --list-devices lists the compute devices.
#   4. Each Sharplight helper the package brings gets the smoke test of the package audit.
#   5. With --speech, the installed app recognizes the recording with each of its engines
#      (scripts/ci/app-transcribe-check.py).
#
# Every step after the installation runs, whatever the one before it found. Exit code 0 when nothing was wrong; 1
# otherwise; 2 on bad input. INSTALL_CHECK_ROOT, for this script's test alone, is a folder that stands for /.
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
has() {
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
  *)
    echo "error: --package must be a .deb or an .rpm: $package" >&2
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

if ! install_package; then
  problem "$(basename "$package") could not be installed with $manager"
  finish
fi
echo "$(basename "$package") installed with $manager"

# 2. The libraries, while the system holds nothing but the package and what it asked for.
program="$root/usr/bin/$binary"
lib="$root/usr/lib/$lib_dir"
if [ ! -x "$program" ]; then
  problem "$program is missing or not executable"
fi
looked_at=0
for file in "$program" "$lib"/*.so* \
  "$lib/danywhere-llm-host/danywhere-llm-host" "$lib"/danywhere-llm-host/*.so* \
  "$lib/danywhere-live-host/danywhere-live-host" "$lib"/danywhere-live-host/*.so*; do
  [ -f "$file" ] || continue
  looked_at=$((looked_at + 1))
  missing=$(ldd "$file" 2>&1 | grep "not found" | sed 's/^[[:space:]]*//; s/ => not found.*//' | tr '\n' ' ')
  if [ -n "$missing" ]; then
    problem "$file needs libraries the package doesn't bring: $missing"
  fi
done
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
