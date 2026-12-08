// DanyWhere: a speech model marked "Live preview" shows its words in the
// Live overlay only. On Linux the overlay is off out of the box wherever it
// would be an ordinary window, and an installation from before 2026-12-07
// has it off everywhere, so the mark promised a preview that never showed
// and nothing led to the setting (sidecar
// qa/2026-12-07_2018_auftrag-linux-live-vorschau-werkseinstellung.md).
import type { OverlayStyle } from "@/bindings";

/** Whether a live preview has no overlay to show its words in: on Linux,
 * while the overlay of the page's scope isn't "Live". An overlay not read
 * yet counts as "Live", as the setting's row shows it. The other systems
 * keep what they had: their overlay is "Live" out of the box. */
export const previewLacksOverlay = (
  osType: string,
  overlayStyle: OverlayStyle | null | undefined,
): boolean => osType === "linux" && (overlayStyle || "live") !== "live";
