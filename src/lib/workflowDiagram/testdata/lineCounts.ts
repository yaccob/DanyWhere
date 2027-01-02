/**
 * What the checks count in a drawn picture: the corners of its lines, where
 * they cross, the corners that needn't be, and what touches. Read from the
 * places `draw` gives back, never by the drawer's own rules.
 */
import type { Drawn, DrawnAt } from "../draw";

export type Point = [number, number];
export interface Line {
  /** The box, and `>` before it for the line that leads to it. */
  name: string;
  points: Point[];
}

/** A line's corners without those where it only goes on. */
function clean(points: Point[]): Point[] {
  const out: Point[] = [];
  for (const p of points) {
    const a = out[out.length - 1],
      b = out[out.length - 2];
    if (a && same(a[0], p[0]) && same(a[1], p[1])) continue;
    if (
      a &&
      b &&
      ((same(a[0], b[0]) && same(a[0], p[0])) ||
        (same(a[1], b[1]) && same(a[1], p[1])))
    )
      out.pop();
    out.push(p);
  }
  return out;
}
const same = (a: number, b: number) => Math.abs(a - b) < 0.01;

/** What the lines join, by their number: the boxes, and the places of missing
 * ends, which lead nowhere. */
const joinedBy = (drawn: Drawn) =>
  new Map<number, { from: number; to: number | null; event: string }>([
    ...drawn.boxes.map((b) => [b.k, b] as const),
    ...drawn.missing.map(
      ({ k, from, key }) =>
        [k, { from, to: null, event: `missing end: ${key}` }] as const,
    ),
  ]);

/** Each line with its name: the circle, the box's event, the next circle. */
export function linesOf(drawn: Drawn): Line[] {
  const boxes = joinedBy(drawn);
  return drawn.lines.map(({ k, into, points }) => {
    const b = boxes.get(k)!;
    return {
      name: into
        ? `${b.from} → „${b.event}“`
        : `„${b.event}“ (${b.from}) → ${b.to}`,
      points: clean(points),
    };
  });
}

type Piece = [Point, Point];
const pieces = (points: Point[]): Piece[] =>
  points.slice(1).map((p, i) => [points[i], p]);
const flat = ([a, b]: Piece) => same(a[1], b[1]);
const between = (v: number, a: number, b: number) =>
  v > Math.min(a, b) + 0.01 && v < Math.max(a, b) - 0.01;

function crossingsOf(a: Point[], b: Point[]): Point[] {
  const at: Point[] = [];
  for (const p of pieces(a))
    for (const q of pieces(b)) {
      if (flat(p) === flat(q)) continue;
      const [h, v] = flat(p) ? [p, q] : [q, p];
      if (
        between(v[0][0], h[0][0], h[1][0]) &&
        between(h[0][1], v[0][1], v[1][1])
      )
        at.push([v[0][0], h[0][1]]);
    }
  return at;
}

export interface Pair {
  a: string;
  b: string;
  at: Point[];
}

/** Every two lines that cross, with the places. */
export function crossingPairs(lines: Line[]): Pair[] {
  return lines.flatMap((a, i) =>
    lines.slice(i + 1).flatMap((b) => {
      const at = crossingsOf(a.points, b.points);
      return at.length ? [{ a: a.name, b: b.name, at }] : [];
    }),
  );
}

export const cornersOf = (lines: Line[]) =>
  lines.reduce((n, l) => n + l.points.length - 2, 0);

/** The room an arrow's head takes (`draw.ts`, the marker at 1.2 px). */
const HEAD = { long: 8.4, half: 4.2 };
/** What the drawer keeps free at least between two lines, and between a
 * line and what it only passes. */
const LINES_APART = 9.9,
  PAST = 11.9;

const box = (at: DrawnAt, ball: boolean): DrawnAt => ({
  ...at,
  width: at.width + (ball ? 18 : 0),
});

/** Every node with its room, a box with the ball of its way to rest. */
const nodesOf = (drawn: Drawn): { name: string; at: DrawnAt }[] => [
  ...drawn.boxes.map((b) => ({
    name: `box ${b.from} „${b.event}“`,
    at: box(b.at, b.to === null),
  })),
  ...drawn.missing.map((m) => ({
    name: `missing end ${m.from} „${m.key}“`,
    at: box(m.at, false),
  })),
  ...drawn.states.map((s) => ({ name: `circle ${s.number}`, at: s.at })),
];

/** How near a piece comes to a node, 0 where it touches. */
function apart(p: Piece, at: DrawnAt): number {
  const gap = (a: number, b: number, from: number, to: number) =>
    Math.max(0, from - Math.max(a, b), Math.min(a, b) - to);
  const dx = gap(p[0][0], p[1][0], at.x, at.x + at.width),
    dy = gap(p[0][1], p[1][1], at.y, at.y + at.height);
  return Math.hypot(dx, dy);
}

const head = (points: Point[]): DrawnAt => {
  const [x, y] = points[points.length - 1];
  return {
    x: x - HEAD.long,
    y: y - HEAD.half,
    width: HEAD.long,
    height: 2 * HEAD.half,
  };
};
const meet = (a: DrawnAt, b: DrawnAt, room = 0) =>
  a.x < b.x + b.width + room &&
  b.x < a.x + a.width + room &&
  a.y < b.y + b.height + room &&
  b.y < a.y + a.height + room;

/** Two pieces that run beside each other nearer than `room`. */
const beside = (p: Piece, q: Piece, room: number) => {
  if (flat(p) !== flat(q)) return false;
  const [along, across] = flat(p) ? [0, 1] : [1, 0];
  const from = Math.max(
      Math.min(p[0][along], p[1][along]),
      Math.min(q[0][along], q[1][along]),
    ),
    to = Math.min(
      Math.max(p[0][along], p[1][along]),
      Math.max(q[0][along], q[1][along]),
    );
  return from < to - 0.01 && Math.abs(p[0][across] - q[0][across]) < room;
};

/** Everything in the picture that touches or comes too near. */
export function touching(drawn: Drawn): string[] {
  const lines = linesOf(drawn),
    nodes = nodesOf(drawn);
  const wrong: string[] = [];
  nodes.forEach((n, i) => {
    for (const m of nodes.slice(i + 1))
      if (meet(n.at, m.at, 13.9 - 0.01) && !beside2(n.at, m.at))
        wrong.push(`${n.name} and ${m.name}`);
  });
  lines.forEach((l, i) => {
    const ps = pieces(l.points);
    for (const n of nodes) {
      const own = ownEnds(l.points, n.at);
      ps.forEach((p, k) => {
        if (own.start && k === 0) return;
        if (own.end && k === ps.length - 1) return;
        if (apart(p, n.at) < PAST) wrong.push(`${l.name} and ${n.name}`);
      });
    }
    for (const m of lines.slice(i + 1)) {
      if (
        ps.some((p) => pieces(m.points).some((q) => beside(p, q, LINES_APART)))
      )
        wrong.push(`${l.name} beside ${m.name}`);
      if (meet(head(l.points), head(m.points)))
        wrong.push(`the heads of ${l.name} and ${m.name}`);
    }
    for (const m of lines)
      if (
        m !== l &&
        pieces(m.points).some((q) => apart(q, head(l.points)) === 0)
      )
        wrong.push(`${m.name} and the head of ${l.name}`);
  });
  return wrong;
}
/** Two nodes in different columns: only what is one above the other has to
 * keep the drawer's room. */
const beside2 = (a: DrawnAt, b: DrawnAt) =>
  (a.x + a.width <= b.x || b.x + b.width <= a.x) && !meet(a, b);

function ownEnds(points: Point[], at: DrawnAt) {
  const on = ([x, y]: Point) =>
    x > at.x - 0.1 &&
    x < at.x + at.width + 0.1 &&
    y > at.y - 0.1 &&
    y < at.y + at.height + 0.1;
  return { start: on(points[0]), end: on(points[points.length - 1]) };
}

/** Where a line may leave or reach a circle: within this part of its
 * radius above and below the middle (`draw.ts`, the check "port"). */
const REACH = 0.9;

/**
 * The lines with two corners that needn't be: two of its level pieces lie
 * at one height as soon as the upright one between them is moved away,
 * by moving one of them (a piece within the line, or one at a circle, whose
 * end moves along the circle, and so do the ends that mirror it), with no
 * crossing more, nothing touched and no step so low that it looks like a slip.
 */
export function needlessCorners(drawn: Drawn): string[] {
  const lines = linesOf(drawn),
    nodes = nodesOf(drawn);
  const boxes = joinedBy(drawn);
  const circles = drawn.lines.map(({ k, into }) => {
    const b = boxes.get(k)!;
    return drawn.states.find((s) => s.number === (into ? b.from : b.to))!.at;
  });
  const all = lines.map((l) => l.points);
  return lines.flatMap((line, i) => {
    const { into } = drawn.lines[i];
    // The lines at either side of its circle, its own side first.
    const sideOf = (j: number) => {
      const [x] = all[j][drawn.lines[j].into ? 0 : all[j].length - 1];
      return x > circles[i].x + circles[i].width / 2;
    };
    const sides = [true, false].map((own) =>
      lines.flatMap((_, j) =>
        circles[j] === circles[i] && (sideOf(j) === sideOf(i)) === own
          ? [{ j, out: drawn.lines[j].into }]
          : [],
      ),
    );
    const needless = straighter(line.points, circles[i], into)
      .map((way) => mirrored(all, i, way, sides, circles[i], into))
      .some((changed) => changed !== null && fine(all, changed, nodes));
    return needless ? [line.name] : [];
  });
}

/** The height of a line's lowest step, at most the one a step should have. */
const lowest = (points: Point[]) =>
  Math.min(
    8,
    ...pieces(points)
      .filter((p) => !flat(p))
      .map(([a, b]) => Math.abs(a[1] - b[1])),
  );

/** Whether the picture is as good with the lines `changed`: no crossing
 * more, no two lines that then cross more than once, and they keep their distance from everything. */
function fine(
  all: Point[][],
  changed: Map<number, Point[]>,
  nodes: { at: DrawnAt }[],
): boolean {
  let more = 0;
  for (const [i, points] of changed) {
    const ps = pieces(points);
    if (lowest(points) < lowest(all[i]) - 0.01) return false;
    for (const n of nodes) {
      const own = ownEnds(points, n.at);
      if (
        ps.some(
          (p, at) =>
            !(own.start && at === 0) &&
            !(own.end && at === ps.length - 1) &&
            apart(p, n.at) < PAST,
        )
      )
        return false;
    }
    for (let j = 0; j < all.length; j++) {
      if (j === i || (changed.has(j) && j < i)) continue;
      const other = changed.get(j) ?? all[j];
      const is = crossingsOf(points, other).length,
        was = crossingsOf(all[i], all[j]).length;
      if (is > 1 && is > was) return false;
      more += is - was;
      const qs = pieces(other);
      if (
        ps.some((p) => qs.some((q) => beside(p, q, LINES_APART))) ||
        meet(head(points), head(other)) ||
        ps.some((p) => apart(p, head(other)) === 0) ||
        qs.some((q) => apart(q, head(points)) === 0)
      )
        return false;
    }
  }
  return more <= 0;
}

/** How far apart the ends at one side of a circle lie. */
const ENDS_APART = 10;

/** A line whose end at the circle (its first one with `into`) lies at `y`;
 * null where the circle's edge doesn't reach. */
function endAt(
  points: Point[],
  y: number,
  circle: DrawnAt,
  into: boolean,
): Point[] | null {
  const r = circle.width / 2,
    dy = y - circle.y - r;
  if (Math.abs(dy) >= r * REACH) return null;
  const dx = Math.sqrt(r * r - dy * dy);
  const p = points.map(([x, h]): Point => [x, h]);
  const [end, next] = into ? [0, 1] : [p.length - 1, p.length - 2];
  p[end] = [circle.x + r + (into ? dx : -dx), y];
  p[next][1] = y;
  return p;
}

/** The lines that change when line `i` goes the way `way`: itself, and where
 * its end at the circle moves, those whose ends mirror it, at its side and
 * where as many are at the other, there too, and the next ones, which give way
 * as far as they must; null where one of them can't. `sides`: the lines at its
 * side of the circle, then those at the other, with whether they lead out. */
function mirrored(
  all: Point[][],
  i: number,
  way: Point[],
  sides: { j: number; out: boolean }[][],
  circle: DrawnAt,
  into: boolean,
): Map<number, Point[]> | null {
  const end = (points: Point[], out: boolean) =>
    points[out ? 0 : points.length - 1][1];
  const changed = new Map([[i, way]]);
  let by = end(way, into) - end(all[i], into);
  const down = Math.sign(by);
  const rows = sides.map((side) =>
    side
      .map((line) => ({ ...line, y: end(all[line.j], line.out) }))
      .sort((a, b) => a.y - b.y),
  );
  const own = rows[0];
  for (let k = own.findIndex(({ j }) => j === i); by * down > 0.01; k += down) {
    const across = own.length - 1 - k;
    // One in the middle mirrors itself, and two keep their distance.
    const apart = (own[across].y - by - own[k].y - by) * Math.sign(across - k);
    if (apart < ENDS_APART - 0.01) return null;
    for (const row of rows.filter(({ length }) => length === own.length))
      for (const [{ j, out, y }, to] of [
        [row[k], by],
        [row[across], -by],
      ] as const) {
        if (j === i) continue;
        // A line that runs straight to its box can't move its end alone.
        const moved =
          all[j].length > 2 ? endAt(all[j], y + to, circle, out) : null;
        if (!moved) return null;
        changed.set(j, clean(moved));
      }
    const next = own[k + down];
    by = next ? own[k].y + by + down * ENDS_APART - next.y : 0;
  }
  return changed;
}

/** The ways of a line with two corners less: a level piece moved to the
 * height of the next or the one before. */
function straighter(
  points: Point[],
  circle: DrawnAt,
  into: boolean,
): Point[][] {
  const last = points.length - 1;
  const ways: Point[][] = [];
  const moved = (from: number, y: number): Point[] | null => {
    const atStart = from === 0,
      atEnd = from + 1 === last;
    // The end at the box stays where the box has it.
    if ((atStart && !into) || (atEnd && into)) return null;
    if (atStart || atEnd) {
      const way = endAt(points, y, circle, into);
      return way && clean(way);
    }
    const p = points.map(([x, h]): Point => [x, h]);
    p[from][1] = y;
    p[from + 1][1] = y;
    return clean(p);
  };
  for (let i = 0; i + 3 <= last; i++) {
    if (!same(points[i][1], points[i + 1][1])) continue;
    const up = points[i + 2][1] === points[i + 3][1];
    if (!up) continue;
    // A piece that runs back can't become part of one that runs on.
    if (
      Math.sign(points[i + 1][0] - points[i][0]) !==
      Math.sign(points[i + 3][0] - points[i + 2][0])
    )
      continue;
    for (const way of [moved(i, points[i + 2][1]), moved(i + 2, points[i][1])])
      if (way) ways.push(way);
  }
  return ways;
}

export interface Counts {
  corners: number;
  crossings: number;
  needless: string[];
  /** Pairs of lines that cross more than once. */
  twice: Pair[];
  width: number;
  height: number;
}

export function countsOf(drawn: Drawn): Counts {
  const lines = linesOf(drawn),
    pairs = crossingPairs(lines);
  return {
    corners: cornersOf(lines),
    crossings: pairs.reduce((n, p) => n + p.at.length, 0),
    needless: needlessCorners(drawn),
    twice: pairs.filter((p) => p.at.length > 1),
    width: drawn.width,
    height: drawn.height,
  };
}
