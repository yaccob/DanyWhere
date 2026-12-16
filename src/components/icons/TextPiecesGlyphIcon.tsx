import React from "react";
import { FileText } from "lucide-react";

/**
 * DanyWhere: the overlay's glyph for the collected text pieces
 * (`collected_pill.rs`), which the dictation puts in: Lucide's `file-text`,
 * a page with lines, so it differs from the context's paperclip by its
 * shape and not only by its colour. Drawn 14 × 14 by CSS with the stroke of
 * the other overlay glyphs; colored by `currentColor`.
 */
export const TextPiecesGlyphIcon: React.FC<{ className?: string }> = ({
  className,
}) => <FileText className={className} strokeWidth={2.4} aria-hidden="true" />;
