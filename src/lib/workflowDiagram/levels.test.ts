// A key that stays down keeps its brightness from box to box: its level in
// a box is the one it has in every box out of the circle the box leads to,
// unless that box's own event changes it: the key goes up, its hold time
// runs out (down to held), or a key of the combination it was held with
// goes up (held to down: only a combination whose hold time still runs is
// left to it). Checked over the whole picture of the user's keys, and over
// the excerpt the coordinator found it broken in (15 → 24: ⌃ held past its
// hold time with Leertaste, then down only beside ⌃⇥).
// Run with: bun src/lib/workflowDiagram/levels.test.ts
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import ELK from "elkjs/lib/elk.bundled.js";
import { draw, type DrawnBox } from "./draw";
import widths from "./widths.json";
import {
  DRAWING_KEYS,
  DRAWING_START,
  DRAWING_WORDS,
  drawingGraph,
  withSteps,
  type DrawingModel,
} from "./testdata/drawingModel";

const model = JSON.parse(
  readFileSync(
    join(import.meta.dir, "testdata/issue-86-modell-berichtigt.json"),
    "utf8",
  ),
) as DrawingModel;
const drawn = await draw(
  {
    graph: withSteps(drawingGraph(model)),
    names: DRAWING_KEYS,
    words: DRAWING_WORDS,
    widths,
    startOrder: DRAWING_START,
    keys: "caps",
  },
  new ELK(),
);

const isHold = (b: DrawnBox) => b.event.endsWith(" festhalten");
const isRelease = (b: DrawnBox) => b.event.endsWith(" loslassen");
const level = (b: DrawnBox, label: string) =>
  b.caps.find((c) => c.label === label)?.level;

const broken: string[] = [];
let compared = 0;
for (const b of drawn.boxes) {
  if (b.to === null) continue;
  for (const next of drawn.boxes.filter((c) => c.from === b.to)) {
    for (const cap of next.caps) {
      if (cap.moved) continue;
      const before = level(b, cap.label);
      compared += 1;
      const same =
        before === cap.level ||
        // Its own hold time runs out in the next box.
        (isHold(next) && before === "down" && cap.level === "held") ||
        (isRelease(next) && before === "held" && cap.level === "down");
      if (!same || before === "up")
        broken.push(
          `${b.from} → ${b.to} "${b.event}": ${cap.label} ${before}, ` +
            `then ${cap.level} in ${next.from} "${next.event}"`,
        );
    }
  }
}
assert.ok(compared > 200, `compared ${compared} keys`);
assert.deepEqual(broken, []);

// The coordinator's case: Leertaste goes up out of 15, ⌃ stays down beside
// ⌃⇥, whose hold time still runs, so ⌃ is down there, not held.
const out15 = drawn.boxes.filter((b) => b.from === 15 && b.to === 24);
assert.equal(out15.length, 1);
assert.deepEqual(
  out15[0].caps.map((c) => `${c.label}:${c.level}`),
  ["⌃:down", "Leertaste:up", "⇥:down"],
);

console.log("workflow caps keep their level: ok");
process.exit(0);
