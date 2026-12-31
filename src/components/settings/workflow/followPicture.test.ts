// A box and a circle are found again in the picture drawn anew
// (`followPicture.ts`), whatever numbers the drawer, the program or a
// renamed key give them, and what a change changed is marked.
// Run with: bun src/components/settings/workflow/followPicture.test.ts
import assert from "node:assert/strict";
import type { WorkflowEditing } from "@/bindings";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import {
  changedBoxes,
  chosenThere,
  followPicture,
  renumbered,
  type Chosen,
} from "./followPicture";
import { stepsNow } from "./stepsOfExit";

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
  missing: [],
  problems: [],
  heads: { line: "", dead: "" },
  lines: [],
  states: circles.map(([circle, held], number) => ({
    id: ids(number),
    number,
    circles: [circle],
    called: [circle],
    held,
    phase: "idle" as const,
    at: AT,
  })),
  boxes: exits.map(
    ([from, on, key, to, text, exit], k): DrawnBox => ({
      from,
      on,
      key,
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
  const followed = followPicture(before, renamed, {
    from: "a",
    to: "f6",
    only: ["x1", "x2", "x3"],
  });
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

// A deleted circle's number and ids go to the next new one: that is another
// circle, unless a key leads to it or out of it as before.
const stateBy = (into: string, back: string) =>
  picture(
    [
      [0, []],
      [9, []],
    ],
    [
      [0, "press", into, 1, "", "w1"],
      [1, "press", back, null, "", "w2"],
    ],
  );
{
  const circle: Chosen = { kind: "circle", id: 1 };
  const there = (into: string, back: string) =>
    chosenThere(
      circle,
      followPicture(stateBy("f9", "f9"), stateBy(into, back)),
    );
  assert.equal(there("f10", "f10"), null);
  assert.deepEqual(there("f10", "f9"), circle);
  assert.deepEqual(there("f9", "f10"), circle);
}

// What a form holds of the workflow's numbers, in the workflow numbered anew.
{
  const editing = (drawn: Drawn) =>
    ({
      circles: drawn.states.flatMap((state) => state.circles),
      exits: drawn.boxes.map((box) => ({
        id: box.exits[0],
        from: drawn.states[box.from].circles[0],
        on: box.on,
        keys: box.key,
      })),
    }) as unknown as WorkflowEditing;
  const { circles, exits } = renumbered(
    { drawn: before, editing: editing(before) },
    { editing: editing(anew) },
    followPicture(before, anew),
  );
  assert.deepEqual(
    [...circles],
    [
      ["0", "0"],
      ["1", "5"],
      ["2", "7"],
    ],
  );
  assert.deepEqual(
    [...exits],
    [
      ["x1", "x3"],
      ["x2", "x4"],
      ["x3", "x2"],
      ["x4", "x1"],
    ],
  );
  const gone = renumbered(
    { drawn: before, editing: editing(before) },
    { editing: editing(without) },
    followPicture(before, without),
  );
  assert.equal(gone.exits.get("x3"), null);
  assert.equal(gone.exits.get("x4"), "x4");
}

// The steps of an end where others came, went or say something else now.
{
  const a = { do: "recognize" };
  const text = (text: string) => ({ do: "type_text", text });
  const b = { do: "insert" };
  assert.deepEqual(stepsNow([a, b], [a, text("x"), b]), [0, 2]);
  assert.deepEqual(stepsNow([a, text("x"), b], [a, b]), [0, null, 1]);
  assert.deepEqual(
    stepsNow([text("x"), text("y")], [text("y"), text("x")]),
    [1, 0],
  );
  assert.deepEqual(stepsNow([a, text("x")], [a, text("z")]), [0, 1]);
  assert.deepEqual(stepsNow([text("x"), text("x"), b], [text("x"), b]), [
    0,
    null,
    1,
  ]);
}

console.log("followed from one picture into the next: ok");

// Workflows by chance, numbered anew by chance: what each circle and each exit
// is called now is known here from how the second was made of the first. Where
// a circle went and another took its number and its exits' ids, nothing is ever
// taken for another one.
{
  let seed = 789;
  const upTo = (n: number) => {
    seed = (seed * 1103515245 + 12345) % 2147483648;
    return Math.floor((seed / 2147483648) * n);
  };
  const shuffled = <T>(all: T[]): T[] => {
    const left = [...all];
    return all.map(() => left.splice(upTo(left.length), 1)[0]);
  };
  type Exit = { id: string; from: number; to: number; key: string };
  type Flow = { circles: number[]; exits: Exit[] };
  const drawnOf = ({ circles, exits }: Flow) =>
    picture(
      circles.map((circle) => [circle, []]),
      exits.map(({ id, from, to, key }) => [
        circles.indexOf(from),
        "press",
        key,
        to === 0 ? null : circles.indexOf(to),
        "",
        id,
      ]),
    );
  const editingOf = ({ circles, exits }: Flow) =>
    ({
      circles,
      exits: exits.map(({ id, from, key }) => ({
        id,
        from,
        on: "press",
        keys: key,
      })),
    }) as unknown as WorkflowEditing;
  let gone = 0;
  let kept = 0;
  for (let run = 0; run < 3000; run++) {
    const count = 2 + upTo(4);
    const flow: Flow = { circles: [0], exits: [] };
    const add = (from: number, to: number) => {
      const key = `f${1 + upTo(12)}`;
      if (!flow.exits.some((one) => one.from === from && one.key === key))
        flow.exits.push({ id: `x${flow.exits.length + 1}`, from, to, key });
    };
    for (let circle = 1; circle <= count; circle++) {
      const before = flow.exits.length;
      while (flow.exits.length === before) add(upTo(circle), circle);
      flow.circles.push(circle);
    }
    for (let more = upTo(8); more > 0; more--)
      add(upTo(count + 1), upTo(count + 1));
    // The last circle goes in half of the runs, with its exits; the next new
    // one takes its number and their ids, on keys of its own.
    const goes = upTo(2) ? count : null;
    const numbers = [
      0,
      ...shuffled(Array.from({ length: 9 }, (_, i) => i + 1)),
    ];
    const ids = shuffled(flow.exits.map(({ id }) => id));
    const circleNow = (circle: number) => numbers[circle];
    const idNow = (id: string) => ids[flow.exits.findIndex((e) => e.id === id)];
    const anew: Flow = {
      circles: [0, ...shuffled(flow.circles.slice(1)).map(circleNow)],
      exits: shuffled(flow.exits).map((exit) => ({
        id: idNow(exit.id),
        from: circleNow(exit.from),
        to: circleNow(exit.to),
        key: exit.from === goes || exit.to === goes ? `n${exit.key}` : exit.key,
      })),
    };
    const drawn = drawnOf(flow);
    const said = renumbered(
      { drawn, editing: editingOf(flow) },
      { editing: editingOf(anew) },
      followPicture(drawn, drawnOf(anew)),
    );
    for (const circle of flow.circles) {
      const now = said.circles.get(String(circle));
      if (circle === goes) assert.equal(now, null, `run ${run}: ${circle}`);
      else if (goes === null || now !== null)
        assert.equal(now, String(circleNow(circle)), `run ${run}: ${circle}`);
      if (now === null) gone += 1;
      else kept += 1;
    }
    for (const { id, from, to } of flow.exits) {
      const now = said.exits.get(id);
      if (from === goes || to === goes)
        assert.equal(now, null, `run ${run}: ${id}`);
      else if (goes === null || now !== null)
        assert.equal(now, idNow(id), `run ${run}: ${id}`);
    }
  }
  assert.ok(gone > 1000 && kept > 9000, `${gone} gone, ${kept} kept`);
}
