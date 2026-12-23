// Rest is circle 0 and the leftmost one, and the other circles count on
// from 1. Checked with three keys to hold, each of which takes
// over from the others, and every choice of them taken away at rest: the
// others' circles still lead to their circles then, and the ways between
// those run in a circle.
// Run with: bun src/lib/workflowDiagram/restNumber.test.ts
import assert from "node:assert/strict";
import ELK from "elkjs/lib/elk.bundled.js";
import { draw, type DrawTransition, type Graph, type Moves } from "./draw";
import widths from "./widths.json";
import { DRAWING_KEYS, DRAWING_WORDS } from "./testdata/drawingModel";

const HOLD = ["⌃ A", "⌥ B", "⇧ C"];
/** Rest, a circle for each key that is down, and the recording. */
const RECORDING = HOLD.length + 1;

const way = (
  from: number,
  on: Moves,
  key: string,
  to: number | null,
  text: string,
): DrawTransition => ({
  from,
  on,
  key,
  other: false,
  to,
  sig: text,
  text,
  muted: false,
});

/** The workflow with only the keys `atRest` of `HOLD` starting at rest. */
const graphWith = (atRest: number[]): Graph => ({
  states: [
    { held: [], circle: 0 },
    ...HOLD.map((key, i) => ({ held: [key], circle: i + 1 })),
    { held: [], circle: RECORDING },
  ],
  trans: [
    ...atRest.map((i) => way(0, "press", HOLD[i], i + 1, "Aufnahme beginnt")),
    ...HOLD.flatMap((key, i) => [
      way(i + 1, "time", key, RECORDING, "Aufnahme läuft"),
      way(i + 1, "release", key, null, "Aufnahme verwerfen"),
      ...HOLD.flatMap((other, j) =>
        j === i ? [] : [way(i + 1, "press", other, j + 1, "neue Aufnahme")],
      ),
    ]),
    way(RECORDING, "press", "↩", null, "Text einfügen"),
  ],
});

const wrong: string[] = [];
for (let chosen = 1; chosen < 1 << HOLD.length; chosen++) {
  const atRest = HOLD.map((_, i) => i).filter((i) => chosen & (1 << i));
  const drawn = await draw(
    {
      graph: graphWith(atRest),
      names: DRAWING_KEYS,
      words: DRAWING_WORDS,
      widths,
      startOrder: HOLD,
    },
    new ELK(),
  );
  const named = atRest.map((i) => HOLD[i]).join(", ");
  const rest = drawn.states.find((s) => s.circles.includes(0))!;
  if (rest.number !== 0) wrong.push(`${named}: rest is ${rest.number}`);
  const before = drawn.states.filter((s) => s !== rest && s.at.x <= rest.at.x);
  if (before.length)
    wrong.push(`${named}: ${before.length} circles not right of rest`);
  assert.deepEqual(
    drawn.states.map((s) => s.number),
    drawn.states.map((_, i) => i),
    `${named}: each number once`,
  );
  assert.deepEqual(
    drawn.boxes
      .filter((b) => b.from === rest.number)
      .map((b) => b.key)
      .sort(),
    atRest.map((i) => HOLD[i]).sort(),
    `${named}: rest's boxes`,
  );
}
assert.deepEqual(wrong, []);
process.exit(0);
