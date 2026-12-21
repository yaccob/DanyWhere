#!/usr/bin/env bash
# The primary selection's tests that need a real display (`#[ignore]`d in a
# plain `cargo test`, see src-tauri/crates/danywhere-platform/src/primary_selection/tests.rs):
# first against an X server of their own (Xvfb, with xclip), then against a
# headless Wayland compositor with the data-control protocol (sway with
# WLR_BACKENDS=headless, with wl-clipboard). Linux only; run from the
# repository's root:
#
#   scripts/ci/primary-selection-tests.sh [cargo test options, e.g. --locked]
#
# Needs xvfb, xclip, sway (with its swaymsg) and wl-clipboard (Debian and
# Ubuntu: the packages of those names). Each part takes the session's
# selection, so its tests run one at a time. They are chosen with
# `--workspace --lib` and a filter, as the workflow's `cargo test
# --workspace` builds them, so nothing is built twice.
set -euo pipefail

cd "$(dirname "$0")/../../src-tauri"
filter=primary_selection::tests

echo "::group::X11 (Xvfb)"
env -u WAYLAND_DISPLAY XDG_SESSION_TYPE=x11 \
  xvfb-run -a -s -noreset \
  cargo test --workspace --lib "$@" "$filter::x11" -- --include-ignored --test-threads=1
echo "::endgroup::"

echo "::group::Wayland (headless sway)"
runtime=$(mktemp -d)
ipc="$runtime/sway-ipc.sock"
trap 'kill "$sway" 2>/dev/null || true; rm -rf "$runtime"' EXIT
printf 'output HEADLESS-1 resolution 640x480\n' > "$runtime/sway.conf"
env -u DISPLAY -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$runtime" SWAYSOCK="$ipc" \
  WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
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
until swaymsg -s "$ipc" -t get_version > /dev/null 2>&1; do
  if ! kill -0 "$sway" 2>/dev/null; then
    cat "$runtime/sway.log" >&2
    echo "sway ended before it answered" >&2
    exit 1
  fi
  if [ "$SECONDS" -ge "$deadline" ]; then
    cat "$runtime/sway.log" >&2
    echo "sway didn't answer within 20 s" >&2
    exit 1
  fi
  sleep 0.1
done
socket=$(find "$runtime" -maxdepth 1 -name 'wayland-*' -type s -printf '%f\n' | head -n 1)
if [ -z "$socket" ]; then
  cat "$runtime/sway.log" >&2
  echo "sway answers but has no Wayland socket" >&2
  exit 1
fi
env -u DISPLAY XDG_RUNTIME_DIR="$runtime" WAYLAND_DISPLAY="$socket" XDG_SESSION_TYPE=wayland \
  cargo test --workspace --lib "$@" "$filter::wayland" -- --include-ignored --test-threads=1
echo "::endgroup::"
