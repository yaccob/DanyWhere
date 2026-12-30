// What opens once a transition went in, where its state is drawn twice: the one
// at the state it was added at, not the first of the picture.
// Run with: bun src/components/settings/workflow/opensNext.test.ts
import assert from "node:assert/strict";
import type { EditableExit } from "@/bindings";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { opensNext } from "./addedBranch";

const exits = [
  { id: "new", from: 4, on: "press", keys: "f9", to: 0 },
] as EditableExit[];
const drawn = {
  boxes: [
    { k: 0, from: 4, to: null, exits: ["new"] },
    { k: 1, from: 7, to: null, exits: ["new"] },
  ],
  states: [],
} as unknown as Drawn;
const opened = (state: number) =>
  opensNext(drawn, exits, { from: [4], state, on: "press", key: "f9" });

assert.deepEqual(opened(7), { kind: "box", k: 1 });
assert.deepEqual(opened(4), { kind: "box", k: 0 });
// Called otherwise since the change, it is still found.
assert.deepEqual(opened(9), { kind: "box", k: 0 });
console.log("opensNext.test.ts: ok");
