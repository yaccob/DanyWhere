import React from "react";
import { splitHighlights } from "@/lib/highlight";

/** `text` with the parts in `ranges` highlighted. A match gets no
 * horizontal padding or shadow: WebKit paints either over the letter before
 * a match that starts mid-word. `box-decoration-clone` rounds each line of a
 * match that wraps. */
export const Highlighted: React.FC<{
  text: string;
  ranges: [number, number][];
}> = ({ text, ranges }) => {
  if (ranges.length === 0) return <>{text}</>;
  return (
    <>
      {splitHighlights(text, ranges).map((part, index) =>
        part.mark ? (
          <mark
            key={index}
            className="bg-search-match text-search-match-text rounded-sm box-decoration-clone"
          >
            {part.text}
          </mark>
        ) : (
          <React.Fragment key={index}>{part.text}</React.Fragment>
        ),
      )}
    </>
  );
};
