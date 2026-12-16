import React from "react";
import { TriangleAlert } from "lucide-react";

/**
 * DanyWhere: why the keys pressed last in a field can't work on this
 * computer (`useShortcutCapture`'s `refusal`, `keyChoiceText`), said at the
 * field while it keeps listening; nothing once other keys go down.
 */
export const KeyChoiceRefusal: React.FC<{
  refusal: string | null;
  className?: string;
}> = ({ refusal, className = "" }) =>
  refusal ? (
    <span
      role="alert"
      data-key-choice-refusal=""
      className={`flex items-start gap-1.5 text-xs font-normal text-warning ${className}`}
    >
      <TriangleAlert className="mt-px size-3.5 shrink-0" aria-hidden="true" />
      <span>{refusal}</span>
    </span>
  ) : null;
