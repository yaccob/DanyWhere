// An excerpt is taken from the model, never written by hand: each of its
// boxes is a box of the whole picture, with the same circles' numbers,
// keycaps and steps, and each circle it draws whole has every exit.
// Run with: bun src/lib/workflowDiagram/excerpt.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import { draw, type DrawInput, type DrawnBox } from "./draw";
import { excerpt } from "./excerpt";
import widths from "./widths.json";
import {
  DRAWING_KEYS,
  DRAWING_START,
  DRAWING_WORDS,
  drawingGraph,
  numbersOf,
  PARTIAL_RELEASE,
  withSteps,
  type DrawingModel,
} from "./testdata/drawingModel";

const model = JSON.parse(
  readFileSync(
    join(import.meta.dir, "testdata/issue-86-modell-berichtigt.json"),
    "utf8",
  ),
) as DrawingModel;
const graph = withSteps(drawingGraph(model));
const input = (g = graph): DrawInput => ({
  graph: g,
  names: DRAWING_KEYS,
  words: DRAWING_WORDS,
  widths,
  startOrder: DRAWING_START,
  keys: "caps",
});
const { whole, wayIn, open } = PARTIAL_RELEASE;
const part = excerpt(graph, {
  numbers: numbersOf(model),
  whole,
  wayIn,
  added: [
    {
      from: open.from,
      on: "release",
      key: open.key,
      other: false,
      to: open.to,
      sig: open.text,
      text: open.text,
      steps: [open.text],
      muted: true,
    },
  ],
});

const full = await draw(input(), new ELK());
const cut = await draw(input(part), new ELK());
assert.deepEqual(cut.problems, []);

const said = (b: DrawnBox) =>
  JSON.stringify([
    b.from,
    b.event,
    b.caps.map((c) => [c.label, c.level, c.moved]),
    b.steps,
    b.to,
  ]);
const inFull = new Set(full.boxes.map(said));
const own = cut.boxes.filter((b) => !b.muted);
for (const b of own) assert.ok(inFull.has(said(b)), `in the model: ${said(b)}`);

// Every circle drawn whole has all its exits, and the way in is there.
for (const n of whole)
  assert.equal(
    own.filter((b) => b.from === n).length,
    full.boxes.filter((b) => b.from === n).length,
    `every exit of ${n}`,
  );
for (const [f, t] of wayIn)
  assert.ok(
    own.some((b) => b.from === f && b.to === t),
    `${f} → ${t}`,
  );
assert.deepEqual(
  cut.circles,
  [0, 1, 8, 15, 16, 22, 23, 24, 38, 39],
  "the whole picture's numbers",
);
// The one box the model doesn't have is the open case, dashed.
const muted = cut.boxes.filter((b) => b.muted);
assert.equal(muted.length, 1);
assert.equal(muted[0].from, open.from);

// The ends the hand-written excerpt had are not there: releasing a
// combination in 15, 16 or 24 ends nothing, an end comes only from 22,
// 23, 38 and 39.
assert.deepEqual(
  [...new Set(own.filter((b) => b.to === null).map((b) => b.from))].sort(
    (a, b) => a - b,
  ),
  [22, 23, 38, 39],
);
// In 15, ⇥ still down is on the box of the release of ⌃ Leertaste, and
// ⌃ is down beside it, no longer held (`levels.test.ts`).
const in15 = own.find((b) => b.from === 15 && b.to === 24)!;
assert.deepEqual(
  in15.caps.map((c) => `${c.label}:${c.level}`),
  ["⌃:down", "Leertaste:up", "⇥:down"],
);

// A circle asked for that the graph doesn't have, or a way in that isn't
// an exit, is refused rather than drawn.
assert.throws(() =>
  excerpt(graph, { numbers: numbersOf(model), whole: [99], wayIn: [] }),
);
assert.throws(() =>
  excerpt(graph, { numbers: numbersOf(model), whole: [], wayIn: [[0, 8]] }),
);

console.log("workflow drawer, excerpt: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
