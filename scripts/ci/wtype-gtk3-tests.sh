#!/usr/bin/env bash
# The tests of wtype's keys in a real GTK 3 window (`#[ignore]`d in a plain
# `cargo test`, see
# src-tauri/crates/danywhere-platform/src/clipboard/linux_tools/wtype_tests.rs),
# in a sway of their own. Linux only; run from the repository's root:
#
#   scripts/ci/wtype-gtk3-tests.sh [cargo test options, e.g. --locked]
#
# Needs xvfb, sway (with its swaymsg), wtype, wl-clipboard, python3-gi and
# gir1.2-gtk-3.0 (Debian and Ubuntu: the packages of those names). sway runs
# in a window of Xvfb rather than headless, so that its seat has a keyboard
# before wtype adds its own, as a person's desktop does: a window that only
# learns of a keyboard from wtype misses its first keys. The tests are built
# as the workflow's `cargo test --workspace` builds them, so nothing is built
# twice.
set -euo pipefail

if [ -z "${DANYWHERE_IN_XVFB:-}" ]; then
  exec env DANYWHERE_IN_XVFB=1 xvfb-run -a "$0" "$@"
fi

cd "$(dirname "$0")/../../src-tauri"
runtime=$(mktemp -d)
ipc="$runtime/sway-ipc.sock"
printf 'xwayland disable\n' > "$runtime/sway.conf"
env -u WAYLAND_DISPLAY XDG_RUNTIME_DIR="$runtime" SWAYSOCK="$ipc" \
  WLR_BACKENDS=x11 WLR_RENDERER=pixman \
  sway -c "$runtime/sway.conf" > "$runtime/sway.log" 2>&1 &
sway=$!
trap 'kill "$sway" 2>/dev/null || true; rm -rf "$runtime"' EXIT
# It answers over IPC once its event loop runs.
deadline=$((SECONDS + 20))
until swaymsg -s "$ipc" -t get_version > /dev/null 2>&1; do
  if ! kill -0 "$sway" 2>/dev/null || [ "$SECONDS" -ge "$deadline" ]; then
    cat "$runtime/sway.log" >&2
    echo "sway ended or didn't answer within 20 s" >&2
    exit 1
  fi
  sleep 0.1
done
socket=$(find "$runtime" -maxdepth 1 -name 'wayland-*' -type s -printf '%f\n' | head -n 1)

env -u DISPLAY XDG_RUNTIME_DIR="$runtime" WAYLAND_DISPLAY="$socket" XDG_SESSION_TYPE=wayland \
  cargo test --workspace --lib "$@" wtype_tests::gtk3 -- --include-ignored --test-threads=1
