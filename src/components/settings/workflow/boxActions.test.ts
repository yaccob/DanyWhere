// DanyWhere: what a box can do where, held to the table of cases the core's
// checks are held to as well (`checks/box_actions_tests.rs`), so that the page
// offers what the program takes: which actions a box can have (`steps`) and
// what is recorded once they ran (`runs`), and of an action it has whether it
// goes or applies at another moment of its key (`ways`, the workflow before,
// and `then`, the one after). Where that can't be (`stands` false), `because`
// is why; for something that lies in between, `then` is what the program finds
// wrong. Run with: bun src/components/settings/workflow/boxActions.test.ts
import type { EditableExit } from "@/bindings";
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/box_actions_cases.json";
import {
  phaseThrough,
  stands,
  starts,
  withoutAction,
} from "./boxActions";
import { phaseOfCircle, type CirclePhase } from "./circleFacts";
import { stepsOfBox } from "./sharedEnd";
import { stepsOf } from "./stepsOfExit";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
} from "./testdata/pretendCore";
import { several, type WorkflowEdit } from "./workflowEdits";

/** The steps `does` names; the key handed on is F8, as in the core's test. */
const stepsIn = (does: string) =>
  does
    .split(" ")
    .filter(Boolean)
    .map((step) =>
      step === "pass_key" ? { do: step, key: "f8" } : { do: step },
    );

/** The workflow whose boxes `ways` names, each as "0 press f9 1: steps". */
const workflowOf = (ways: string[]) => {
  const made = editedBy(NOTHING_YET, {
    op: "several",
    edits: ways.map((way): WorkflowEdit => {
      const [box, does = ""] = way.split(":");
      const [from, on, keys, to] = box.split(" ");
      return {
        op: "add_exit",
        from: { circle: Number(from) },
        on,
        keys,
        to: { circle: Number(to) },
        steps: stepsIn(does),
        like: null,
      };
    }),
  });
  if (typeof made === "string") throw new Error(`${ways}: ${made}`);
  return made;
};
const boxName = ({ from, on, keys }: EditableExit) => `${from} ${on} ${keys}`;
const waysOf = (exits: EditableExit[]) =>
  exits.map((exit) =>
    `${boxName(exit)} ${exit.to}: ${stepsOf(exit)
      .map((step) => step.do)
      .join(" ")}`.trim(),
  );

/** What becomes of `ways` as the page has it, once the first action of the box
 * `of` is gone; why it can't, or null where the box would have to lead
 * elsewhere first (`NotChanged`). */
const after = (ways: string[], of: string): string[] | string | null => {
  const workflow = workflowOf(ways);
  const editing = editingOf(workflow);
  const box = editing.exits.filter((exit) => boxName(exit) === of);
  const steps = stepsOf(box[0]);
  const phase = phaseOfCircle(editing, box[0].from);
  const { steps: rest, cannot } = withoutAction(
    steps,
    steps.findIndex(starts),
    phase,
  );
  if (cannot) return cannot.because;
  const then = editedBy(workflow, stepsOfBox(box, rest));
  return typeof then === "string" ? null : waysOf(then.exits);
};

/** At which moment of its key an action applies is the box's it stands in:
 * the page moves none to another. */
const here = cases.filter((one) => "steps" in one || one.to === "away");
const wrong = here.filter((one) => {
  if ("steps" in one) {
    const [steps, phase] = [stepsIn(one.steps!), one.phase as CirclePhase];
    return (
      stands(steps, phase) !== one.stands ||
      (one.stands && phaseThrough(steps, phase) !== one.runs)
    );
  }
  const then = after(one.ways!, one.of!);
  if (then === null) return false;
  return typeof then === "string"
    ? one.stands || then !== one.because
    : !one.stands ||
        JSON.stringify(then.sort()) !== JSON.stringify([...one.then!].sort());
});
if (wrong.length > 0) {
  console.error(`${wrong.length} of ${here.length} are otherwise:`, wrong);
  process.exit(1);
}
console.log(`${here.length} cases, as the core has them`);
