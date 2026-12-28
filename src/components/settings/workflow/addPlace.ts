/**
 * DanyWhere: where the "+" of a circle lies (`AddExitMark`): at its rim, over
 * neither its number and name nor a line, a box, another circle or a warning
 * triangle, in every picture and at every size of it. Worked out for the one circle it is shown
 * at, from where things lie: the picture is neither drawn nor laid out anew.
 */
import {
  nameLines,
  type Drawn,
  type DrawnAt,
  type DrawnCircle,
} from "@/lib/workflowDiagram/draw";
import { allLines, BALL } from "./belongingLines";

/** The radius of the "+" in the window's pixels, smaller where the full one
 * has no place, as in a picture made small. */
const RADII = [9, 7, 5];
/** How far around it a press still counts: 24 pixels across in all. It
 * reaches into the circle, so the pointer comes from there without a gap. */
export const AROUND_PLUS = 3;
/** What lies between the "+" and its circle, in pixels. */
const APART = 1;

/** How far a line reaches to either side, in the picture's own units: with the
 * jump it makes over others or its head, and by itself, for where there is no
 * place that far from it. */
const LINE_REACHES = [5, 1];
/** A line of a circle's name, as `draw.ts` writes it: its height, the most a
 * letter takes and what lies between name and circle. */
const NAME = { line: 16, letter: 9, gap: 4 };
/** How far the number reaches from the middle of its circle. */
const NUMBER = 9;

/** Around the circle, in degrees from its right, upwards: first where nothing
 * leaves it (right), enters it (left) or stands below it (its name). */
const AROUND = [
  60, 75, 45, 90, 105, 120, 135, 30, 150, 300, 315, 285, 270, 255, 240, 225,
  330, 210,
];

/** Where the "+" is, by its middle in the picture's pixels at `scale`. */
export interface PlusAt {
  x: number;
  y: number;
  r: number;
}

/** How deep a disc of radius `r` at `x`, `y` lies in the rectangle. */
const into = (x: number, y: number, r: number, at: DrawnAt): number => {
  const dx = Math.max(at.x - x, 0, x - at.x - at.width);
  const dy = Math.max(at.y - y, 0, y - at.y - at.height);
  return Math.max(0, r - Math.hypot(dx, dy));
};

/** Where the name of `state` stands, below its circle; undefined where it has
 * none. */
const nameAt = ({
  name,
  at,
}: Pick<DrawnCircle, "name" | "at">): DrawnAt | undefined => {
  if (!name) return undefined;
  const written = nameLines(name);
  const width =
    Math.max(...written.map((line) => [...line].length)) * NAME.letter;
  return {
    x: at.x + at.width / 2 - width / 2,
    y: at.y + at.height,
    width,
    height: NAME.gap + written.length * NAME.line,
  };
};

/** The circle of `state` with its name: what a field opened there leaves
 * free. */
export const circleWithName = (
  state: Pick<DrawnCircle, "name" | "at">,
): DrawnAt => {
  const name = nameAt(state);
  const { at } = state;
  if (!name) return at;
  const x = Math.min(at.x, name.x);
  return {
    x,
    y: at.y,
    width: Math.max(at.x + at.width, name.x + name.width) - x,
    height: name.y + name.height - at.y,
  };
};

/** What the "+" of `circle` is not to cover, in the picture's own units. */
const others = (drawn: Drawn, circle: DrawnCircle, reach: number) => {
  const lines: DrawnAt[] = allLines(drawn).flatMap(({ points }) =>
    points.slice(1).map(([x, y], i) => {
      const [x0, y0] = points[i];
      return {
        x: Math.min(x, x0) - reach,
        y: Math.min(y, y0) - reach,
        width: Math.abs(x - x0) + 2 * reach,
        height: Math.abs(y - y0) + 2 * reach,
      };
    }),
  );
  const boxes = drawn.boxes.map(({ at, to }) => ({
    ...at,
    width: at.width + (to === null ? 8 + 2 * BALL : 0),
  }));
  const names = drawn.states.flatMap((state) => nameAt(state) ?? []);
  const circles = drawn.states
    .filter(({ id }) => id !== circle.id)
    .map(({ at }) => at);
  return [...lines, ...boxes, ...names, ...circles];
};

/**
 * The place of the "+" at `circle` in the picture shown at `scale`: the first
 * of those around it that covers nothing, else a smaller one there, else one
 * on its rim, clear of the number. Where a picture is so small and full that none is free, the place that covers
 * least. `marks`: where the warning triangles are.
 */
export const plusPlace = (
  drawn: Drawn,
  circle: DrawnCircle,
  scale: number,
  marks: readonly DrawnAt[] = [],
): PlusAt => {
  const { at } = circle;
  const middle = { x: at.x + at.width / 2, y: at.y + at.height / 2 };
  const rim = at.width / 2;
  const placesAt = (far: number, r: number) =>
    AROUND.map((degrees): PlusAt => {
      const angle = (degrees * Math.PI) / 180;
      return {
        x: middle.x * scale + far * Math.cos(angle),
        y: middle.y * scale - far * Math.sin(angle),
        r,
      };
    });
  const places = [
    ...RADII.flatMap((r) => placesAt(rim * scale + APART + r, r)),
    ...RADII.filter((r) => (rim - NUMBER) * scale >= r).flatMap((r) =>
      placesAt(rim * scale, r),
    ),
  ];
  // Both the "+" and a triangle are pressed, so what is pressed of the one
  // keeps off the other.
  const apart = AROUND_PLUS / scale;
  const kept = marks.map((mark) => ({
    x: mark.x - apart,
    y: mark.y - apart,
    width: mark.width + 2 * apart,
    height: mark.height + 2 * apart,
  }));
  let best = places[0];
  for (const reach of LINE_REACHES) {
    const near = [...others(drawn, circle, reach), ...kept].filter(
      (one) => into(middle.x, middle.y, rim + 40 / scale, one) > 0,
    );
    let least = Infinity;
    for (const place of places) {
      const { x, y, r } = place;
      const pressed = r + AROUND_PLUS;
      const outside =
        Math.max(0, pressed - x) +
        Math.max(0, pressed - y) +
        Math.max(0, x + pressed - drawn.width * scale) +
        Math.max(0, y + pressed - drawn.height * scale);
      const covers = near.reduce(
        (sum, one) => sum + into(x / scale, y / scale, r / scale, one) * scale,
        // One out of the picture can't be pressed at all.
        outside * 100,
      );
      if (covers === 0) return place;
      if (covers < least) {
        least = covers;
        best = place;
      }
    }
  }
  return best;
};
