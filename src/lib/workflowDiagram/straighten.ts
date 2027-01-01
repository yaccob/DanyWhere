/**
 * Takes the needless steps out of the picture's lines after ELK laid it out.
 *
 * ELK sets a node where its lines climb least in all (the network simplex),
 * and for that sum a box between two circles of different heights may stand
 * anywhere between them: it then has a step on either side where one would
 * do. A line's end at a circle also has its place before ELK sets the
 * nodes. ELK's own remedies cost more than they give: ends set freely
 * (`nodeFlexibility`) leave the circles' edges and make some pictures higher
 * or give them more corners, and the other placement (`BRANDES_KOEPF`) makes
 * a picture up to a quarter higher.
 *
 * So each step of a line is asked whether what lies on one side of it can
 * be drawn at the other side's height: a stretch of the line, its end at a
 * circle (which slides along the circle's edge, the ends beside it giving
 * way), or the box or circle it ends at, with what hangs on that by straight
 * lines and what it would come too near. A circle's ends on one side always
 * lie around its middle, so one alone meets it there. A move is made only
 * where the picture has fewer corners after it, no more crossings, and every
 * distance ELK was asked for. So no picture gets worse by it. The nodes keep
 * their column and their order in it, thus the circles their numbers, the
 * lines their uprights' places, and the picture its size.
 */
import type { ElkNode } from "./draw";

/** The least distances between what ELK sets, as it is asked for them. */
export const SPACING = {
  node: 14,
  /** Between two circles of a stored workflow: each may have a frame, a warning at its upper
   * right and a number to read, which two boxes side by side don't. */
  circle: 32,
  edge: 10,
  edgeNode: 12,
  port: 10,
};

/** The room a crossing's jump needs on its flat stretch: to a corner or the
 * line's beginning, and to its head. */
export interface JumpRoom {
  corner: number;
  head: number;
}

/** How far from its middle a line may meet a circle, of its radius. */
const REACH = 0.899;
/** What a unit away from a circle's middle weighs against one a box goes. */
const AWAY = 2;
/** A step lower than this looks like a slip: none gets as low by a move. */
const LOW = 8;
const E = 0.01;

interface Room {
  x: number;
  y: number;
  w: number;
  h: number;
}

interface Node extends Room {
  circle: boolean;
  /** The room it asks for to the nodes above and below it, 0 where it asks
   * for none of its own. */
  apart: number;
  /** What it takes up, `y` counted from its own: itself, then its labels
   * (a circle's name below it). */
  rooms: Room[];
  /** The lines at its left and at its right, each from top to bottom, which
   * no move changes. */
  left: Line[];
  right: Line[];
  /** The next nodes of its column, above it and below it, each with how far
   * apart the two heights are at least. */
  above: { o: Node; least: number }[];
  below: { o: Node; least: number }[];
  /** The lines that pass its column. */
  passing: Line[];
}

/** A line's shape: the heights of its flat stretches, and where the
 * uprights between them stand. */
interface Shape {
  ys: number[];
  xs: number[];
}

interface Line extends Shape {
  from: Node;
  to: Node;
  x0: number;
  x1: number;
  /** What its uprights and stretches can come near. */
  nodes: Node[];
  lines: Line[];
}

/** What a move draws elsewhere. */
interface Move {
  nodes: Map<Node, number>;
  lines: Map<Line, Shape>;
}

const same = (a: number, b: number) => Math.abs(a - b) < E;

/** A line joins a circle and a box: the circle, the lines that lie beside it
 * there, and where a shape of it ends there. */
const circleOf = (l: Line) => (l.from.circle ? l.from : l.to);
const rowAt = (l: Line, n: Node) =>
  (l.from === n ? l.x0 : l.x1) < n.x + n.w / 2 ? n.left : n.right;
const rowOf = (l: Line) => rowAt(l, circleOf(l));
const endOf = (l: Line, { ys }: Shape) => ys[l.from.circle ? 0 : ys.length - 1];

/** A shape without its uprights of no height. */
function joined({ ys, xs }: Shape): Shape {
  if (xs.every((_, i) => !same(ys[i], ys[i + 1]))) return { ys, xs };
  const out: Shape = { ys: [ys[0]], xs: [] };
  xs.forEach((x, i) => {
    if (same(ys[i], ys[i + 1])) return;
    out.ys.push(ys[i + 1]);
    out.xs.push(x);
  });
  return out;
}

/** Where a line's flat stretch `i` begins and ends, in its direction. */
const begins = (l: Line, s: Shape, i: number) => (i ? s.xs[i - 1] : l.x0);
const ends = (l: Line, s: Shape, i: number) =>
  i < s.xs.length ? s.xs[i] : l.x1;

const overlap = (a: number, b: number, c: number, d: number) =>
  Math.min(Math.max(a, b), Math.max(c, d)) -
  Math.max(Math.min(a, b), Math.min(c, d));

/** How often the flat stretches of `a` cross uprights of `b`. */
function jumpsOf(a: Line, as: Shape, b: Shape): number {
  let n = 0;
  for (let i = 0; i < as.ys.length; i++) {
    const y = as.ys[i],
      from = begins(a, as, i),
      to = ends(a, as, i);
    for (let j = 0; j < b.xs.length; j++)
      if (from < b.xs[j] !== to < b.xs[j] && b.ys[j] < y !== b.ys[j + 1] < y)
        n++;
  }
  return n;
}
/** The height of a shape's lowest step, at most the one a step keeps. */
const lowest = ({ ys, xs }: Shape) =>
  Math.min(LOW, ...xs.map((_, i) => Math.abs(ys[i] - ys[i + 1])));
const crossings = (a: Line, as: Shape, b: Line, bs: Shape) =>
  jumpsOf(a, as, bs) + jumpsOf(b, bs, as);

/** Whether an upright of `b` passes `a`'s flat stretches at a distance, or
 * crosses them with room for the jump. */
function jumpsFit(a: Line, as: Shape, b: Shape, room: JumpRoom): boolean {
  const near = SPACING.edge - E;
  for (let i = 0; i < as.ys.length; i++) {
    const y = as.ys[i],
      from = begins(a, as, i),
      to = ends(a, as, i),
      way = to > from ? 1 : -1;
    for (let j = 0; j < b.xs.length; j++) {
      const before = (b.xs[j] - from) * way,
        after = (to - b.xs[j]) * way;
      if (before <= -near || after <= -near) continue;
      const over = y - Math.min(b.ys[j], b.ys[j + 1]),
        under = Math.max(b.ys[j], b.ys[j + 1]) - y;
      if (over <= -near || under <= -near) continue;
      const head = i === as.xs.length ? room.head : room.corner;
      if (over < near || under < near) return false;
      if (before < room.corner || after < head) return false;
    }
  }
  return true;
}

/** How close two lines run beside each other: the least distance between
 * two stretches or two uprights of them, at most the one they keep. */
function between(a: Line, as: Shape, b: Line, bs: Shape): number {
  let least = SPACING.edge;
  for (let i = 0; i < as.ys.length; i++)
    for (let j = 0; j < bs.ys.length; j++) {
      const d = Math.abs(as.ys[i] - bs.ys[j]);
      if (
        d < least &&
        overlap(
          begins(a, as, i),
          ends(a, as, i),
          begins(b, bs, j),
          ends(b, bs, j),
        ) >
          E - SPACING.edge
      )
        least = d;
    }
  for (let i = 0; i < as.xs.length; i++)
    for (let j = 0; j < bs.xs.length; j++) {
      const d = Math.abs(as.xs[i] - bs.xs[j]);
      if (
        d < least &&
        overlap(as.ys[i], as.ys[i + 1], bs.ys[j], bs.ys[j + 1]) >
          E - SPACING.edge
      )
        least = d;
    }
  return least;
}

/** Whether a line passes the node at the height `y` and its labels at a
 * distance; one that begins or ends there only touches it with that end. */
const passes = (l: Line, s: Shape, n: Node, y: number): boolean =>
  n.rooms.every((room) => passesRoom(l, s, n, room, y));

function passesRoom(l: Line, s: Shape, n: Node, r: Room, y: number): boolean {
  const near = SPACING.edgeNode - E;
  const top = y + r.y - near,
    bottom = y + r.y + r.h + near;
  for (let i = 0; i < s.ys.length; i++) {
    if (s.ys[i] <= top || s.ys[i] >= bottom) continue;
    const a = begins(l, s, i),
      b = ends(l, s, i);
    // Away from its box, or into it, never through it.
    if (l.from === n && i === 0 && b > a) continue;
    if (l.to === n && i === s.ys.length - 1 && b > a) continue;
    if (overlap(a, b, r.x, r.x + r.w) > 0) return false;
  }
  for (let i = 0; i < s.xs.length; i++)
    if (
      s.xs[i] > r.x - near &&
      s.xs[i] < r.x + r.w + near &&
      overlap(s.ys[i], s.ys[i + 1], top, bottom) > 0
    )
      return false;
  return true;
}

/** The labels of a node as ELK placed them, counted from its corner. */
const labelsOf = (n: ElkNode) =>
  ((n as { labels?: Label[] }).labels ?? []).filter((l) => l.width && l.height);
interface Label {
  x?: number;
  y?: number;
  width?: number;
  height?: number;
}

/** How much lower than `upper` the node `lower` has to lie at least; null
 * where neither is above the other. */
function leastBelow(upper: Node, lower: Node): number | null {
  const room = Math.max(SPACING.node, upper.apart, lower.apart);
  let least: number | null = null;
  for (const a of upper.rooms)
    for (const b of lower.rooms) {
      if (overlap(a.x, a.x + a.w, b.x, b.x + b.w) <= -SPACING.node) continue;
      const apart = a.y + a.h - b.y + room;
      if (least === null || apart > least) least = apart;
    }
  return least;
}

/** ELK's layout as nodes and lines, each knowing what it can come near:
 * nothing ever leaves its column. */
function read(layout: ElkNode): { nodes: Node[]; lines: Line[] } {
  const byId = new Map<string, Node>();
  for (const n of layout.children!)
    byId.set(n.id, {
      circle: n.id.startsWith("s"),
      apart: n.layoutOptions?.["elk.spacing.individual"] ? SPACING.circle : 0,
      x: n.x!,
      y: n.y!,
      w: n.width!,
      h: n.height!,
      rooms: [
        { x: n.x!, y: 0, w: n.width!, h: n.height! },
        ...labelsOf(n).map((label) => ({
          x: n.x! + (label.x ?? 0),
          y: label.y ?? 0,
          w: label.width!,
          h: label.height!,
        })),
      ],
      left: [],
      right: [],
      above: [],
      below: [],
      passing: [],
    });
  const owner = new Map(
    layout.children!.flatMap((n) =>
      (n.ports ?? []).map((p) => [p.id, byId.get(n.id)!]),
    ),
  );
  const lines = layout.edges!.map((e): Line => {
    const { startPoint, endPoint, bendPoints } = e.sections![0];
    const points = [startPoint, ...(bendPoints ?? []), endPoint];
    const shape: Shape = { ys: [startPoint.y], xs: [] };
    points.slice(1).forEach(({ x, y }, i) => {
      if (same(y, points[i].y)) return;
      shape.ys.push(y);
      shape.xs.push(x);
    });
    return {
      ...shape,
      from: owner.get(e.sources[0])!,
      to: owner.get(e.targets[0])!,
      x0: startPoint.x,
      x1: endPoint.x,
      nodes: [],
      lines: [],
    };
  });
  const nodes = [...byId.values()];
  const downwards = [...nodes].sort((a, b) => a.y - b.y);
  downwards.forEach((n, i) => {
    for (const o of downwards.slice(i + 1)) {
      const least = leastBelow(n, o);
      if (least === null) continue;
      // One between the two keeps them apart already.
      if (n.below.some((k) => k.least + (leastBelow(k.o, o) ?? NaN) >= least))
        continue;
      n.below.push({ o, least });
      o.above.push({ o: n, least });
    }
  });
  const reach = (l: Line) => {
    const xs = [l.x0, l.x1, ...l.xs];
    return [Math.min(...xs), Math.max(...xs)];
  };
  const reaches = new Map(lines.map((l) => [l, reach(l)]));
  for (const l of lines) {
    for (const n of [l.from, l.to]) rowAt(l, n).push(l);
    const [x0, x1] = reaches.get(l)!;
    for (const n of nodes)
      if (
        n.rooms.some((r) => overlap(x0, x1, r.x, r.x + r.w) > -SPACING.edgeNode)
      ) {
        l.nodes.push(n);
        n.passing.push(l);
      }
    for (const o of lines) {
      const [o0, o1] = reaches.get(o)!;
      if (o !== l && overlap(x0, x1, o0, o1) > -SPACING.edge) l.lines.push(o);
    }
  }
  for (const { left, right } of nodes)
    for (const row of [left, right])
      row.sort((a, b) => endOf(a, a) - endOf(b, b));
  return { nodes, lines };
}

/** Straightens `layout`, whose lines ELK routed from left to right. */
export function straighten(layout: ElkNode, room: JumpRoom): void {
  const { nodes, lines } = read(layout);
  const height = layout.height!;
  const inside = (y0: number, y1: number) => y0 > -E && y1 < height + E;
  const staysInside = (n: Node, y: number) =>
    n.rooms.every((r) => inside(y + r.y, y + r.y + r.h));

  const shapeIn = (m: Move, l: Line): Shape => m.lines.get(l) ?? l;
  const heightIn = (m: Move, n: Node) => m.nodes.get(n) ?? n.y;
  /** How far from its circle's middle a line ends. */
  const offOf = (m: Move, l: Line) =>
    endOf(l, shapeIn(m, l)) - heightIn(m, circleOf(l)) - circleOf(l).h / 2;
  const still: Move = { nodes: new Map(), lines: new Map() };

  /** Draws the stretch `i` of a line at `y`; false where the move already
   * drew it elsewhere. */
  function draw(m: Move, l: Line, i: number, y: number): boolean {
    let s = m.lines.get(l);
    if (!s) m.lines.set(l, (s = { ys: l.ys.slice(), xs: l.xs }));
    if (!same(s.ys[i], l.ys[i]) && !same(s.ys[i], y)) return false;
    s.ys[i] = y;
    return true;
  }

  /** Whether the ends beside that of a line, and it, lie on the circle's edge
   * around its middle. */
  function around(m: Move, l: Line): boolean {
    const row = rowOf(l),
      top = offOf(m, row[0]),
      bottom = offOf(m, row[row.length - 1]),
      edge = (REACH * circleOf(l).h) / 2 + E;
    return top < E && bottom > -E && top > -edge && bottom < edge;
  }

  /** Moves a node by `by`, with the end of every line there, every node on a
   * straight one that can't slide along its circle, and every node above and
   * below as far as it has to give way. */
  function carry(m: Move, node: Node, by: number): boolean {
    const todo: [Node, number][] = [[node, node.y + by]];
    for (let next = todo.pop(); next; next = todo.pop()) {
      const [n, y] = next;
      if (m.nodes.has(n)) {
        if (!same(m.nodes.get(n)!, y)) return false;
        continue;
      }
      if (!staysInside(n, y)) return false;
      m.nodes.set(n, y);
      for (const l of [...n.left, ...n.right]) {
        const begins = l.from === n;
        const end = begins ? 0 : l.ys.length - 1;
        if (!draw(m, l, end, l.ys[end] + y - n.y)) return false;
        if (l.xs.length || (!n.circle && around(m, l))) continue;
        const other = begins ? l.to : l.from;
        todo.push([other, other.y + y - n.y]);
      }
      for (const { o, least } of n.above)
        if (heightIn(m, o) > y - least + E) todo.push([o, y - least]);
      for (const { o, least } of n.below)
        if (heightIn(m, o) < y + least - E) todo.push([o, y + least]);
    }
    return true;
  }

  /** Lets the ends beside one the move slid along its circle give way as far
   * as they must: a line with a step keeps it, only its end moves. Whether
   * all of them then lie around the middle and keep apart. */
  function endsFit(m: Move): boolean {
    const drawn = new Set(m.lines.keys());
    const slid = [...drawn].filter((l) => !same(offOf(m, l), offOf(still, l)));
    return [...new Set(slid.map(rowOf))].every((row) => {
      for (const side of [1, -1]) {
        let least = -Infinity;
        for (const l of side > 0 ? row : [...row].reverse()) {
          const { ys, xs } = shapeIn(m, l);
          if (endOf(l, { ys, xs }) * side < least - E) {
            if (drawn.has(l) || !xs.length) return false;
            const moved = ys.slice();
            moved[l.from.circle ? 0 : ys.length - 1] = least * side;
            m.lines.set(l, { ys: moved, xs });
          } else if (!drawn.has(l)) continue;
          least = endOf(l, shapeIn(m, l)) * side + SPACING.port;
        }
      }
      return around(m, row[0]);
    });
  }

  /** Whether the lines keep their distances and cross no more than before,
   * no two of them more than once where they didn't. */
  function linesFit(m: Move): boolean {
    let more = 0;
    for (const [l, s] of m.lines) {
      if (!inside(Math.min(...s.ys), Math.max(...s.ys))) return false;
      if (lowest(s) < lowest(l) - E) return false;
      if (!l.nodes.every((n) => passes(l, s, n, heightIn(m, n)))) return false;
    }
    for (const [n, y] of m.nodes)
      if (!n.passing.every((l) => m.lines.has(l) || passes(l, l, n, y)))
        return false;
    for (const [l, s] of m.lines)
      for (const o of l.lines) {
        const os = shapeIn(m, o);
        // ELK itself lets a corner come a little closer to a line.
        const d = between(l, s, o, os);
        if (d < SPACING.edge - E && d < between(l, l, o, o) - E) return false;
        if (!jumpsFit(l, s, os, room) || !jumpsFit(o, os, s, room))
          return false;
        const was = crossings(l, l, o, o),
          is = crossings(l, s, o, os);
        if (is > 1 && is > was) return false;
        // A pair of two moved lines is counted from both.
        more += (is - was) * (m.lines.has(o) ? 1 : 2);
      }
    return more <= 0;
  }

  const bends = (m: Move) =>
    [...m.lines].reduce((d, [l, s]) => d + s.xs.length - l.xs.length, 0);
  /** How much of the picture a move changes: how far its nodes go, and,
   * what looks worse, how far from a circle's middle its lines' ends. */
  const cost = (m: Move) => {
    let sum = 0;
    for (const [n, y] of m.nodes) sum += Math.abs(y - n.y) + 5;
    for (const l of m.lines.keys())
      sum += AWAY * (Math.abs(offOf(m, l)) - Math.abs(offOf(still, l)));
    return sum;
  };

  /** The heights the stretches `j` and `j + 1` could share: that of either,
   * and as far as an end at a circle slides. */
  function heights(l: Line, j: number): number[] {
    const [a, b] = [l.ys[j], l.ys[j + 1]];
    const rims = [
      ...(j === 0 ? [l.from] : []),
      ...(j + 2 === l.ys.length ? [l.to] : []),
    ].flatMap((n) =>
      n.circle ? [1 - REACH, 1 + REACH].map((r) => n.y + (r * n.h) / 2) : [],
    );
    return [a, b, ...rims.filter((y) => a < y !== b < y)];
  }

  /** The moves that take away the step after the stretch `j`, the best
   * first. */
  function moves(l: Line, j: number): Move[] {
    /** The ways to draw a stretch at `y`: alone, or with its node. */
    const ways = (i: number, y: number) => {
      const node = i === 0 ? l.from : i === l.xs.length ? l.to : null;
      const alone = () => true;
      if (!node || same(y, l.ys[i])) return [alone];
      const along = (m: Move) => carry(m, node, y - l.ys[i]);
      return node.circle ? [alone, along] : [along];
    };
    const found: Move[] = [];
    for (const y of heights(l, j))
      for (const before of ways(j, y))
        for (const after of ways(j + 1, y)) {
          const m: Move = { nodes: new Map(), lines: new Map() };
          if (!before(m) || !after(m)) continue;
          if (!draw(m, l, j, y) || !draw(m, l, j + 1, y)) continue;
          if (!endsFit(m)) continue;
          for (const [k, s] of m.lines) m.lines.set(k, joined(s));
          if (bends(m) < 0) found.push(m);
        }
    return found.sort((a, b) => bends(a) - bends(b) || cost(a) - cost(b));
  }

  /** Takes away one step of the line where it can. */
  function step(l: Line): boolean {
    for (let j = 0; j < l.xs.length; j++) {
      const m = moves(l, j).find(linesFit);
      if (!m) continue;
      for (const [n, y] of m.nodes) n.y = y;
      for (const [k, { ys, xs }] of m.lines) Object.assign(k, { ys, xs });
      return true;
    }
    return false;
  }

  // Every move takes bends away, so this ends. A line that had no move has
  // none until another line's changed something.
  let moved = 0;
  const hadNone = new Map<Line, number>();
  for (let again = true; again; ) {
    again = false;
    for (const l of lines) {
      if (hadNone.get(l) === moved) continue;
      while (step(l)) {
        again = true;
        moved++;
      }
      hadNone.set(l, moved);
    }
  }

  layout.children!.forEach((n, i) => (n.y = nodes[i].y));
  layout.edges!.forEach((e, i) => {
    const { x0, x1, xs, ys } = lines[i];
    e.sections = [
      {
        startPoint: { x: x0, y: ys[0] },
        endPoint: { x: x1, y: ys[ys.length - 1] },
        bendPoints: xs.flatMap((x, j) => [
          { x, y: ys[j] },
          { x, y: ys[j + 1] },
        ]),
      },
    ];
  });
}
