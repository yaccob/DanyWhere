import React, { useId } from "react";
import { Paperclip } from "lucide-react";
import type { PiecesGlyph } from "@/lib/overlayProfile";

/** Lucide's `paperclip`. */
const CLIP =
  "m16 6-8.414 8.586a2 2 0 0 0 2.829 2.829l8.414-8.586a4 4 0 1 0-5.657-5.657l-8.379 8.551a6 6 0 1 0 8.485 8.485l8.379-8.551";

const SLASH = "m2 2 20 20";

/**
 * DanyWhere: the overlay's glyph for the collected context's pieces
 * (`collected_pill.rs`), crossed out while they stay behind. Drawn 14 × 14
 * by CSS with the stroke of the other overlay glyphs; colored by
 * `currentColor`. The crossed-out one leaves a gap around its slash, as
 * Lucide's own "off" icons do.
 */
export const PaperclipGlyphIcon: React.FC<{
  glyph: PiecesGlyph;
  className?: string;
}> = ({ glyph, className }) => {
  const maskId = `sclip-gap-${useId().replace(/:/g, "")}`;
  if (glyph === "pieces") {
    return (
      <Paperclip className={className} strokeWidth={2.4} aria-hidden="true" />
    );
  }
  return (
    <svg
      xmlns="http://www.w3.org/2000/svg"
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth={2.4}
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className}
      aria-hidden="true"
    >
      <mask id={maskId}>
        <rect width="24" height="24" fill="white" />
        <path d={SLASH} stroke="black" strokeWidth={6} />
      </mask>
      <path d={CLIP} mask={`url(#${maskId})`} />
      <path d={SLASH} />
    </svg>
  );
};
