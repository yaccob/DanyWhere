// What the form of a new exit offers where a key is down, held against what
// the program says of the same change (`page/tests/editor_review.rs`).
import { expect, test } from "bun:test";
import { mainKeyOf } from "@/lib/keyPress";
import { stateNumbers } from "@/lib/workflowDiagram/stateNumbers";
import { addingOf, filled, NOTHING_CHOSEN } from "./stateExit";
import { editedBy, editingOf, NOTHING_YET } from "./testdata/pretendCore";
import type { WorkflowEdit } from "./workflowEdits";

const add = (from: number, on: string, keys: string, to: number) =>
  ({
    op: "add_exit",
    from: { circle: from },
    on,
    keys,
    to: { circle: to },
    steps: [],
    like: null,
  }) as WorkflowEdit;

const made = (...edits: WorkflowEdit[]) => {
  const done = editedBy(NOTHING_YET, { op: "several", edits } as WorkflowEdit);
  if (typeof done === "string") throw new Error(done);
  return editingOf(done);
};

test("one key is one key as in the program, whichever side", () => {
  expect(mainKeyOf("option_left")).toBe(mainKeyOf("option_right"));
});

test("the other side of a modifier that is down is not offered", () => {
  const editing = made(add(0, "press", "option_right", 1));
  const form = { ...NOTHING_CHOSEN, on: "tap", keys: "option_left" } as const;
  expect(addingOf(editing, [1], form)).toBeNull();
});

const sometimes = made(
  add(0, "press", "f13", 2),
  add(2, "release", "f13", 1),
  add(0, "press", "f14", 1),
);

test("a tap to rest is not offered where a key may still be down", () => {
  const form = { ...NOTHING_CHOSEN, on: "tap", keys: "f15", to: "0" } as const;
  expect(filled(sometimes, [1], form).to).toBe("0");
  expect(addingOf(sometimes, [1], form)).toBeNull();
});

test("nor is a new state proposed that leads there", () => {
  const form = { ...NOTHING_CHOSEN, keys: "f15" };
  expect(addingOf(sometimes, [1], form)).toBeNull();
});

test("a state drawn twice keeps both its numbers when one is added", () => {
  const rest = { id: 0, held: [], circles: [0] };
  const free = { id: 1, held: [], circles: [1] };
  const down = { id: 2, held: ["f14"], circles: [1] };
  const added = { id: 3, held: [], circles: [2] };
  const before = stateNumbers([rest, free, down], 0)!;
  const after = stateNumbers([rest, free, down, added], 0)!;
  expect(after.get(2)).toBe(before.get(2)!);
});
