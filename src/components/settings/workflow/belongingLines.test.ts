// Which lines of the workflow's diagram belong to a box, a circle or a line
// (`belongingLines.ts`), checked against where the lines really end, and
// what the pointer is on.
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
  linesOf,
  partAt,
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
const into = (key: string) => `into ${boxFor(key)}`;
const outOf = (key: string) => `out of ${boxFor(key)}`;
const lit = (meant: Meant | null) => names(linesOf(small, meant));

for (const key of ["A", "B", "C", "D", "E", "F"])
  assert.deepEqual(lit({ kind: "box", k: boxFor(key) }), both(key).sort());
// Both ways from rest, each its own; not the balls, which are no circle.
assert.deepEqual(lit(circleFor(0)), [into("A"), into("B")].sort());
assert.deepEqual(
  lit(circleFor(1)),
  [outOf("A"), outOf("B"), ...both("C"), into("D"), into("E")].sort(),
);
assert.deepEqual(lit(circleFor(2)), [outOf("E"), into("F")].sort());
assert.deepEqual(lit({ kind: "line", k: boxFor("C"), into: false }), [
  outOf("C"),
]);
assert.deepEqual(lit({ kind: "line", k: boxFor("D"), into: false }), [
  outOf("D"),
]);
// Nothing meant, or what another picture had.
assert.deepEqual(lit(null), []);
assert.deepEqual(lit({ kind: "box", k: 99 }), []);
assert.deepEqual(lit({ kind: "circle", id: 99 }), []);
assert.deepEqual(lit({ kind: "line", k: 99, into: true }), []);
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

/** Every part's lines are those that touch it, and the pointer on a part
 * finds that part. */
const checkPicture = (name: string, drawn: Drawn) => {
  const all = allLines(drawn);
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
    assert.deepEqual(names(linesOf(drawn, meant)), names(touching), name);
    assert.equal(touching.length, 2, `${name}: a way in and a way out`);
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
    const touching = all.filter((l) =>
      ends(l).some((p) => onCircle(p, state.at)),
    );
    assert.deepEqual(names(linesOf(drawn, meant)), names(touching), name);
    const { x, y, width } = state.at;
    assert.deepEqual(partAt(drawn, x + width / 2, y + width / 2, 0.3), meant);
  }
  for (const line of all) {
    const own = { kind: "line", k: line.k, into: line.into };
    assert.deepEqual(names(linesOf(drawn, own as Meant)), [nameOf(line)]);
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
