import React, { useEffect, useState } from "react";
import type { AddedBranch } from "./addedBranch";
import { Shape } from "./PictureMarks";

/** How long what was just added stands out, in milliseconds. */
export const STANDS_OUT = 2_500;

/**
 * DanyWhere: a frame around each box and circle an added exit brought, for a
 * moment, over the picture and never in it: what was added is told from what
 * was there. The dashed frames of the last change stay after it
 * (`PictureMarks`).
 */
export const AddedMarks: React.FC<{ branch: AddedBranch; scale: number }> = ({
  branch,
  scale,
}) => {
  const [over, setOver] = useState<AddedBranch | null>(null);
  useEffect(() => {
    const timer = setTimeout(() => setOver(branch), STANDS_OUT);
    return () => clearTimeout(timer);
  }, [branch]);
  if (over === branch) return null;
  const { width, height } = branch.drawn;
  return (
    <svg
      aria-hidden="true"
      data-testid="workflow-added"
      viewBox={`0 0 ${width} ${height}`}
      className="pointer-events-none absolute motion-safe:animate-pulse"
      style={{ width: width * scale, height: height * scale }}
    >
      {branch.parts.map(({ at, round }, i) => (
        <Shape
          key={i}
          at={at}
          round={round}
          out={7 / scale}
          data-added=""
          className="stroke-logo-primary"
          fill="none"
          strokeWidth={5}
          strokeOpacity={0.55}
          vectorEffect="non-scaling-stroke"
        />
      ))}
    </svg>
  );
};
