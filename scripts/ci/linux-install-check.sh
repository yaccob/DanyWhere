#!/usr/bin/env bash
# Installation check of a Linux package: does the deb or the rpm install in a fresh distribution the usual way, with
# what it says it depends on, and does the program it installs start there? The package audit in
# .github/workflows/build.yml only unpacks the packages, on the runner that built them, where every library is there
# already.
#
#   linux-install-check.sh --package <.deb, .rpm or .AppImage> --commit <the commit it was built from> --identifier <the app's>
#                          [--binary danywhere] [--lib-dir DanyWhere]
#                          [--speech <folder with the model and the recording> --expect "<the words spoken>"]
#                          [--reports <folder>] [--known <image>=<word>]… [--known-findings "<list>"] <image>…
#
# For each image it starts one container (docker, or the program CONTAINER_RUNTIME names) from the distribution's own
# image, with nothing added, and runs scripts/ci/linux-install-check-inside.sh in it, which says what is checked. The
# container sees this checkout at /repo and the package's folder at /package, both read-only. With --speech (the folder
# scripts/ci/live-host-speech-fetch.sh fills) the installed app also recognizes the recording, with each of its engines
# (scripts/ci/app-transcribe-check.py), and writes its report into --reports.
#
# Every image runs, whatever the one before it did. Exit code 0 when the check passed in every image; 1 otherwise;
# 2 on bad input.
#
# --known names an image in which this package is known to fail, with a word for why (debian:12=glibc). That image
# runs like the others. When it fails, the list says "FAILED as known (<word>)" and the check stays green: the
# finding is decided on elsewhere and must not hide a new one. When it passes, the check fails and says that the
# known finding is gone, so that the list never outlives its findings. An image that is not checked can not be known.
#
# --known-findings takes a workflow's whole list at once, as "<architecture>:<kind>:<image>=<word> …" with the kind
# deb, rpm or appimage. Of its entries, those for this computer's architecture (uname -m) and this package's kind
# count, each as if given with --known; one for an image that is not checked here is left out.
#
# An AppImage is checked in the same images: it is not installed but unpacked, and it gets the libraries of a desktop
# that an AppImage takes from the system (scripts/ci/linux-install-check-inside.sh names them).
#
# INSTALL_CHECK_ARCH, for this script's test alone, stands for what uname -m says.
set -uo pipefail

# How long one container may take: the distribution's packages, and with --speech a model on the CPU.
LIMIT=1800

usage() {
  sed -n '2,/^set -uo/p' "$0" | sed '$d' | sed 's/^# \{0,1\}//' >&2
  exit 2
}

runtime=${CONTAINER_RUNTIME:-docker}
package=""
commit=""
identifier=""
binary=danywhere
lib_dir=DanyWhere
speech=""
expect=""
reports=""
known=()
known_findings=""
images=()
while [ $# -gt 0 ]; do
  case "$1" in
    --package | --commit | --identifier | --binary | --lib-dir | --speech | --expect | --reports | --known | --known-findings)
      [ $# -ge 2 ] || usage
      case "$1" in
        --package) package=$2 ;;
        --commit) commit=$2 ;;
        --identifier) identifier=$2 ;;
        --binary) binary=$2 ;;
        --lib-dir) lib_dir=$2 ;;
        --speech) speech=$2 ;;
        --expect) expect=$2 ;;
        --reports) reports=$2 ;;
        --known) known+=("$2") ;;
        --known-findings) known_findings=$2 ;;
      esac
      shift 2
      ;;
    --*) usage ;;
    *)
      images+=("$1")
      shift
      ;;
  esac
done

bad_input() {
  echo "error: $*" >&2
  exit 2
}
[ "${#images[@]}" -gt 0 ] || bad_input "no image named"
[ -n "$commit" ] && [ -n "$identifier" ] || bad_input "--commit and --identifier are required"
[ -f "$package" ] || bad_input "--package: no such file: $package"
case "$package" in
  *.deb) kind=deb ;;
  *.rpm) kind=rpm ;;
  *.AppImage) kind=appimage ;;
  *) bad_input "--package must be a .deb, an .rpm or an .AppImage: $package" ;;
esac
if [ -n "$speech" ] && [ ! -d "$speech" ]; then
  bad_input "--speech: no such folder: $speech"
fi
# Of a workflow's list, the entries for this architecture and this kind of package, in the images checked here.
arch=${INSTALL_CHECK_ARCH:-$(uname -m)}
for entry in $known_findings; do
  case "$entry" in
    ?*:deb:?*=?* | ?*:rpm:?*=?* | ?*:appimage:?*=?*) ;;
    *) bad_input "--known-findings wants <architecture>:<kind>:<image>=<word>: $entry" ;;
  esac
  [ "${entry%%:*}" = "$arch" ] || continue
  entry=${entry#*:}
  [ "${entry%%:*}" = "$kind" ] || continue
  entry=${entry#*:}
  case " ${images[*]} " in
    *" ${entry%%=*} "*) known+=("$entry") ;;
  esac
done
# The word a known finding gives for an image; fails when the image has none.
known_for() {
  local entry
  for entry in ${known[@]+"${known[@]}"}; do
    if [ "${entry%%=*}" = "$1" ]; then
      echo "${entry#*=}"
      return 0
    fi
  done
  return 1
}
for entry in ${known[@]+"${known[@]}"}; do
  case "$entry" in
    ?*=?*) ;;
    *) bad_input "--known wants <image>=<word>: $entry" ;;
  esac
  case " ${images[*]} " in
    *" ${entry%%=*} "*) ;;
    *) bad_input "--known names an image that is not checked: ${entry%%=*}" ;;
  esac
done

repo=$(cd "$(dirname "$0")/../.." && pwd)
package_dir=$(cd "$(dirname "$package")" && pwd)
package_name=$(basename "$package")
if [ -n "$reports" ]; then
  mkdir -p "$reports"
fi

limited() {
  if command -v timeout > /dev/null 2>&1; then
    timeout "$LIMIT" "$@"
  else
    "$@"
  fi
}

results=()
failed=0
for image in "${images[@]}"; do
  echo "::group::$package_name in $image"
  arguments=(run --rm -v "$repo:/repo:ro" -v "$package_dir:/package:ro")
  if [ -n "$speech" ]; then
    arguments+=(-v "$speech:/speech:ro")
  fi
  if [ -n "$reports" ]; then
    arguments+=(-v "$reports:/reports")
  fi
  arguments+=("$image" bash /repo/scripts/ci/linux-install-check-inside.sh
    --package "/package/$package_name" --commit "$commit" --identifier "$identifier"
    --binary "$binary" --lib-dir "$lib_dir" --image "$image")
  if [ -n "$speech" ]; then
    arguments+=(--speech /speech --expect "$expect")
  fi
  if [ -n "$reports" ]; then
    arguments+=(--reports /reports)
  fi
  started=$SECONDS
  if limited "$runtime" "${arguments[@]}"; then
    if word=$(known_for "$image"); then
      results+=("$image: passed in $((SECONDS - started)) s, and the known finding ($word) is gone: take it off the list")
      failed=1
    else
      results+=("$image: passed in $((SECONDS - started)) s")
    fi
  elif word=$(known_for "$image"); then
    results+=("$image: FAILED as known ($word) after $((SECONDS - started)) s")
  else
    results+=("$image: FAILED after $((SECONDS - started)) s")
    failed=1
  fi
  echo "::endgroup::"
done

echo "Installation check of $package_name:"
for result in "${results[@]}"; do
  echo "  $result"
done
exit "$failed"
