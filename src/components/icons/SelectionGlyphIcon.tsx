import React, { useId } from "react";
import { TextSelect } from "lucide-react";
import type { SelectionGlyph } from "@/lib/overlayProfile";

/** Lucide's `text-select`: a dashed frame around three lines of text. */
const FRAME_AND_LINES = [
  "M14 21h1",
  "M14 3h1",
  "M19 3a2 2 0 0 1 2 2",
  "M21 14v1",
  "M21 19a2 2 0 0 1-2 2",
  "M21 9v1",
  "M3 14v1",
  "M3 9v1",
  "M5 21a2 2 0 0 1-2-2",
  "M5 3a2 2 0 0 0-2 2",
  "M7 12h10",
  "M7 16h6",
  "M7 8h8",
  "M9 21h1",
  "M9 3h1",
];

const SLASH = "m2 2 20 20";

/**
 * DanyWhere: the overlay's glyph for the text selected when the recording
 * started (`selected_text.rs`), crossed out while it doesn't go along. Drawn
 * 14 × 14 by CSS with the stroke of the other overlay glyphs; colored by
 * `currentColor`. The crossed-out one leaves a gap around its slash, as
 * Lucide's own "off" icons do.
 */
export const SelectionGlyphIcon: React.FC<{
  glyph: SelectionGlyph;
  className?: string;
}> = ({ glyph, className }) => {
  const maskId = `ssel-gap-${useId().replace(/:/g, "")}`;
  if (glyph === "selection") {
    return (
      <TextSelect className={className} strokeWidth={2.4} aria-hidden="true" />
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
      <g mask={`url(#${maskId})`}>
        {FRAME_AND_LINES.map((d) => (
          <path key={d} d={d} />
        ))}
      </g>
      <path d={SLASH} />
    </svg>
  );
};
