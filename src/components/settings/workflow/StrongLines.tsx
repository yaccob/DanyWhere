import React, { useId } from "react";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { BALL, type Line } from "./belongingLines";

/** How thick a strong line is, in the picture's units (its own are 1.2):
 * thicker in a picture made small, but not so that neighbours, ten units
 * apart, run into each other. */
const thickness = (scale: number) => Math.min(5, Math.max(2.6, 1.6 / scale));

/**
 * DanyWhere: the lines that stand out, drawn once more over the picture and
 * never in it, along the same way and with their jumps and heads.
 */
export const StrongLines: React.FC<{
  drawn: Drawn;
  scale: number;
  lines: Line[];
}> = React.memo(({ drawn, scale, lines }) => {
  const id = useId();
  if (lines.length === 0) return null;
  const width = thickness(scale);
  const head = 8 + 2 * width;
  return (
    <svg
      aria-hidden="true"
      data-testid="workflow-strong-lines"
      viewBox={`0 0 ${drawn.width} ${drawn.height}`}
      className="pointer-events-none absolute"
      style={{ width: drawn.width * scale, height: drawn.height * scale }}
    >
      <defs>
        {(["line", "dead"] as const).map((kind) => (
          <marker
            key={kind}
            id={`${id}${kind}`}
            viewBox="0 0 10 10"
            refX="10"
            refY="5"
            markerUnits="userSpaceOnUse"
            markerWidth={head}
            markerHeight={head}
            orient="auto"
          >
            <path d="M0,0 L10,5 L0,10 z" fill={drawn.strong[kind]} />
          </marker>
        ))}
      </defs>
      {lines.map(({ k, into, path, dead, ball }) => {
        const kind = dead ? "dead" : "line";
        const colour = drawn.strong[kind];
        return (
          <React.Fragment key={`${k} ${into}`}>
            <path
              data-line={`${into ? "into" : "out of"} ${k}`}
              d={path}
              fill="none"
              stroke={colour}
              strokeWidth={width}
              // What never happens stays dashed.
              strokeDasharray={dead && !ball ? "7 4" : undefined}
              markerEnd={ball ? undefined : `url(#${id}${kind})`}
            />
            {ball && (
              <circle cx={ball[0]} cy={ball[1]} r={BALL + 1} fill={colour} />
            )}
          </React.Fragment>
        );
      })}
    </svg>
  );
});
StrongLines.displayName = "StrongLines";
