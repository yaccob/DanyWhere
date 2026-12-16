import React from "react";
import { MessageSquare } from "lucide-react";
import type { ContextGlyph } from "@/lib/overlayProfile";

/**
 * DanyWhere: the overlay's speech bubble for "Send Context" in a dictation's
 * pill. Drawn 14 × 14 by CSS, with a stroke as heavy as the profile glyphs';
 * colored by `currentColor`.
 */
export const ContextGlyphIcon: React.FC<{
  glyph: ContextGlyph;
  className?: string;
}> = ({ className }) => (
  <MessageSquare className={className} strokeWidth={2.4} aria-hidden="true" />
);
