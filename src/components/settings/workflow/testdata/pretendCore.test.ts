// DanyWhere: what the stand-in of the program in tests (`pretendCore.ts`) takes
// of a change: the actions of the one exit it names, and a state nothing leads
// out of. Run with: bun src/components/settings/workflow/testdata/pretendCore.test.ts
import { expect, test } from "bun:test";
import { stepsOf } from "../stepsOfExit";
import type { WorkflowEdit } from "../workflowEdits";
import {
  editedBy,
  editingOf,
  foreseenBy,
  NOTHING_YET,
  type Pretended,
} from "./pretendCore";

const does = (steps: string) =>
  steps
    .split(" ")
    .filter(Boolean)
    .map((step) => ({ do: step }));
const add = (
  from: number,
  on: string,
  keys: string,
  to: number,
  steps = "",
  like: string | null = null,
): WorkflowEdit => ({
  op: "add_exit",
  from: { circle: from },
  on,
  keys,
  to: { circle: to },
  steps: does(steps),
  like,
});
const after = (workflow: Pretended, ...edits: WorkflowEdit[]): Pretended => {
  const made = editedBy(workflow, { op: "several", edits });
  if (typeof made === "string") throw new Error(made);
  return made;
};

const ENDS = "stop_recording recognize history insert";
/** Holding ⌥ Space records, and so does F9; ⌥ Space is let go of at an end that
 * F9 shares. */
const SHARED = after(
  NOTHING_YET,
  add(0, "press", "alt+space", 1, "start_recording"),
  add(1, "release", "alt+space", 0, ENDS),
  add(0, "press", "f9", 2, "start_recording"),
  add(2, "release", "f9", 0, ENDS, "w2"),
);

test("the actions of one exit change alone, whichever of an end it is", () => {
  const [, first, , second] = SHARED.exits;
  expect(first.end).toBe(second.end);
  for (const [changed, other] of [
    [first, second],
    [second, first],
  ]) {
    const next = after(SHARED, {
      op: "set_steps_of_end",
      exit: changed.id,
      steps: does(`${ENDS} append_text`),
    });
    const now = (id: string) => next.exits.find((exit) => exit.id === id)!;
    expect(stepsOf(now(changed.id)).length).toBe(5);
    // From then on it is an end of its own.
    expect(now(changed.id).end).not.toBe(other.end);
    expect(next.exits.filter(({ id }) => id !== changed.id)).toEqual(
      SHARED.exits.filter(({ id }) => id !== changed.id),
    );
  }
});

test("a key may lead to a state nothing leads out of", () => {
  const toNothing: WorkflowEdit[] = [
    { ...add(0, "press", "f8", 0), to: { new: 0 } } as WorkflowEdit,
    // Where no key is down either.
    {
      op: "several",
      edits: [
        { op: "set_steps_of_end", exit: "w2", steps: [] },
        { op: "set_target", exit: "w2", to: { new: 0 } },
      ],
    },
  ];
  for (const edit of toNothing) {
    const next = after(SHARED, edit);
    const circles = editingOf(next).circles;
    expect(circles).toContain(3);
    expect(next.exits.some(({ from }) => from === 3)).toBe(false);
  }
  const foreseen = foreseenBy(SHARED, toNothing[1]);
  expect(foreseen.status === "ok" && foreseen.data.without_end).toEqual([
    { circle: 1, number: null },
    { circle: 3, number: null },
  ]);
});
