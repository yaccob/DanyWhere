// A box draws its steps one per line, each after a bullet, and is as high
// and as wide as those lines; a box without steps keeps its one line.
// Run with: bun src/lib/workflowDiagram/steps.test.ts
import assert from "node:assert/strict";
import ELK from "elkjs/lib/elk.bundled.js";
import { BULLET, draw, type DrawInput, type Graph } from "./draw";
import widths from "./widths.json";
import { DRAWING_KEYS, DRAWING_WORDS } from "./testdata/drawingModel";

const graph = (steps?: string[]): Graph => ({
  states: [{ held: [] }, { held: ["⌃ Leertaste"] }],
  trans: [
    {
      from: 0,
      on: "press",
      key: "⌃ Leertaste",
      other: false,
      to: 1,
      sig: "start",
      text: "Aufnahme starten",
      muted: false,
    },
    {
      from: 1,
      on: "release",
      key: "⌃ Leertaste",
      other: false,
      to: null,
      sig: "end",
      text: "nachbearbeiten, einfügen, Enter",
      ...(steps ? { steps } : {}),
      muted: false,
    },
  ],
});

const input = (g: Graph): DrawInput => ({
  graph: g,
  names: DRAWING_KEYS,
  words: DRAWING_WORDS,
  widths,
  startOrder: ["⌃ Leertaste"],
});

/** The rectangles of the boxes, as [width, height]. */
const rects = (svg: string) =>
  [
    ...svg.matchAll(
      /<rect x="[^"]*" y="[^"]*" width="([^"]*)" height="([^"]*)"/g,
    ),
  ].map((m) => [Number(m[1]), Number(m[2])]);
const texts = (svg: string) =>
  [...svg.matchAll(/<text [^>]*>([^<]*)<\/text>/g)].map((m) => m[1]);

const steps = ["nachbearbeiten", "einfügen", "Enter"];
const oneLine = await draw(input(graph()), new ELK());
const lines = await draw(input(graph(steps)), new ELK());

// Each step stands in a line of its own, after the bullet, in its order.
const drawn = texts(lines.svg);
const at = drawn.indexOf(BULLET + steps[0]);
assert.ok(at > 0, "the first step after its bullet");
assert.deepEqual(
  drawn.slice(at, at + 3),
  steps.map((s) => BULLET + s),
);
assert.ok(!drawn.includes("nachbearbeiten, einfügen, Enter"));
assert.equal(BULLET, "• ");

// The lines stand one under the other, 16 px apart.
const ys = [...lines.svg.matchAll(/<text x="[^"]*" y="([^"]*)"[^>]*>• /g)].map(
  (m) => Number(m[1]),
);
assert.deepEqual(
  ys.slice(1).map((y, i) => y - ys[i]),
  [16, 16],
);

// The box is three lines high: the event (24), the rule's gap and three lines.
const heights = (svg: string) => rects(svg).map(([, h]) => h);
assert.ok(heights(oneLine.svg).includes(46), "one line: 46 px");
assert.ok(heights(lines.svg).includes(24 + 3 * 16 + 6), "three lines: 78 px");
const ofOne = (svg: string) => heights(svg).filter((h) => h === 46).length;
assert.equal(ofOne(lines.svg), ofOne(oneLine.svg) - 1, "only the end box grew");

// And as wide as its widest line, narrower than the one line of all three.
const widest = (svg: string) =>
  Math.max(
    ...rects(svg)
      .slice(1)
      .map(([w]) => w),
  );
assert.ok(widest(lines.svg) < widest(oneLine.svg));

// The list beside the picture gets the steps; a box without keeps its text.
const end = lines.boxes.find((b) => b.to === null)!;
assert.deepEqual(end.steps, steps);
assert.equal(end.text, "nachbearbeiten, einfügen, Enter");
assert.deepEqual(oneLine.boxes.find((b) => b.to === null)!.steps, []);

// What an action is done with stands below it without a bullet, set in, in as
// many lines as keep the box narrow, and before the next action.
{
  const g = graph(steps);
  g.trans[1].actions = [
    {
      does: "nachbearbeiten",
      with: ["mit Anweisung", "mit früheren Diktaten"],
    },
    { does: "prüfen", with: ["mit „Ein langer Name“", "ohne frühere Diktate"] },
    { does: "Enter", with: [] },
  ];
  const drawn = await draw(input(g), new ELK());
  const all = [
    ...drawn.svg.matchAll(
      /<text x="([^"]*)" y="[^"]*" font-size="12" font-weight="normal"[^>]*>([^<]*)</g,
    ),
  ].map((m) => ({ x: Number(m[1]), text: m[2] }));
  const from = all.findIndex(({ text }) => text === "• nachbearbeiten");
  const own = all.slice(from, from + 6);
  assert.deepEqual(
    own.map(({ text }) => text),
    [
      "• nachbearbeiten",
      "mit Anweisung, mit früheren Diktaten",
      "• prüfen",
      "mit „Ein langer Name“,",
      "ohne frühere Diktate",
      "• Enter",
    ],
  );
  const [first] = own;
  for (const { x, text } of own)
    assert.equal(x > first.x, !text.startsWith(BULLET), text);
  assert.equal(
    Math.max(
      ...rects(drawn.svg)
        .map(([, h]) => h)
        .filter((h) => h < 200),
    ),
    24 + 6 * 16 + 6,
  );
  assert.deepEqual(drawn.problems, []);
}

// No steps, or an empty list, draws as before.
const empty = await draw(input(graph([])), new ELK());
assert.ok(empty.svg === oneLine.svg, "an empty list is the one line");
assert.deepEqual(lines.problems, []);

console.log("workflow drawer, steps line by line: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
