// DanyWhere: what a box can do where, held to the table of cases the core's
// checks are held to as well (`checks/box_actions_tests.rs`), so that the page
// offers what the program takes: which actions a box can have (`steps`), and
// of an action it has whether it goes or applies at another moment of its key
// (`ways`, the workflow before, and `then`, the one after). Where that can't be
// (`stands` false), `because` is why; for something that lies in between, `then`
// is what the program finds wrong. Run with: bun
// src/components/settings/workflow/boxActions.test.ts
import type { EditableExit } from "@/bindings";
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/box_actions_cases.json";
import {
  effect,
  momentsOf,
  stands,
  starts,
  withoutAction,
  type Moment,
} from "./boxActions";
import type { CirclePhase } from "./circleFacts";
import { stepsOfBox } from "./sharedEnd";
import { changingOf, NOTHING_CHOSEN } from "./stateExit";
import { stepsOf } from "./stepsOfExit";
import { editedBy, editingOf, NOTHING_YET } from "./testdata/pretendCore";
import { several, type WorkflowEdit } from "./workflowEdits";

const stepsIn = (does: string) =>
  does
    .split(" ")
    .filter(Boolean)
    .map((step) => ({ do: step }));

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
 * `of` is gone (`to`: "away") or applies at the moment `to`; or why it
 * can't. */
const after = (ways: string[], of: string, to: string): string[] | string => {
  const workflow = workflowOf(ways);
  const editing = editingOf(workflow);
  const box = editing.exits.filter((exit) => boxName(exit) === of);
  const steps = stepsOf(box[0]);
  const at = steps.findIndex(starts);
  let edit: WorkflowEdit | null = null;
  if (to === "away") {
    const { steps: rest, cannot } = withoutAction(
      steps,
      at,
      box[0].phase as CirclePhase,
    );
    if (cannot) return cannot.because;
    edit = stepsOfBox(box, rest);
    if (typeof editedBy(workflow, edit) === "string")
      edit = changingOf(editing, [box[0].from], NOTHING_CHOSEN, {
        exits: box,
        does: effect(rest, false),
      });
  } else {
    const moment = momentsOf(editing, box, steps[at]).find(
      ({ on }) => on === (to as Moment),
    );
    if (!moment) return "noSuchMoment";
    if (moment.cannot !== null) return moment.cannot.because;
    edit = several(
      [...moment.steps].map(([exit, next]) => stepsOfBox([exit], next)),
    );
  }
  const then = edit && editedBy(workflow, edit);
  if (!then || typeof then === "string")
    throw new Error(`${ways}: ${of} ${to}: ${then}`);
  return waysOf(then.exits);
};

const wrong = cases.filter((one) => {
  if ("steps" in one)
    return stands(stepsIn(one.steps!), one.phase as CirclePhase) !== one.stands;
  const then = after(one.ways!, one.of!, one.to!);
  return typeof then === "string"
    ? one.stands || then !== one.because
    : !one.stands ||
        JSON.stringify(then.sort()) !== JSON.stringify([...one.then!].sort());
});
if (wrong.length > 0) {
  console.error(`${wrong.length} of ${cases.length} are otherwise:`, wrong);
  process.exit(1);
}
console.log(`${cases.length} cases, as the core has them`);
