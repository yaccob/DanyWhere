import React from "react";
import { TriangleAlert } from "lucide-react";

/** DanyWhere: the picture's warning triangle in a line of text, before what
 * it warns of, which says it for a screen reader. */
export const WarningSign: React.FC = () => (
  <TriangleAlert
    className="inline size-3.5 shrink-0 align-[-0.15em] text-warning"
    aria-hidden="true"
  />
);
