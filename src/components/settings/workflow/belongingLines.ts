import type { Drawn, DrawnBox, DrawnCircle } from "@/lib/workflowDiagram/draw";
import { boxOf, circleOf, type Chosen } from "./followPicture";

/** How much of its colour a part keeps that recedes, in a picture shown at
 * `scale`: clearly less than what stays, which gets no thicker, and still to
 * be seen on light and dark. A picture made small, as a large one is that fits
 * its window, draws its lines thinner than a pixel, which is pale already. */
export const asideAt = (scale: number) =>
  Math.min(0.4, Math.max(0.3, 0.12 / scale));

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

/** What stays as it is with a part while the rest recedes: the lines of its
 * ways, and the boxes and circles these lead through, the part itself among
 * them. */
export interface Ways {
  lines: Line[];
  boxes: DrawnBox[];
  circles: DrawnCircle[];
}

const NOTHING: Ways = { lines: [], boxes: [], circles: [] };

/** A box or a circle of the picture, by its number there. */
type Stop = `box ${number}` | `circle ${number}`;

/** A line as a step from one stop to the next. */
interface Step {
  line: Line;
  from: Stop;
  to: Stop;
}

interface Steps {
  /** The steps that begin at a stop, and those that end there. */
  on: Map<Stop, Step[]>;
  back: Map<Stop, Step[]>;
  rest: Stop;
}

const keptSteps = new WeakMap<Drawn, Steps>();

const stepsOf = (drawn: Drawn): Steps => {
  const known = keptSteps.get(drawn);
  if (known) return known;
  const rest: Stop = `circle ${
    drawn.states.find((state) => state.circles.includes(0))?.number ?? 0
  }`;
  const steps: Steps = { on: new Map(), back: new Map(), rest };
  const add = (to: Map<Stop, Step[]>, stop: Stop, step: Step) => {
    const there = to.get(stop);
    if (there) there.push(step);
    else to.set(stop, [step]);
  };
  const boxes = new Map<number, { from: number; to: number | null }>([
    ...drawn.boxes.map((box) => [box.k, box] as const),
    // Nothing leads on from the place of a missing end, only up to it.
    ...drawn.missing.map(({ k, from }) => [k, { from, to: null }] as const),
  ]);
  for (const line of allLines(drawn)) {
    const box = boxes.get(line.k);
    if (!box) continue;
    const own: Stop = `box ${line.k}`;
    const step: Step = line.into
      ? { line, from: `circle ${box.from}`, to: own }
      : { line, from: own, to: box.to === null ? rest : `circle ${box.to}` };
    add(steps.on, step.from, step);
    add(steps.back, step.to, step);
  }
  keptSteps.set(drawn, steps);
  return steps;
};

/**
 * DanyWhere: every way that leads to the part meant and on from it, over all
 * its steps (user, 2026-12-27). A way ends where it comes to rest: every
 * part leads back there and is reached from there, so the whole picture
 * would stay at each of them. From rest itself the ways go on. Each stop is
 * taken up once in each direction, so ways that run in a circle come to an
 * end. A line's are itself and its two ends; nothing and what this picture
 * doesn't have have none.
 */
export const waysOf = (drawn: Drawn, meant: Meant | null): Ways => {
  if (!meant) return NOTHING;
  if (meant.kind === "line") {
    const own = allLines(drawn).filter(
      (l) => l.k === meant.k && l.into === meant.into,
    );
    const boxes = drawn.boxes.filter(({ k }) => own.some((l) => l.k === k));
    const ends = [
      ...boxes.map(({ from, to }) => (meant.into ? from : (to ?? 0))),
      ...drawn.missing
        .filter(({ k }) => own.some((l) => l.k === k))
        .map(({ from }) => from),
    ];
    return {
      lines: own,
      boxes,
      circles: drawn.states.filter(({ number }) => ends.includes(number)),
    };
  }
  const box = boxOf(drawn, meant);
  const circle = circleOf(drawn, meant);
  if (!box && !circle) return NOTHING;
  const start: Stop = box ? `box ${box.k}` : `circle ${circle!.number}`;
  const { on, back, rest } = stepsOf(drawn);
  const lines = new Set<Line>();
  const stops = new Set<Stop>([start]);
  const walk = (steps: Map<Stop, Step[]>, next: "from" | "to") => {
    const seen = new Set<Stop>([start]);
    const open: Stop[] = [start];
    for (let stop = open.pop(); stop; stop = open.pop())
      for (const step of steps.get(stop) ?? []) {
        lines.add(step.line);
        const there = step[next];
        if (seen.has(there)) continue;
        seen.add(there);
        stops.add(there);
        if (there !== rest) open.push(there);
      }
  };
  walk(on, "to");
  walk(back, "from");
  return {
    lines: allLines(drawn).filter((line) => lines.has(line)),
    boxes: drawn.boxes.filter(({ k }) => stops.has(`box ${k}`)),
    circles: drawn.states.filter(({ number }) => stops.has(`circle ${number}`)),
  };
};

/** What stays as it is after a change that changed `boxes`: these, with the
 * line into each and the one out of it, and the circles they lead between. */
export const waysAt = (drawn: Drawn, boxes: ReadonlySet<number>): Ways => {
  const own = drawn.boxes.filter(({ k }) => boxes.has(k));
  const ends = new Set(own.flatMap(({ from, to }) => [from, to ?? 0]));
  return {
    lines: allLines(drawn).filter(({ k }) => boxes.has(k)),
    boxes: own,
    circles: drawn.states.filter(({ number }) => ends.has(number)),
  };
};

export const samePart = (a: Meant | null, b: Meant | null): boolean => {
  if (a === null || b === null) return a === b;
  if (a.kind === "circle") return b.kind === "circle" && a.id === b.id;
  if (a.kind === "box") return b.kind === "box" && a.k === b.k;
  return b.kind === "line" && a.k === b.k && a.into === b.into;
};

/**
 * DanyWhere: the one part whose ways stay while the rest recedes. The
 * pointer's goes first, as the last thing the person moved: a key pressed in
 * the picture takes the pointer off it until it moves again
 * (`WorkflowPicture`). Then where the keyboard stands in the picture, then its
 * place in the list below, then the box or circle whose field is open.
 */
export const meantNow = (by: {
  pointed: Meant | null;
  stand: Meant | null;
  listed: Meant | null;
  chosen: Meant | null;
}): Meant | null => by.pointed ?? by.stand ?? by.listed ?? by.chosen;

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
