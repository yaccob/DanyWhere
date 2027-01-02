// The drawer gives the approved picture of the user's keys byte for byte
// (`users-keys.svg`, drawn on 2026-12-18 from the model in main,
// `users-keys-model.json`, and again when the needless steps of its lines
// went, when a line alone at a circle's side met it in the middle and when all
// ends at a circle became symmetric, `straighten.ts`), with the drawing's own
// German words.
// Run with: bun src/lib/workflowDiagram/draw.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import { DARK, draw } from "./draw";
import widths from "./widths.json";
import {
  DRAWING_KEYS,
  DRAWING_START,
  DRAWING_WORDS,
  drawingGraph,
  type DrawingModel,
} from "./testdata/drawingModel";

const here = import.meta.dir;
const model = JSON.parse(
  readFileSync(join(here, "testdata/users-keys-model.json"), "utf8"),
) as DrawingModel;
const approved = readFileSync(join(here, "testdata/users-keys.svg"), "utf8");

const input = {
  graph: drawingGraph(model),
  names: DRAWING_KEYS,
  words: DRAWING_WORDS,
  widths,
  startOrder: DRAWING_START,
};
const drawn = await draw(input, new ELK());
// Each box names the whole combination the model has at it.
const MOVES = {
  druecken: "drücken",
  loslassen: "loslassen",
  zeit: "festhalten",
};
const words = (l: { from: number; event: string; text: string }[]) =>
  l.map((b) => `${b.from}|${b.event}|${b.text}`).sort();
assert.deepEqual(
  words(drawn.boxes),
  words(
    model.kanten.map((e, i) => ({
      from: e.von,
      event: input.graph.trans[i].other
        ? "andere Taste drücken"
        : `${input.graph.trans[i].key} ${MOVES[e.art]}`,
      text: e.kurz,
    })),
  ),
);
assert.ok(drawn.svg === approved, "the approved picture, byte for byte");
assert.deepEqual(drawn.problems, []);
assert.equal(drawn.circles.length, 43);
assert.equal(drawn.boxes.length, 138);
assert.equal(drawn.width, 3165);
assert.equal(drawn.height, 2695);

// Without a footer the picture is that much lower and has no such line.
const bare = await draw(
  { ...input, words: { ...DRAWING_WORDS, footer: undefined } },
  new ELK(),
);
assert.equal(bare.height, 2695 - 34);
assert.ok(!bare.svg.includes("Tasten für die ganze App"));

// Dark: the same picture with other colours only.
const dark = await draw({ ...input, palette: DARK }, new ELK());
const shapes = (svg: string) => svg.replace(/(fill|stroke)="[^"]*"/g, "");
assert.ok(shapes(dark.svg) === shapes(approved), "dark is the same drawing");
assert.ok(dark.svg !== approved);

// A muted box is dashed and keeps its place.
const muted = {
  ...input.graph,
  trans: input.graph.trans.map((t) => ({ ...t, muted: t.key === "↩" })),
};
const grey = await draw({ ...input, graph: muted }, new ELK());
assert.ok(grey.svg.includes('stroke-dasharray="4 3"'));
assert.ok(grey.boxes.some((b) => b.muted));
assert.ok(
  grey.boxes.filter((b) => b.muted).every((b) => b.event.startsWith("↩ ")),
);

// A state nothing leads to is grey, circle, boxes and lines alike, and
// every circle, box and line keeps its place and its number.
const gone = input.graph.trans.find((t) => t.from === 0 && t.to !== null)!.to!;
const outOf = (from: number) =>
  input.graph.trans.filter((t) => t.from === from).length;
const withDead = (dead: (state: number) => boolean) => ({
  states: input.graph.states.map((s, i) => ({ ...s, dead: dead(i) })),
  trans: input.graph.trans.map((t) => ({ ...t, dead: dead(t.from) })),
});
const plain = await draw({ ...input, ids: true }, new ELK());
const dead = await draw(
  { ...input, graph: withDead((state) => state === gone), ids: true },
  new ELK(),
);
const bareShapes = (svg: string) =>
  shapes(svg)
    .replace(/ stroke-dasharray="4 3"/g, "")
    .replace(/ stroke-dasharray="3 2"/g, "")
    .replace(/<marker id="g".*?<\/marker>/g, "")
    .replace(/url\(#g\)/g, "url(#a)");
assert.ok(bareShapes(dead.svg) === bareShapes(plain.svg), "the same places");
assert.deepEqual(dead.states, plain.states);
assert.deepEqual(
  dead.lines.map((line) => ({ ...line, dead: false })),
  plain.lines,
);
assert.ok(dead.lines.some((line) => line.dead));
assert.deepEqual(
  dead.boxes.map((b) => ({ ...b, muted: false })),
  plain.boxes,
);
const greyBoxes = dead.boxes.filter((b) => b.muted);
assert.ok(greyBoxes.length > 0 && greyBoxes.length <= outOf(gone));
const greyCircles = dead.svg.match(/<g data-state="\d+">\n<circle [^>]*dash/g);
assert.equal(greyCircles?.length, 1);
assert.equal(
  dead.svg.split('marker-end="url(#g)"').length - 1,
  dead.lines.filter((l) => greyBoxes.some((b) => b.k === l.k)).length,
);
assert.ok(!plain.svg.includes('id="g"'));

// One circle drawn for several states is grey only where nothing leads to
// any of them: with every state dead but one, that one's circle isn't.
const alive = await draw(
  { ...input, graph: withDead((state) => state !== gone), ids: true },
  new ELK(),
);
assert.equal(
  alive.svg.match(/<g data-state="\d+">\n<circle [^>]*dash/g)?.length,
  alive.states.length - 1,
);

console.log("workflow drawer: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
