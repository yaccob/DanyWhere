#!/usr/bin/env bash
# macOS: shows where windows lie in the system's front-to-back order, with
# no Automation (AppleEvents) permission: it opens a document in TextEdit
# with `open -a`, which needs none, and reads the order of the windows on
# screen with CGWindowListCopyWindowInfo (owner, layer, number; no window
# names, so no Screen Recording either).
#
# Use: run it with DanyWhere's window on screen, once with DanyWhere in
# front and once after clicking TextEdit; or with DANYWHERE_PROBE_WAIT=15 to
# have time to bring DanyWhere's window behind TextEdit and look at where it
# lands after a restart for a replaced package. Prints one line per window,
# front to back: number, layer, owner.
set -euo pipefail
[ "$(uname)" = Darwin ] || { echo "macOS only" >&2; exit 2; }
dir=$(mktemp -d)
trap 'rm -rf "$dir"' EXIT
printf 'window order probe\n' > "$dir/probe.txt"
open -a TextEdit "$dir/probe.txt"
sleep "${DANYWHERE_PROBE_WAIT:-2}"
cat > "$dir/order.swift" <<'S'
import CoreGraphics
let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID) as? [[String: Any]] ?? []
for w in list {
    let number = w[kCGWindowNumber as String] ?? "?"
    let layer = w[kCGWindowLayer as String] ?? "?"
    let owner = w[kCGWindowOwnerName as String] ?? "?"
    print("\(number)\t\(layer)\t\(owner)")
}
S
swift "$dir/order.swift"
