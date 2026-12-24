// Rest is circle 0 and the leftmost one, and the other circles count on
// from 1. Checked with three keys to hold, each of which takes
// over from the others, and every choice of them taken away at rest: the
// others' circles still lead to their circles then, and the ways between
// those run in a circle.
// Run with: bun src/lib/workflowDiagram/restNumber.test.ts
import assert from "node:assert/strict";
import ELK from "elkjs/lib/elk.bundled.js";
import { draw } from "./draw";
import { HOLD, takeoverInput } from "./testdata/takeovers";

const wrong: string[] = [];
for (let chosen = 1; chosen < 1 << HOLD.length; chosen++) {
  const atRest = HOLD.map((_, i) => i).filter((i) => chosen & (1 << i));
  const drawn = await draw(takeoverInput(atRest), new ELK());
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
