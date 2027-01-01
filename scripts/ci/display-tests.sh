#!/usr/bin/env bash
# The tests of the app and of danywhere-platform that need a real X server, a
# real Wayland compositor or a D-Bus of their own, which a plain `cargo test`
# leaves out (`#[ignore]`). Linux only; run from the repository's root:
#
#   scripts/ci/display-tests.sh [cargo test options, e.g. --workspace]
#
# Without options it builds the two crates alone. Needs xvfb (with setxkbmap),
# xclip, xdotool, sway (with its swaymsg), wl-clipboard, wtype, dbus-daemon,
# python3-gi and gir1.2-gtk-3.0 (Debian and Ubuntu: the packages of those
# names).
#
# Which tests must run is read from the code: every test whose `#[ignore]`
# begins with one of the three reasons below. The filters of its run have to
# find just those, or this is red and names the test. A test left out for a
# reason that neither stands below nor in `by_hand` is red too, so a new one
# can't go without a run unnoticed.
set -euo pipefail

on_x11="needs an X server"
on_wayland="needs a Wayland compositor"
on_dbus="starts a private D-Bus"
# Left out for another reason: the tests of the Mac's pasteboard and
# Accessibility, those that need a server or a model, and programs and
# measurements that only look like tests.
by_hand="needs the pasteboard of a login session|needs Accessibility|lists the apps of this Mac"
by_hand+="|needs a Sharplight server|starts the real Sharplight helper|needs the helper and the small model"
by_hand+="|the app's process of the contract run|the probe script runs it|the other program of the tests above"
by_hand+="|run by hand|writes pictures for a person"

if [ -z "${DANYWHERE_IN_XVFB:-}" ]; then
  # Without xdotool the app's tests leave its way out and say nothing.
  for tool in xvfb-run setxkbmap xclip xdotool sway swaymsg wl-copy wl-paste wtype dbus-daemon python3; do
    command -v "$tool" > /dev/null || { echo "error: no $tool" >&2; exit 1; }
  done
  exec env DANYWHERE_IN_XVFB=1 xvfb-run -a -s "-screen 0 1280x1024x24 -noreset" "$0" "$@"
fi

cd "$(dirname "$0")/../../src-tauri"
sources=(src crates/danywhere-platform/src)
[ $# -gt 0 ] || set -- -p danywhere -p danywhere-platform
cargo_options=("$@")
runtime=$(mktemp -d)
sway=
trap '[ -z "$sway" ] || kill "$sway" 2>/dev/null || true; rm -rf "$runtime"' EXIT
failed=0

# The names of the tests whose `#[ignore]` begins with reason $1.
tests_that_say() {
  find "${sources[@]}" -name '*.rs' -exec cat {} + | reason="#[ignore = \"$1" awk '
    /^[[:space:]]*#\[ignore/ { wanted = index($0, ENVIRON["reason"]) }
    wanted && match($0, /fn [a-z0-9_]+/) { print substr($0, RSTART + 3, RLENGTH - 3); wanted = 0 }
  ' | LC_ALL=C sort
}

# play <where> <reason> <filters …>: runs the tests `#[ignore]`d for the
# reason, one at a time, since they share the clipboard and the focus.
play() {
  local where=$1 reason=$2
  shift 2
  tests_that_say "$reason" > "$runtime/said"
  echo "::group::$where"
  cargo test --lib --locked --no-fail-fast "${cargo_options[@]}" -- "$@" --ignored --test-threads=1 |
    tee "$runtime/log" || { failed=1; echo "error: $where: a test failed or cargo did"; }
  echo "::endgroup::"
  # One test at a time: its name begins a line before it runs.
  sed -nE 's/^test ([a-z0-9_]+::)*([a-z0-9_]+) .*/\2/p' "$runtime/log" | LC_ALL=C sort > "$runtime/ran"
  echo "$where: $(wc -l < "$runtime/ran") tests ran, $(wc -l < "$runtime/said") say \"$reason …\""
  if [ ! -s "$runtime/ran" ] || ! cmp -s "$runtime/said" "$runtime/ran"; then
    failed=1
    echo "error: $where: the filters \"$*\" don't find just the tests that say so"
    LC_ALL=C comm -23 "$runtime/said" "$runtime/ran" | sed 's/^/  says so and did not run: /'
    LC_ALL=C comm -13 "$runtime/said" "$runtime/ran" | sed 's/^/  ran and does not say so: /'
  fi
}

unsorted=$(grep -rnE '^\s*#\[(cfg_attr\(.*\b)?ignore\b' "${sources[@]}" |
  grep -vE "#\[ignore = \"(($on_x11|$on_wayland|$on_dbus)|.*($by_hand))" || true)
if [ -n "$unsorted" ]; then
  failed=1
  printf 'error: no run for these reasons, and not in by_hand of %s:\n%s\n' "$0" "$unsorted"
fi

play "D-Bus" "$on_dbus" focused_field::atspi::

unset WAYLAND_DISPLAY
export XDG_SESSION_TYPE=x11
play "X11 (Xvfb)" "$on_x11" x11:: own_focus:: --skip owner_program

# sway runs in a window of Xvfb rather than headless, so that its seat has a
# keyboard before wtype adds its own, as a person's desktop does: a window
# that only learns of a keyboard from wtype misses its first keys.
export XDG_RUNTIME_DIR="$runtime" SWAYSOCK="$runtime/sway-ipc.sock"
printf 'xwayland disable\n' > "$runtime/sway.conf"
WLR_BACKENDS=x11 WLR_RENDERER=pixman \
  sway -c "$runtime/sway.conf" > "$runtime/sway.log" 2>&1 &
sway=$!
# sway makes its Wayland socket early in its start, before it reads its
# configuration and starts its backend, and answers a client only once its
# event loop runs: a test that asks as soon as the socket is there waits for
# that, and the tests give the compositor 500 ms. The loop also serves sway's
# IPC, and the seat and data-control are there before it runs, so an answer
# over IPC means the tests' first ask is answered at once. swaymsg itself
# gives up after 3 s without an answer.
deadline=$((SECONDS + 20))
until swaymsg -t get_version > /dev/null 2>&1; do
  if ! kill -0 "$sway" 2>/dev/null || [ "$SECONDS" -ge "$deadline" ]; then
    cat "$runtime/sway.log" >&2
    echo "error: sway ended or didn't answer within 20 s" >&2
    exit 1
  fi
  sleep 0.1
done
WAYLAND_DISPLAY=$(find "$runtime" -maxdepth 1 -name 'wayland-*' -type s -printf '%f\n' | head -n 1)
if [ -z "$WAYLAND_DISPLAY" ]; then
  cat "$runtime/sway.log" >&2
  echo "error: sway answers but has no Wayland socket" >&2
  exit 1
fi
unset DISPLAY
export WAYLAND_DISPLAY XDG_SESSION_TYPE=wayland
play "Wayland (sway)" "$on_wayland" wayland:: wtype_tests::gtk3::

exit "$failed"
