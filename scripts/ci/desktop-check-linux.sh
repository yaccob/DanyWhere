#!/usr/bin/env bash
# The desktop check for Linux: puts a DanyWhere package into an image with a compositor that needs no screen, lets the
# app take one dictation per variant of the overlay and says for each whether it showed its words.
#
#   desktop-check-linux.sh --package <rpm or AppImage> --speech <folder> --expect "<the spoken sentence>" --out <folder>
#       [--label <text>] [--commit <commit the package was built from>] [--variants "layer window x11"]
#       [--base <image>]
#
#   --package   an .rpm, which the image installs, or an .AppImage, which it unpacks
#               (scripts/ci/desktop-check-linux-install.sh)
#   --speech    the folder scripts/ci/live-host-speech-fetch.sh filled: the preview's model and jfk.wav
#   --out       gets a folder per variant: the app's log, the events, History, the logs of the compositor and the
#               sound server, and frames/ with the pictures of the screen that differ, as PNG
#   --variants  which ways of the overlay to try, default all three: the layer shell, a regular Wayland window (as
#               under GNOME), an X11 window through Xwayland
#   --base      the distribution's image, default the Containerfile's (Fedora 44)
#
# One container per variant from the same image, each removed afterwards and without a network: the model is there,
# and the check must not depend on what the app could fetch. A variant that fails does not keep the others from
# running. scripts/ci/desktop-check-linux-inside.sh runs the dictation, scripts/ci/desktop-check-verdict.py judges
# it; a variant passes when its container ended with 0 and the verdict passed.
#
# Needs docker and python3. Exit code 0 when every variant passed, 1 when one failed or the image did not build, 2 on
# wrong use.
#
# Environment, for the test (scripts/ci/desktop-check-linux.test.ts):
#   DESKTOP_CHECK_VERDICT  a program in the verdict's place
set -u

usage() {
  echo "usage: $0 --package <rpm or AppImage> --speech <folder> --expect <sentence> --out <folder> [--label <text>] [--commit <commit>] [--variants \"layer window x11\"] [--base <image>]" >&2
  exit 2
}

package=""
speech=""
expect=""
out=""
label="sway"
commit=""
variants="layer window x11"
base=""
while [ $# -gt 0 ]; do
  [ $# -ge 2 ] || usage
  case "$1" in
    --package) package=$2 ;;
    --speech) speech=$2 ;;
    --expect) expect=$2 ;;
    --out) out=$2 ;;
    --label) label=$2 ;;
    --commit) commit=$2 ;;
    --variants) variants=$2 ;;
    --base) base=$2 ;;
    *) usage ;;
  esac
  shift 2
done
[ -n "$package" ] && [ -n "$speech" ] && [ -n "$expect" ] && [ -n "$out" ] || usage
[ -f "$package" ] || { echo "no package at $package" >&2; exit 2; }
case "$package" in
  *.rpm | *.AppImage) ;;
  *)
    echo "--package must be an .rpm or an .AppImage: $package" >&2
    exit 2
    ;;
esac
model=$(find "$speech" -maxdepth 1 -name '*.gguf' 2> /dev/null | head -1)
[ -n "$model" ] && [ -f "$speech/jfk.wav" ] || { echo "$speech holds no model (*.gguf) or no jfk.wav" >&2; exit 2; }

here=$(cd "$(dirname "$0")" && pwd)
speech=$(cd "$speech" && pwd)
mkdir -p "$out"
out=$(cd "$out" && pwd)
image=danywhere-desktop-check
if [ -n "${DESKTOP_CHECK_VERDICT:-}" ]; then
  verdict=("$DESKTOP_CHECK_VERDICT")
else
  verdict=(python3 "$here/desktop-check-verdict.py")
fi
# A dictation takes a minute; a container that still runs after a quarter of an hour hangs.
limit=()
if command -v timeout > /dev/null 2>&1; then limit=(timeout -k 30 900); fi

context=$(mktemp -d)
trap 'rm -rf "$context"' EXIT
# The package and the script that puts it into the image.
cp "$package" "$here/desktop-check-linux-install.sh" "$context/"
build=(docker build --file "$here/desktop-check-linux.Containerfile" --tag "$image")
[ -n "$base" ] && build+=(--build-arg "BASE=$base")
echo "::group::Image with $(basename "$package")"
"${build[@]}" "$context"
built=$?
echo "::endgroup::"
if [ "$built" -ne 0 ]; then
  echo "ERROR: the image with $(basename "$package") did not build (docker build ended with $built)" >&2
  exit 1
fi

failed=0
summary=()
for variant in $variants; do
  started=$SECONDS
  name="danywhere-desktop-check-$variant"
  echo "::group::$label, $variant: the dictation"
  # (An empty array under `set -u` is an error before bash 4.4; this form is not.)
  ${limit[@]+"${limit[@]}"} docker run --rm --name "$name" --network none --shm-size=512m \
    --volume "$here:/check:ro" --volume "$speech:/speech:ro" --volume "$out:/out" \
    "$image" bash /check/desktop-check-linux-inside.sh "$variant" "/out/$variant" /speech/jfk.wav "/speech/$(basename "$model")"
  ran=$?
  # Only a container the time limit left behind is still there.
  docker rm --force "$name" > /dev/null 2>&1
  echo "::endgroup::"
  judge=("${verdict[@]}" "$out/$variant" --variant "$variant" --expect "$expect" --label "$label, $variant" --frames "$out/$variant/frames")
  [ -n "$commit" ] && judge+=(--commit "$commit")
  "${judge[@]}"
  judged=$?
  # The pictures as the compositor wrote them are a quarter of a gigabyte; the ones that differ are kept as PNG.
  rm -rf "$out/$variant/shots"
  if [ "$ran" -eq 0 ] && [ "$judged" -eq 0 ]; then
    summary+=("  $variant: passed in $((SECONDS - started)) s")
  else
    failed=1
    reason=""
    [ "$ran" -ne 0 ] && reason=" (the container ended with $ran)"
    summary+=("  $variant: FAILED after $((SECONDS - started)) s$reason")
  fi
done

echo "Desktop check of $(basename "$package") ($label):"
printf '%s\n' "${summary[@]}"
exit "$failed"
