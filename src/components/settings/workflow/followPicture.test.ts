// A box and a circle are found again in the picture drawn anew
// (`followPicture.ts`), whatever numbers the drawer, the program or a
// renamed key give them, and what a change changed is marked.
// Run with: bun src/components/settings/workflow/followPicture.test.ts
import assert from "node:assert/strict";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import {
  changedBoxes,
  chosenThere,
  followPicture,
  type Chosen,
} from "./followPicture";

const AT = { x: 0, y: 0, width: 10, height: 10 };
type Exit = [
  from: number,
  on: "press" | "release" | "time",
  key: string,
  to: number | null,
  text: string,
  exit: string,
];

/** A picture: the circles by number (the workflow's circle, the keys down),
 * and the boxes; `ids` numbers the circles in the drawer's own way. */
const picture = (
  circles: [circle: number, held: string[]][],
  exits: Exit[],
  ids = (n: number) => n,
): Drawn => ({
  svg: "",
  width: 0,
  height: 0,
  circles: circles.map((_, i) => i),
  problems: [],
  heads: { line: "", dead: "" },
  lines: [],
  states: circles.map(([circle, held], number) => ({
    id: ids(number),
    number,
    circles: [circle],
    held,
    at: AT,
  })),
  boxes: exits.map(
    ([from, on, key, to, text, exit], k): DrawnBox => ({
      from,
      on,
      key,
      names: key,
      other: false,
      to,
      text,
      event: `${on} ${key}`,
      steps: [],
      actions: [],
      caps: [],
      muted: false,
      k,
      exits: [exit],
      at: AT,
    }),
  ),
});

const before = picture(
  [
    [0, []],
    [1, ["a"]],
    [2, []],
  ],
  [
    [0, "press", "a", 1, "start", "x1"],
    [1, "release", "a", 2, "keeps running", "x2"],
    [2, "press", "a", null, "insert", "x3"],
    [2, "press", "b", null, "discard", "x4"],
  ],
);
const box = (k: number): Chosen => ({ kind: "box", k });

// Everything numbered anew: the drawer's numbers, the program's exits and
// circles, and the order of the boxes.
const anew = picture(
  [
    [0, []],
    [7, []],
    [5, ["a"]],
  ],
  [
    [1, "press", "b", null, "discard", "x1"],
    [1, "press", "a", null, "insert, space", "x2"],
    [0, "press", "a", 2, "start", "x3"],
    [2, "release", "a", 1, "keeps running", "x4"],
  ],
  (n) => n + 10,
);
{
  const followed = followPicture(before, anew);
  assert.deepEqual(chosenThere(box(0), followed), box(2));
  assert.deepEqual(chosenThere(box(1), followed), box(3));
  assert.deepEqual(chosenThere(box(2), followed), box(1));
  assert.deepEqual(chosenThere(box(3), followed), box(0));
  assert.deepEqual(chosenThere({ kind: "circle", id: 1 }, followed), {
    kind: "circle",
    id: 12,
  });
  // Only the box whose steps are others changed.
  assert.deepEqual([...changedBoxes(before, anew, followed)], [1]);
}

// A renamed key is the same key.
const renamed = picture(
  [
    [0, []],
    [1, ["f6"]],
    [2, []],
  ],
  [
    [0, "press", "f6", 1, "start", "x1"],
    [1, "release", "f6", 2, "keeps running", "x2"],
    [2, "press", "f6", null, "insert", "x3"],
    [2, "press", "b", null, "discard", "x4"],
  ],
);
{
  const followed = followPicture(before, renamed, { from: "a", to: "f6" });
  assert.deepEqual(chosenThere(box(2), followed), box(2));
  assert.deepEqual([...changedBoxes(before, renamed, followed)], [0, 1, 2]);
  // Nobody said so: another key is another box.
  assert.equal(chosenThere(box(2), followPicture(before, renamed)), null);
}

// A box that's gone is found nowhere, not even in one with the same key.
const without = picture(
  [
    [0, []],
    [1, ["a"]],
    [2, []],
  ],
  [
    [0, "press", "a", 1, "start", "x1"],
    [1, "release", "a", 2, "keeps running", "x2"],
    [2, "press", "b", null, "discard", "x4"],
  ],
);
{
  const followed = followPicture(before, without);
  assert.equal(chosenThere(box(2), followed), null);
  assert.deepEqual(chosenThere(box(3), followed), box(2));
  assert.deepEqual([...changedBoxes(before, without, followed)], []);
  // A new one counts as changed.
  const back = followPicture(without, before);
  assert.deepEqual([...changedBoxes(without, before, back)], [2]);
}

// An exit whose event changed leaves from another circle: still that exit.
const released = picture(
  [
    [0, []],
    [1, ["a"]],
    [2, []],
    [2, ["b"]],
  ],
  [
    [0, "press", "a", 1, "start", "x1"],
    [1, "release", "a", 2, "keeps running", "x2"],
    [2, "press", "a", null, "insert", "x3"],
    [3, "release", "b", null, "discard", "x4"],
  ],
);
assert.deepEqual(chosenThere(box(3), followPicture(before, released)), box(3));

// Another circle it leads to is a change too.
const led = structuredClone(before);
led.boxes[1].to = 1;
assert.deepEqual(
  [...changedBoxes(before, led, followPicture(before, led))].includes(1),
  true,
);

console.log("followed from one picture into the next: ok");
