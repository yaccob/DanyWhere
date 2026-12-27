// Which lines, boxes and circles of the workflow's diagram lie on the ways to
// a part and on from it (`belongingLines.ts`), checked against where the lines
// really end and against a second, plain reckoning, and what the pointer is on.
// Run with: bun src/components/settings/workflow/belongingLines.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import type { WorkflowView } from "@/bindings";
import { contrast } from "@/lib/workflowDiagram/caps";
import {
  DARK,
  draw,
  LIGHT,
  type Drawn,
  type DrawnAt,
  type DrawTransition,
  type Graph,
  type Moves,
} from "@/lib/workflowDiagram/draw";
import { drawView } from "@/lib/workflowDiagram/drawView";
import {
  DRAWING_KEYS,
  DRAWING_WORDS,
} from "@/lib/workflowDiagram/testdata/drawingModel";
import widths from "@/lib/workflowDiagram/widths.json";
import {
  allLines,
  dimmedAt,
  partAt,
  waysOf,
  type Line,
  type Meant,
} from "./belongingLines";

const nameOf = ({ k, into }: { k: number; into: boolean }) =>
  `${into ? "into" : "out of"} ${k}`;
const names = (lines: Line[]) => lines.map(nameOf).sort();

// A small workflow with every kind of way: two boxes from rest to the same
// circle, one that leads back to its own circle, one back to rest, and one
// that never happens.
const way = (
  from: number,
  on: Moves,
  key: string,
  to: number | null,
  dead = false,
): DrawTransition => ({
  from,
  on,
  key,
  other: false,
  to,
  sig: `${on} ${key}`,
  text: `${on} ${key}`,
  muted: false,
  dead,
});
const graph: Graph = {
  states: [{ held: [] }, { held: [] }, { held: [], dead: true }],
  trans: [
    way(0, "press", "A", 1),
    way(0, "press", "B", 1),
    way(1, "press", "C", 1),
    way(1, "press", "D", null),
    way(1, "press", "E", 2, true),
    way(2, "press", "F", null, true),
  ],
};
const small = await draw(
  {
    graph,
    names: DRAWING_KEYS,
    words: DRAWING_WORDS,
    widths,
    startOrder: ["A", "B"],
    ids: true,
  },
  new ELK(),
);
const boxFor = (key: string) => small.boxes.find((b) => b.key === key)!.k;
const circleFor = (number: number): Meant => ({
  kind: "circle",
  id: small.states.find((s) => s.number === number)!.id,
});
const both = (...keys: string[]) =>
  keys.flatMap((key) => [`into ${boxFor(key)}`, `out of ${boxFor(key)}`]);
const outOf = (key: string) => `out of ${boxFor(key)}`;
const lit = (meant: Meant | null) => names(waysOf(small, meant).lines);
/** The boxes on the ways by their keys, and the circles by their numbers. */
const parts = (meant: Meant | null) => {
  const { boxes, circles } = waysOf(small, meant);
  return [...boxes.map((b) => b.key), ...circles.map((c) => c.number)].join("");
};

// From each box and circle over all the steps, in both directions; a way
// ends where it comes to rest, so the other box from there stays out of it.
for (const [part, keys, stops] of [
  ["A", "ACDEF", "ACDEF012"],
  ["B", "BCDEF", "BCDEF012"],
  ["C", "ABCDEF", "ABCDEF012"],
  ["D", "ABCD", "ABCD01"],
  ["E", "ABCEF", "ABCEF012"],
  ["F", "ABCEF", "ABCEF012"],
] as const) {
  const meant: Meant = { kind: "box", k: boxFor(part) };
  assert.deepEqual(lit(meant), both(...keys).sort(), part);
  assert.equal(parts(meant), stops, part);
}
for (const [number, keys, stops] of [
  // From rest itself the ways go on, and all of them come back to it.
  [0, "ABCDEF", "ABCDEF012"],
  [1, "ABCDEF", "ABCDEF012"],
  [2, "ABCEF", "ABCEF012"],
] as const) {
  assert.deepEqual(lit(circleFor(number)), both(...keys).sort(), `${number}`);
  assert.equal(parts(circleFor(number)), stops, `${number}`);
}
// A line stands out alone, and lights no box and no circle.
for (const key of ["C", "D"]) {
  const line: Meant = { kind: "line", k: boxFor(key), into: false };
  assert.deepEqual(lit(line), [outOf(key)]);
  assert.equal(parts(line), "");
}
// Nothing meant, or what another picture had.
for (const none of [
  null,
  { kind: "box", k: 99 },
  { kind: "circle", id: 99 },
  { kind: "line", k: 99, into: true },
] as const) {
  assert.deepEqual(lit(none), []);
  assert.equal(parts(none), "");
}
assert.deepEqual(
  allLines(small)
    .filter((l) => l.dead)
    .map(nameOf)
    .sort(),
  both("E", "F").sort(),
);

const near = (a: number, b: number) => Math.abs(a - b) < 0.6;
const onEdge = ([x, y]: [number, number], at: DrawnAt) =>
  (near(x, at.x) || near(x, at.x + at.width)) &&
  y > at.y - 0.6 &&
  y < at.y + at.height + 0.6;
const onCircle = ([x, y]: [number, number], at: DrawnAt) =>
  near(
    Math.hypot(x - at.x - at.width / 2, y - at.y - at.height / 2),
    at.width / 2,
  );
const ends = (line: Line): [number, number][] => [
  line.points[0],
  line.points[line.points.length - 1],
];

/** A line by the two parts it joins. */
interface Edge {
  name: string;
  from: string;
  to: string;
}

/** The second reckoning: goes over all lines again and again until none is
 * new, in one direction and then in the other. */
const reckoned = (edges: Edge[], start: string, rest: string) => {
  const lit = new Set<string>();
  const stops = new Set([start]);
  for (const [near, far] of [
    ["from", "to"],
    ["to", "from"],
  ] as const) {
    const reached = new Set([start]);
    for (let before = -1; before !== reached.size; ) {
      before = reached.size;
      for (const edge of edges) {
        const at = edge[near];
        if (!reached.has(at) || (at === rest && start !== rest)) continue;
        lit.add(edge.name);
        reached.add(edge[far]);
      }
    }
    for (const stop of reached) stops.add(stop);
  }
  return { lines: [...lit].sort(), stops: [...stops].sort() };
};
/** What the app lights for `meant`, written the same way. */
const shown = (drawn: Drawn, meant: Meant) => {
  const ways = waysOf(drawn, meant);
  return {
    lines: names(ways.lines),
    stops: [
      ...ways.boxes.map(({ k }) => `box ${k}`),
      ...ways.circles.map(({ id }) => `circle ${id}`),
    ].sort(),
  };
};

/** Every part's lines are those on its ways by where they end in the
 * picture, and the pointer on a part finds that part. */
const checkPicture = (name: string, drawn: Drawn) => {
  const all = allLines(drawn);
  // Rest is circle 0 and the leftmost one (`restNumber.test.ts`).
  const [first] = [...drawn.states].sort((s, o) => s.at.x - o.at.x);
  assert.equal(first.number, 0, name);
  const rest = `circle ${first.id}`;
  /** The one box or circle that has `p` on its edge. */
  const partOn = (p: [number, number]) => {
    const on = [
      ...drawn.boxes.filter((b) => onEdge(p, b.at)).map(({ k }) => `box ${k}`),
      ...drawn.states
        .filter((s) => onCircle(p, s.at))
        .map(({ id }) => `circle ${id}`),
    ];
    assert.equal(on.length, 1, `${name}: a line ends at one part`);
    return on[0];
  };
  const edges = all.map((line): Edge => {
    const [first, last] = ends(line);
    return {
      name: nameOf(line),
      from: partOn(first),
      to: line.ball ? rest : partOn(last),
    };
  });
  for (const line of drawn.lines)
    assert.ok(drawn.svg.includes(`<path d="${line.path}" `), `${name}: path`);
  // The short lines back to rest lie where the picture has them.
  for (const line of all.filter((l) => l.ball)) {
    const at = [...drawn.svg.matchAll(/<line x1="([^"]+)" y1="([^"]+)"/g)];
    assert.ok(
      at.some(
        ([, x, y]) =>
          near(Number(x), line.points[0][0]) &&
          near(Number(y), line.points[0][1]),
      ),
      `${name}: the line back to rest of ${line.k}`,
    );
  }
  for (const box of drawn.boxes) {
    const meant: Meant = { kind: "box", k: box.k };
    const touching = all.filter((l) => ends(l).some((p) => onEdge(p, box.at)));
    assert.equal(touching.length, 2, `${name}: a way in and a way out`);
    assert.deepEqual(
      shown(drawn, meant),
      reckoned(edges, `box ${box.k}`, rest),
      name,
    );
    const { x, y, width, height } = box.at;
    for (const [dx, dy] of [
      [0.5, 0.5],
      [0.01, 0.01],
      [0.99, 0.99],
    ])
      assert.deepEqual(
        partAt(drawn, x + dx * width, y + dy * height, 1),
        meant,
      );
  }
  for (const state of drawn.states) {
    const meant: Meant = { kind: "circle", id: state.id };
    assert.deepEqual(
      shown(drawn, meant),
      reckoned(edges, `circle ${state.id}`, rest),
      name,
    );
    const { x, y, width } = state.at;
    assert.deepEqual(partAt(drawn, x + width / 2, y + width / 2, 0.3), meant);
  }
  for (const line of all) {
    const own = { kind: "line", k: line.k, into: line.into };
    assert.deepEqual(shown(drawn, own as Meant), {
      lines: [nameOf(line)],
      stops: [],
    });
    // On the middle of its longest piece, whatever runs beside it.
    const [a, b] = line.points
      .slice(1)
      .map((p, i) => [line.points[i], p])
      .sort(
        ([a, b], [c, d]) =>
          Math.hypot(d[0] - c[0], d[1] - c[1]) -
          Math.hypot(b[0] - a[0], b[1] - a[1]),
      )[0];
    const found = partAt(
      drawn,
      a[0] + (b[0] - a[0]) * 0.47,
      a[1] + (b[1] - a[1]) * 0.47,
      1,
    );
    assert.deepEqual(found, own, `${name}: ${nameOf(line)}`);
  }
  lines += all.length;
};
let lines = 0;

checkPicture("small", small);
const views = JSON.parse(
  readFileSync(join(import.meta.dir, "testdata/views.json"), "utf8"),
) as Record<string, WorkflowView | { same_as: string }>;
const t = ((key: string) => key) as never;
for (const [name, view] of Object.entries(views))
  if (!("same_as" in view))
    checkPicture(name, await drawView(view, "macos", t, LIGHT, true));
assert.ok(lines > 500);

// Workflows of any shape, not laid out: parts nothing leads to, ways that run
// in a circle, a box that leads back to its own circle, one circle alone.
const joined = (circles: number, ways: [number, number | null][]): Drawn => {
  const at = { x: 0, y: 0, width: 1, height: 1 };
  const line = (k: number, into: boolean) => ({
    k,
    into,
    points: [],
    path: "",
    dead: false,
  });
  return {
    // Counted from another number than the ids, so neither passes as the other.
    states: Array.from({ length: circles }, (_, i) => ({
      id: circles - 1 - i,
      number: i,
      circles: [i],
      held: [],
      at,
    })),
    boxes: ways.map(([from, to], k) => ({ k, from, to, at })),
    lines: ways.flatMap(([, to], k) => [
      line(k, true),
      ...(to === null ? [] : [line(k, false)]),
    ]),
  } as unknown as Drawn;
};
let seed = 757;
const below = (limit: number) => {
  seed = (seed * 48271) % 2147483647;
  return seed % limit;
};
let compared = 0;
for (let i = 0; i < 1500; i++) {
  const circles = 1 + below(9);
  const ways = Array.from(
    { length: below(16) },
    (): [number, number | null] => [
      below(circles),
      below(3) ? below(circles) : null,
    ],
  );
  const drawn = joined(circles, ways);
  const circle = (number: number) => `circle ${circles - 1 - number}`;
  const edges = ways.flatMap(([from, to], k): Edge[] => [
    { name: `into ${k}`, from: circle(from), to: `box ${k}` },
    { name: `out of ${k}`, from: `box ${k}`, to: circle(to ?? 0) },
  ]);
  for (const meant of [
    ...drawn.boxes.map(({ k }): Meant => ({ kind: "box", k })),
    ...drawn.states.map(({ id }): Meant => ({ kind: "circle", id })),
  ]) {
    const start = meant.kind === "circle" ? meant.id : meant.k;
    assert.deepEqual(
      shown(drawn, meant),
      reckoned(edges, `${meant.kind} ${start}`, circle(0)),
      `${JSON.stringify(ways)} from ${JSON.stringify(meant)}`,
    );
    compared++;
  }
}
assert.ok(compared > 10_000);
// A way over tens of thousands of steps that ends where it began.
const LONG = 20_000;
const long = joined(
  LONG,
  Array.from({ length: LONG }, (_, i) => [i, (i + 1) % LONG]),
);
const middle = waysOf(long, { kind: "box", k: LONG / 2 });
assert.equal(middle.lines.length, 2 * LONG);
assert.equal(middle.boxes.length + middle.circles.length, 2 * LONG);

// How near the pointer has to come, on the ball's line back to rest and
// beside a line's upper side, where nothing else is.
const ball = allLines(small).find((l) => l.k === boxFor("D") && l.ball)!;
const back = { kind: "line", k: ball.k, into: false };
assert.deepEqual(partAt(small, ball.ball![0], ball.ball![1], 1), back);
assert.deepEqual(partAt(small, ball.ball![0] + 10, ball.ball![1], 1), back);
assert.equal(partAt(small, ball.ball![0] + 12, ball.ball![1], 1), null);
// Six pixels are twelve of its units in a picture half as large.
assert.deepEqual(partAt(small, ball.ball![0] + 12, ball.ball![1], 0.5), back);
assert.equal(partAt(small, 2, 2, 1), null);

// Strong, usual and dimmed stay apart, and the dimmed one from the ground.
const mixed = (line: string, ground: string, kept: number) => {
  const hex = ground === "white" ? "#ffffff" : ground;
  const at = (colour: string, i: number) =>
    parseInt(colour.slice(1 + 2 * i, 3 + 2 * i), 16);
  return `#${[0, 1, 2]
    .map((i) =>
      Math.round(at(line, i) * kept + at(hex, i) * (1 - kept))
        .toString(16)
        .padStart(2, "0"),
    )
    .join("")}`;
};
for (const [look, palette] of [
  ["light", LIGHT],
  ["dark", DARK],
] as const)
  for (const [usual, strong] of [
    [palette.line, palette.ink],
    [palette.mutedInk, palette.mutedInk],
  ]) {
    const dimmed = mixed(usual, palette.background, dimmedAt(1));
    const seen = contrast(dimmed, palette.background);
    const apart = contrast(strong, dimmed);
    console.log(
      `${look} ${usual}: dimmed ${dimmed} ${seen.toFixed(2)} to the ground, strong ${apart.toFixed(2)} to dimmed`,
    );
    assert.ok(seen >= 1.5, `${look}: dimmed is still seen`);
    assert.ok(apart >= 2.5, `${look}: strong stands out`);
  }

// A picture made small, as a large one is that fits its window, draws a line
// thinner than a pixel, here of a screen with two of them to one of the
// window's: it is pale already, so it is dimmed less and still seen.
for (const [look, palette] of [
  ["light", LIGHT],
  ["dark", DARK],
] as const)
  for (const scale of [1, 0.6, 0.36, 0.26]) {
    const covers = Math.min(1, 1.2 * scale * 2);
    const of = (kept: number) =>
      contrast(
        mixed(palette.line, palette.background, covers * kept),
        palette.background,
      );
    console.log(
      `${look} at ${scale}: ${of(1).toFixed(2)} at rest, ${of(dimmedAt(scale)).toFixed(2)} dimmed`,
    );
    assert.ok(of(dimmedAt(scale)) >= 1.6, `${look} at ${scale}: still seen`);
    assert.ok(
      of(1) / of(dimmedAt(scale)) >= 1.15,
      `${look} at ${scale}: dimmed`,
    );
  }

console.log(`lines that belong to a part: ${lines} lines, ok`);
// ELK's bundled worker keeps the process open.
process.exit(0);
