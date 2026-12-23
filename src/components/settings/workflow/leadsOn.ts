import type { Drawn } from "@/lib/workflowDiagram/draw";
import { boxOf, circleOf, type Chosen } from "./followPicture";
import type { Part } from "./placeField";

/** How far the ball of a way back to rest reaches out of its box. */
const BALL = 20;
/** How thick a line counts. */
const THICK = 3;

/**
 * DanyWhere: the parts of the picture, in its own units, each with whether
 * it leads on from the chosen box or circle: the lines, circles and boxes
 * that come next, which the field at it is not to cover. While a target is
 * being chosen (`circles`) it is every circle.
 */
export const partsOf = (
  drawn: Drawn,
  chosen: Chosen | null,
  circles = false,
): Part[] => {
  const box = boxOf(drawn, chosen);
  const circle = circleOf(drawn, chosen);
  const nextCircles = new Set<number>();
  const nextBoxes = new Set<number>();
  const leave = (numbers: ReadonlySet<number>) =>
    drawn.boxes.filter((b) => numbers.has(b.from));
  const reach = (k: { to: number | null }) => {
    if (k.to !== null) nextCircles.add(k.to);
  };
  if (box) reach(box);
  const from = circle ? new Set([circle.number]) : new Set(nextCircles);
  for (const next of leave(from)) {
    nextBoxes.add(next.k);
    reach(next);
  }
  const own = (k: number) => k === box?.k;
  return [
    ...drawn.boxes.map((b) => ({
      ...b.at,
      width: b.at.width + (b.to === null ? BALL : 0),
      onward: !circles && (nextBoxes.has(b.k) || own(b.k)),
    })),
    ...drawn.states.map((state) => ({
      ...state.at,
      onward: circles || nextCircles.has(state.number),
    })),
    ...drawn.lines.flatMap(({ k, into, points }) => {
      const onward = !circles && (nextBoxes.has(k) || (own(k) && !into));
      return points.slice(1).map(([x, y], i) => {
        const [x0, y0] = points[i];
        return {
          x: Math.min(x, x0) - THICK / 2,
          y: Math.min(y, y0) - THICK / 2,
          width: Math.abs(x - x0) + THICK,
          height: Math.abs(y - y0) + THICK,
          onward,
        };
      });
    }),
  ];
};
