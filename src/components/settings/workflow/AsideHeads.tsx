import React from "react";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import type { HeadIds } from "./restAside";

/**
 * DanyWhere: the heads of the lines that recede: the drawer's own (`arrow` in
 * `draw.ts`), drawn paler by `App.css`. They stand beside the picture, which
 * stays as the drawer wrote it.
 */
export const AsideHeads: React.FC<{ drawn: Drawn; ids: HeadIds }> = ({
  drawn: { palette },
  ids,
}) => (
  <svg aria-hidden="true" className="absolute" width={0} height={0}>
    <defs>
      {(["line", "mutedInk"] as const).map((kind) => (
        <marker
          key={kind}
          id={ids[kind]}
          viewBox="0 0 10 10"
          refX="10"
          refY="5"
          markerWidth="7"
          markerHeight="7"
          orient="auto"
        >
          <path data-aside="" d="M0,0 L10,5 L0,10 z" fill={palette[kind]} />
        </marker>
      ))}
    </defs>
  </svg>
);
