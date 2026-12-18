// The drawer gives the approved picture of the user's keys byte for byte
// (`issue-296-B.svg`, drawn on 2026-12-18 from the model in main,
// `issue-86-modell-berichtigt.json`), with the drawing's own German words.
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
  readFileSync(join(here, "testdata/issue-86-modell-berichtigt.json"), "utf8"),
) as DrawingModel;
const approved = readFileSync(join(here, "testdata/issue-296-B.svg"), "utf8");

const input = {
  graph: drawingGraph(model),
  names: DRAWING_KEYS,
  words: DRAWING_WORDS,
  widths,
  startOrder: DRAWING_START,
};
const drawn = await draw(input, new ELK());
// Each box reads as the model writes it, a hold time "‹key› festhalten".
const words = (l: { from: number; event: string; text: string }[]) =>
  l.map((b) => `${b.from}|${b.event}|${b.text}`).sort();
assert.deepEqual(
  words(drawn.boxes),
  words(
    model.kanten.map((e) => ({
      from: e.von,
      event: e.ereignis ?? "",
      text: e.kurz,
    })),
  ),
);
assert.ok(drawn.svg === approved, "the approved picture, byte for byte");
assert.deepEqual(drawn.problems, []);
assert.equal(drawn.circles.length, 43);
assert.equal(drawn.boxes.length, 138);
assert.equal(drawn.width, 3122);
assert.equal(drawn.height, 2378);

// Without a footer the picture is that much lower and has no such line.
const bare = await draw(
  { ...input, words: { ...DRAWING_WORDS, footer: undefined } },
  new ELK(),
);
assert.equal(bare.height, 2378 - 34);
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

console.log("workflow drawer: ok");
// ELK's bundled worker keeps the process open.
process.exit(0);
