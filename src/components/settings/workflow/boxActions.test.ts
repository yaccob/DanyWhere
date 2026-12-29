// DanyWhere: what a box can do where, held to the table of cases the core's
// checks are held to as well (`checks/box_actions_tests.rs`), so that the page
// offers what the program takes: which actions a box can have (`steps`) and
// what is recorded once they ran (`runs`), and of an action it has whether it
// goes or applies at another moment of its key (`ways`, the workflow before,
// and `then`, the one after). Where that can't be (`stands` false), `because`
// is why; for something that lies in between, `then` is what the program finds
// wrong. Run with: bun src/components/settings/workflow/boxActions.test.ts
import type { EditableExit, WorkflowEditing } from "@/bindings";
import cases from "../../../../src-tauri/crates/danywhere-core/src/workflow/box_actions_cases.json";
import linux from "../../../../src-tauri/crates/danywhere-core/src/workflow/factory-linux.json";
import macos from "../../../../src-tauri/crates/danywhere-core/src/workflow/factory-macos.json";
import windows from "../../../../src-tauri/crates/danywhere-core/src/workflow/factory-windows.json";
import {
  effect,
  momentsOf,
  phaseThrough,
  stands,
  starts,
  withoutAction,
  type Moment,
} from "./boxActions";
import { phaseOfCircle, type CirclePhase } from "./circleFacts";
import { stepsOfBox } from "./sharedEnd";
import { changingOf, NOTHING_CHOSEN } from "./stateExit";
import { endsFrom } from "./testdata/afterEdit";
import { stepsOf } from "./stepsOfExit";
import {
  editedBy,
  editingOf,
  NOTHING_YET,
  type Pretended,
} from "./testdata/pretendCore";
import { several, type WorkflowEdit } from "./workflowEdits";

/** The steps `does` names; the key handed on is F8, as in the core's test. */
const stepsIn = (does: string) =>
  does
    .split(" ")
    .filter(Boolean)
    .map((step) =>
      step === "pressed_key"
        ? { do: "send_key", key: "pressed" }
        : step === "pass_key"
          ? { do: step, key: "f8" }
          : { do: step },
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

/** `workflow`, whose boxes the page reads as `editing`, once it took the action
 * at `at` from the box `box`, led on where it proposes; or why it can't go. */
const takenAway = (
  workflow: Pretended,
  editing: WorkflowEditing,
  box: EditableExit[],
  at: number,
): Pretended | string => {
  const phase = phaseOfCircle(editing, box[0].from);
  const { steps: rest, cannot } = withoutAction(stepsOf(box[0]), at, phase);
  if (cannot) return cannot.because;
  const then = editedBy(workflow, stepsOfBox(box, rest));
  if (typeof then !== "string") return then;
  const edit = changingOf(editing, [box[0].from], NOTHING_CHOSEN, {
    exits: box,
    does: effect(rest, false),
  });
  const led = edit && editedBy(workflow, edit);
  if (!led || typeof led === "string")
    throw new Error(`${boxName(box[0])} without its action ${at}: ${led}`);
  return led;
};

/** What becomes of `ways` as the page has it, once the first action of the box
 * `of` is gone (`to`: "away") or applies at the moment `to`; or why it
 * can't. */
const after = (ways: string[], of: string, to: string): string[] | string => {
  const workflow = workflowOf(ways);
  const editing = editingOf(workflow);
  const box = editing.exits.filter((exit) => boxName(exit) === of);
  const steps = stepsOf(box[0]);
  const at = steps.findIndex(starts);
  if (to === "away") {
    const then = takenAway(workflow, editing, box, at);
    return typeof then === "string" ? then : waysOf(then.exits);
  }
  const moment = momentsOf(editing, box, steps[at]).find(
    ({ on }) => on === (to as Moment),
  );
  if (!moment) return "noSuchMoment";
  if (moment.cannot !== null) return moment.cannot.because;
  const then = editedBy(
    workflow,
    several([...moment.steps].map(([exit, next]) => stepsOfBox([exit], next))),
  );
  if (typeof then === "string")
    throw new Error(`${ways}: ${of} ${to}: ${then}`);
  return waysOf(then.exits);
};

const wrong = cases.filter((one) => {
  if ("steps" in one) {
    const [steps, phase] = [stepsIn(one.steps!), one.phase as CirclePhase];
    return (
      stands(steps, phase) !== one.stands ||
      (one.stands && phaseThrough(steps, phase) !== one.runs)
    );
  }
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

// At no box of the workflows the app comes with does taking an action away
// leave a recording without the end a key gave it. A command from outside ends
// none for a person at the keyboard; a key that is only taken, and leads
// nowhere, the pretended program would refuse at rest while it is down.
const endless = (of: WorkflowEditing) =>
  of.circles.filter(
    (circle) =>
      phaseOfCircle(of, circle) !== "idle" && !endsFrom(of.exits, circle),
  );
for (const [os, { exits }] of Object.entries({ macos, windows, linux })) {
  const factory = editedBy(NOTHING_YET, {
    op: "several",
    edits: exits.flatMap(({ from, on, keys, to, steps }): WorkflowEdit[] =>
      on === "command" || from === to
        ? []
        : [
            {
              op: "add_exit",
              from: { circle: from },
              on,
              keys,
              to: { circle: to },
              steps,
              like: null,
            },
          ],
    ),
  });
  if (typeof factory === "string") throw new Error(`${os}: ${factory}`);
  const editing = editingOf(factory);
  const before = endless(editing);
  let went = 0;
  const lost = editing.exits.flatMap((exit) =>
    stepsOf(exit).flatMap((step, at): string[] => {
      if (!starts(step)) return [];
      const then = takenAway(factory, editing, [exit], at);
      if (typeof then === "string") return [];
      went += 1;
      return endless(editingOf(then))
        .filter((circle) => !before.includes(circle))
        .map((circle) => `${boxName(exit)} without ${step.do}: ${circle}`);
    }),
  );
  if (lost.length > 0 || went === 0) {
    console.error(`${os}: recordings without an end:`, lost);
    process.exit(1);
  }
}
console.log("no recording of the workflows at first loses its end");
