import React from "react";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { Ways } from "./belongingLines";
import { Shape } from "./PictureMarks";

/**
 * DanyWhere: the boxes and circles on the ways that stand out, lit as the
 * one under the pointer is, over the picture and never in it.
 */
export const LitParts: React.FC<{
  drawn: Drawn;
  scale: number;
  ways: Ways;
}> = React.memo(({ drawn, scale, ways: { boxes, circles } }) => {
  if (boxes.length + circles.length === 0) return null;
  const lit = {
    className: "fill-logo-primary/15 stroke-logo-primary",
    strokeWidth: 1.5,
    vectorEffect: "non-scaling-stroke",
  } as const;
  return (
    <svg
      aria-hidden="true"
      data-testid="workflow-lit-parts"
      viewBox={`0 0 ${drawn.width} ${drawn.height}`}
      className="pointer-events-none absolute"
      style={{ width: drawn.width * scale, height: drawn.height * scale }}
    >
      {boxes.map(({ k, at }) => (
        <Shape
          key={`b${k}`}
          at={at}
          round={false}
          data-lit={`box ${k}`}
          {...lit}
        />
      ))}
      {circles.map(({ id, at }) => (
        <Shape
          key={`s${id}`}
          at={at}
          round
          data-lit={`circle ${id}`}
          {...lit}
        />
      ))}
    </svg>
  );
});
LitParts.displayName = "LitParts";
