import React from "react";
import { ChevronDown, ChevronUp } from "lucide-react";
import { useOsType } from "@/hooks/useOsType";

/** DanyWhere: the sign at an edge of a box that scrolls, behind which it
 * goes on (`useMoreToScroll`): what it holds fades out there under an arrow.
 * It lies over the box, in a `relative` element around it. Pointing and
 * clicking reach the row beneath. */
export const MoreRows: React.FC<{ edge: "above" | "below" }> = ({ edge }) => {
  const Arrow = edge === "above" ? ChevronUp : ChevronDown;
  // Beside the scroll bar, which takes room of its own except on macOS.
  const end = useOsType() === "macos" ? "end-0" : "end-3.5";
  return (
    <div
      aria-hidden="true"
      data-more={edge}
      className={`pointer-events-none absolute start-0 ${end} flex h-9 justify-center from-background from-35% to-transparent text-ink-2 ${
        edge === "above"
          ? "top-0 items-start bg-gradient-to-b"
          : "bottom-0 items-end bg-gradient-to-t"
      }`}
    >
      <Arrow width={14} height={14} />
    </div>
  );
};
