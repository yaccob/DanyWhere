import React from "react";
import { MessageSquare } from "lucide-react";
import type { ContextGlyph } from "@/lib/overlayProfile";

/**
 * DanyWhere: the overlay's speech bubble for "Send Context" in a dictation's
 * pill. Drawn 14 × 14 by CSS, with a stroke as heavy as the profile glyphs';
 * colored by `currentColor`. With a `label`, its sentence for pointing and
 * for a screen reader (whom the earlier dictations go to).
 */
export const ContextGlyphIcon: React.FC<{
  glyph: ContextGlyph;
  className?: string;
  label?: string;
}> = ({ className, label }) =>
  label ? (
    <MessageSquare
      className={className}
      strokeWidth={2.4}
      role="img"
      aria-label={label}
    >
      <title>{label}</title>
    </MessageSquare>
  ) : (
    <MessageSquare className={className} strokeWidth={2.4} aria-hidden="true" />
  );
