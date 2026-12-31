// A workflow too large for the window, for the tests and the browser checks of
// where the diagram and the form lie in it. The program's side is
// `pretendCore.ts`.
import type { WorkflowEdit } from "../workflowEdits";
import { editedBy, NOTHING_YET, type Pretended } from "./pretendCore";

/** F1 to F9 tapped lead from rest to a state each; there A, B and C lead on to
 * one from which X leads back, and Y leads back at once: 144 transitions. */
export const LARGE = ((): Pretended => {
  const edits: WorkflowEdit[] = [];
  let last = 0;
  const add = (from: number, on: string, keys: string, to: number) =>
    edits.push({
      op: "add_exit",
      from: { circle: from },
      on,
      keys,
      to: { circle: to },
      steps: [],
      like: null,
    });
  const tap = (from: number, key: string, back = false) => {
    const down = ++last;
    const to = back ? 0 : ++last;
    add(from, "press", key, down);
    add(down, "release", key, to);
    return to;
  };
  for (let n = 1; n <= 9; n++) {
    const state = tap(0, `f${n}`);
    for (const key of ["a", "b", "c"]) tap(tap(state, key), "x", true);
    tap(state, "y", true);
  }
  const made = editedBy(NOTHING_YET, { op: "several", edits });
  if (typeof made === "string") throw new Error(made);
  return made;
})();
