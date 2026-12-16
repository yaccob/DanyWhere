#!/usr/bin/env bash
# DanyWhere: probes how the application in front gives its selected text
# away, for "Add Selected Text" (macOS only). Prints, for each way of
# reading (AXSelectedText, the text markers, the web area's markers, the
# selected range) and for the accessibility tree asked for, what it answered
# after how many milliseconds: lengths only, never a text or a window title.
#
# Usage: scripts/selection-probe.sh [seconds before the probe, default 5]
# Bring the application (Safari, Chrome, …) to the front within that time
# and select text, or select nothing to see how "nothing selected" looks.
# The terminal running this needs Accessibility (System Settings › Privacy &
# Security › Accessibility). A Chromium browser's AXEnhancedUserInterface,
# switched on to ask for its tree, is switched off before the probe ends.
set -euo pipefail
if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "The probe reads through macOS's Accessibility and runs on a Mac only." >&2
  exit 2
fi
cd "$(dirname "$0")/../src-tauri"
DANYWHERE_PROBE_DELAY_S="${1:-5}" cargo test --locked -p danywhere-platform --lib \
  probe_front_app_by_hand -- --ignored --nocapture --test-threads=1
