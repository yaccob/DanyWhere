#!/usr/bin/env bash
# Installation check of a Linux package: does the deb or the rpm install in a fresh distribution the usual way, with
# what it says it depends on, and does the program it installs start there? The package audit in
# .github/workflows/build.yml only unpacks the packages, on the runner that built them, where every library is there
# already.
#
#   linux-install-check.sh --package <.deb or .rpm> --commit <the commit it was built from> --identifier <the app's>
#                          [--binary danywhere] [--lib-dir DanyWhere]
#                          [--speech <folder with the model and the recording> --expect "<the words spoken>"]
#                          [--reports <folder>] <image>…
#
# For each image it starts one container (docker, or the program CONTAINER_RUNTIME names) from the distribution's own
# image, with nothing added, and runs scripts/ci/linux-install-check-inside.sh in it, which says what is checked. The
# container sees this checkout at /repo and the package's folder at /package, both read-only. With --speech (the folder
# scripts/ci/live-host-speech-fetch.sh fills) the installed app also recognizes the recording, with each of its engines
# (scripts/ci/app-transcribe-check.py), and writes its report into --reports.
#
# Every image runs, whatever the one before it did. Exit code 0 when the check passed in every image; 1 otherwise;
# 2 on bad input.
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
images=()
while [ $# -gt 0 ]; do
  case "$1" in
    --package | --commit | --identifier | --binary | --lib-dir | --speech | --expect | --reports)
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
  *.deb | *.rpm) ;;
  *) bad_input "--package must be a .deb or an .rpm: $package" ;;
esac
if [ -n "$speech" ] && [ ! -d "$speech" ]; then
  bad_input "--speech: no such folder: $speech"
fi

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
    results+=("$image: passed in $((SECONDS - started)) s")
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
