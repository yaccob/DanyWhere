// DanyWhere: what a box can do where, held to the table of cases the core's
// checks are held to as well (`checks/box_actions_tests.rs`), so that the page
// offers what the program takes: which actions a box can have (`steps`) and
// what is recorded once they ran (`runs`), and of an action it has whether it
// goes or applies at another moment of its key (`ways`, the workflow before,
// and `then`, the one after). Where that can't be (`stands` false), `because`
// is why; for something that lies in between, `then` is what the program finds
// wrong. Where an action goes, the page changes its box alone, so `LED_ANEW` says
// here what the program answers and what becomes of the workflow.
// Run with: bun src/components/settings/workflow/boxActions.test.ts
import type { EditableExit } from "@/bindings";
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/box_actions_cases.json";
import {
  effect,
  phaseThrough,
  stands,
  starts,
  withoutAction,
} from "./boxActions";
import { phaseOfCircle, type CirclePhase } from "./circleFacts";
import { stepsOfBox } from "./sharedEnd";
import { doingNow } from "./stateExit";
import { stepsOf } from "./stepsOfExit";
import { editedBy, editingOf, NOTHING_YET } from "./testdata/pretendCore";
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

const ENDS = "stop_recording recognize history insert";
const NEEDS = "breaks:step-needs";
/** The cases of the table in which the first action of the box `of` goes, in
 * its order: `refused` is what the program says while the box still leads where
 * it did, and `then` what the page's button makes, which leads the box to a new,
 * empty state. No other box is changed; those no key leads to any more go. */
const LED_ANEW: { of: string; refused: string; then: string[] }[] = [
  { of: "0 press f9", refused: NEEDS, then: ["0 press f9 4:"] },
  {
    of: "1 release f9",
    refused: NEEDS,
    then: ["0 press f9 1:", "1 release f9 4:"],
  },
  {
    of: "3 release f8",
    refused: NEEDS,
    then: [
      "0 press f9 1:",
      "1 release f9 2:",
      "2 press f8 3:",
      "3 release f8 6:",
    ],
  },
  { of: "0 press f9", refused: NEEDS, then: ["0 press f9 2:"] },
  { of: "0 press f9", refused: NEEDS, then: ["0 press f9 5:"] },
  { of: "0 press f9", refused: NEEDS, then: ["0 press f9 5:"] },
  {
    of: "1 time f9",
    refused: NEEDS,
    then: ["0 press f9 1:", "1 release f9 0:", "1 time f9 5:"],
  },
  {
    of: "1 time f9",
    refused: NEEDS,
    then: ["0 press f9 1:", "1 release f9 0:", "1 time f9 3:"],
  },
  { of: "0 press f9", refused: NEEDS, then: ["0 press f9 5:"] },
  {
    of: "1 release f9",
    refused: NEEDS,
    then: [
      "0 press f9 1:",
      "0 press f7 1:",
      "1 release f9 4:",
      "1 release f7 0:",
    ],
  },
  { of: "0 press f9", refused: NEEDS, then: ["0 press f9 3:"] },
  {
    of: "1 release f9",
    refused: NEEDS,
    then: ["0 press f9 1:", "1 release f9 4:"],
  },
  {
    of: "2 press f8",
    // It leads back into the recording that the box before it began.
    refused: "breaks:phase-conflict",
    then: [
      "0 press f9 1: start_recording",
      "1 release f9 2:",
      `2 press f9 3: ${ENDS}`,
      "2 press f8 5: discard_recording",
      "3 release f9 0:",
    ],
  },
  {
    of: "1 press f9",
    refused: NEEDS,
    then: [
      "0 press f8 1: start_secret",
      "1 release f8 0: discard_recording pass_key",
      "1 press f9 3: discard_recording pass_key",
    ],
  },
];

/** What comes of taking the first action of the box `of` away: why it can't
 * go, or what the program says where the box leads as before (null where it
 * takes that) and the workflow then, the box led to a new state where not. */
const after = (
  ways: string[],
  of: string,
): string | { refused: string | null; then: string[] } => {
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
  const alone = editedBy(workflow, stepsOfBox(box, rest));
  if (typeof alone !== "string")
    return { refused: null, then: waysOf(alone.exits) };
  const does = effect(rest, false);
  const led = editedBy(
    workflow,
    several(doingNow({ exits: box, does }, { new: 0 })),
  );
  return {
    refused: alone,
    then: typeof led === "string" ? [led] : waysOf(led.exits),
  };
};

/** At which moment of its key an action applies is the box's it stands in:
 * the page moves none to another. */
const here = cases.filter((one) => "steps" in one || one.to === "away");
const goes = here.filter((one) => !("steps" in one) && one.stands);
const inOrder = (ways: string[]) => JSON.stringify([...ways].sort());
const wrong = here.flatMap((one): unknown[] => {
  if ("steps" in one) {
    const [steps, phase] = [stepsIn(one.steps!), one.phase as CirclePhase];
    return stands(steps, phase) !== one.stands ||
      (one.stands && phaseThrough(steps, phase) !== one.runs)
      ? [one]
      : [];
  }
  const is = after(one.ways!, one.of!);
  const should = one.stands ? LED_ANEW[goes.indexOf(one)] : one.because;
  const isRight =
    typeof is === "string" || typeof should !== "object"
      ? is === should
      : should.of === one.of &&
        is.refused === should.refused &&
        inOrder(is.then) === inOrder(should.then);
  return isRight ? [] : [{ ways: one.ways, of: one.of, is, should }];
});
if (goes.length !== LED_ANEW.length)
  wrong.push(`${goes.length} actions go, ${LED_ANEW.length} are named here`);
if (wrong.length > 0) {
  console.error(
    `${wrong.length} of ${here.length} are otherwise:`,
    JSON.stringify(wrong, null, 1),
  );
  process.exit(1);
}
console.log(`${here.length} cases, as the core has them`);
