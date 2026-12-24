import type { Drawn } from "@/lib/workflowDiagram/draw";
import { boxOf, circleOf, type Chosen } from "./followPicture";

/** How much of its colour a line keeps while others stand out, in a
 * picture shown at `scale`: clearly less than theirs, and still to be seen
 * on light and dark. One made small, as a large one is that fits its
 * window, draws them thinner than a pixel, which is pale already. */
export const dimmedAt = (scale: number) =>
  Math.min(0.7, Math.max(0.4, 0.2 / scale));

/** The short line from a box to the ball that stands for rest, and the
 * ball's radius, as `draw.ts` draws them. */
const STUB = 8;
export const BALL = 5;

/** How near a line the pointer has to come, in the window's pixels, and at
 * least in the picture's own units: as far as a jump reaches out. */
const REACH = 6;

/** A line by its box: the one into it, or the one out of it. */
interface LineOf {
  k: number;
  into: boolean;
}

/** A part of the picture somebody means, with the pointer, the keyboard or
 * in any other way: a box, a circle or a line. */
export type Meant = Chosen | ({ kind: "line" } & LineOf);

/** A line of the picture, or the short one that leads back to rest. */
export interface Line extends LineOf {
  points: [number, number][];
  path: string;
  dead: boolean;
  /** The middle of the ball it ends in, where it leads back to rest. */
  ball?: [number, number];
}

const kept = new WeakMap<Drawn, Line[]>();

/** Every line of the picture, the ones back to rest included. */
export const allLines = (drawn: Drawn): Line[] => {
  const known = kept.get(drawn);
  if (known) return known;
  const dead = new Set(drawn.lines.filter((l) => l.dead).map((l) => l.k));
  const lines: Line[] = [
    ...drawn.lines,
    ...drawn.boxes
      .filter((box) => box.to === null)
      .map(({ k, at }): Line => {
        const x = at.x + at.width;
        const y = at.y + at.height / 2;
        return {
          k,
          into: false,
          points: [
            [x, y],
            [x + STUB, y],
          ],
          path: `M${x},${y} L${x + STUB},${y}`,
          dead: dead.has(k),
          ball: [x + STUB + BALL, y],
        };
      }),
  ];
  kept.set(drawn, lines);
  return lines;
};

/**
 * DanyWhere: the lines that belong to the part meant: a box's line in and
 * its line out, every line that ends or begins at a circle, a line itself.
 * None for nothing, or for what this picture doesn't have.
 */
export const linesOf = (drawn: Drawn, meant: Meant | null): Line[] => {
  if (!meant) return [];
  const all = allLines(drawn);
  if (meant.kind === "line")
    return all.filter((l) => l.k === meant.k && l.into === meant.into);
  const box = boxOf(drawn, meant);
  if (box) return all.filter((l) => l.k === box.k);
  const circle = circleOf(drawn, meant);
  if (!circle) return [];
  const n = circle.number;
  const begins = new Set(drawn.boxes.filter((b) => b.from === n).map(kOf));
  const ends = new Set(drawn.boxes.filter((b) => b.to === n).map(kOf));
  return all.filter((l) => (l.into ? begins : ends).has(l.k));
};
const kOf = (box: { k: number }) => box.k;

export const samePart = (a: Meant | null, b: Meant | null): boolean => {
  if (a === null || b === null) return a === b;
  if (a.kind === "circle") return b.kind === "circle" && a.id === b.id;
  if (a.kind === "box") return b.kind === "box" && a.k === b.k;
  return b.kind === "line" && a.k === b.k && a.into === b.into;
};

/**
 * DanyWhere: the one part whose lines stand out. The pointer's goes first,
 * as the last thing the person moved: a key pressed in the picture takes the
 * pointer off it until it moves again (`WorkflowPicture`). Then where the
 * keyboard stands in the picture, then its place in the list below.
 */
export const meantNow = (by: {
  pointed: Meant | null;
  stand: Meant | null;
  listed: Meant | null;
}): Meant | null => by.pointed ?? by.stand ?? by.listed;

/** How far `x`, `y` lies from the piece of a line from `a` to `b`, which
 * runs level or upright. */
const farFrom = (
  x: number,
  y: number,
  [ax, ay]: [number, number],
  [bx, by]: [number, number],
) =>
  Math.hypot(
    Math.max(Math.min(ax, bx) - x, 0, x - Math.max(ax, bx)),
    Math.max(Math.min(ay, by) - y, 0, y - Math.max(ay, by)),
  );

/**
 * DanyWhere: the part of the picture at `x`, `y` (its own units), shown at
 * `scale`: the box or circle there, else the nearest line within reach. It
 * is worked out from where things lie, so the thin lines need no area of
 * their own over the picture that a click could meet.
 */
export const partAt = (
  drawn: Drawn,
  x: number,
  y: number,
  scale: number,
): Meant | null => {
  const circle = drawn.states.find(
    ({ at }) =>
      Math.hypot(x - at.x - at.width / 2, y - at.y - at.height / 2) <=
      at.width / 2,
  );
  if (circle) return { kind: "circle", id: circle.id };
  const box = drawn.boxes.find(
    ({ at }) =>
      x >= at.x && x <= at.x + at.width && y >= at.y && y <= at.y + at.height,
  );
  if (box) return { kind: "box", k: box.k };
  let nearest: Line | null = null;
  let least = Math.max(REACH, REACH / scale);
  for (const line of allLines(drawn)) {
    const far = Math.min(
      ...line.points.slice(1).map((b, i) => farFrom(x, y, line.points[i], b)),
      line.ball
        ? Math.max(0, Math.hypot(x - line.ball[0], y - line.ball[1]) - BALL)
        : Infinity,
    );
    if (far > least || (nearest && far === least)) continue;
    nearest = line;
    least = far;
  }
  return nearest && { kind: "line", k: nearest.k, into: nearest.into };
};
