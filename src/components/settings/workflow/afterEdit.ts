/**
 * DanyWhere: the exits of a workflow as a change of the page would leave them,
 * so that the page can say what comes of it before one makes it: what goes
 * (`goesWith` in `stateExit.ts`) and in which states no key ends the recording
 * any more. Of the workflow that is stored the program says the latter
 * (`WorkflowView.without_end`), and a test holds this to its answers.
 */
import type { EditableExit } from "@/bindings";
import { phaseThrough } from "./boxActions";
import type { CirclePhase } from "./circleFacts";
import { stepsOf, type Step } from "./stepsOfExit";
import type { WorkflowEdit, WorkflowTarget } from "./workflowEdits";

/** What of an exit a change here is about; `id` is empty for a new one. */
export type Way = Pick<
  EditableExit,
  "id" | "from" | "to" | "on" | "keys" | "steps" | "end"
>;

/** A new state is no number of the workflow's. */
const at = (of: WorkflowTarget): number =>
  "new" in of ? -1 - of.new : of.circle;

/** `ways` once `edit` is made. */
export const waysAfter = (ways: Way[], edit: WorkflowEdit): Way[] => {
  switch (edit.op) {
    case "several":
      return edit.edits.reduce(waysAfter, ways);
    case "add_exit": {
      const { on, keys } = edit;
      const steps = edit.steps as Way["steps"];
      return [
        ...ways,
        {
          id: "",
          from: at(edit.from),
          to: at(edit.to),
          on,
          keys,
          steps,
          end: null,
        },
      ];
    }
    case "remove_exit":
      return ways.filter(({ id }) => id !== edit.exit);
    case "set_target":
      return ways.map((way) =>
        way.id === edit.exit ? { ...way, to: at(edit.to) } : way,
      );
    case "set_steps_of_end": {
      const end = ways.find(({ id }) => id === edit.exit)?.end ?? null;
      const steps = edit.steps as Way["steps"];
      return ways.map((way) =>
        way.id === edit.exit || (end !== null && way.end === end)
          ? { ...way, steps }
          : way,
      );
    }
    default:
      return ways;
  }
};

const does = (way: Way): Step[] => stepsOf(way as EditableExit);

/** What runs in each state one gets to. */
const phasesOf = (ways: readonly Way[]): Map<number, CirclePhase> => {
  const phases = new Map<number, CirclePhase>([[0, "idle"]]);
  for (const [circle, phase] of phases)
    for (const way of ways)
      if (way.from === circle && !phases.has(way.to))
        phases.set(way.to, phaseThrough(does(way), phase));
  return phases;
};

/** Whether some key ends a recording in `circle` with its text, there or
 * further on while it runs, also where none runs in it yet. */
export const endsFrom = (
  ways: readonly Way[],
  circle: number,
  phases = phasesOf(ways),
): boolean => {
  const seen = new Set([circle]);
  for (const at of seen)
    for (const way of ways) {
      if (way.from !== at || way.on === "command") continue;
      // A spoken instruction after what was dictated goes on recording.
      if (
        does(way).some((step) => step.do === "recognize") &&
        phaseThrough(does(way), "text") === "idle"
      )
        return true;
      if ((phases.get(way.to) ?? "idle") !== "idle") seen.add(way.to);
    }
  return false;
};

/** The states in which a recording runs that no key ends with its text. Which
 * keys are down as one comes to a state, and which of them the system hears,
 * only the program knows: where that matters it warns of more. */
export const withoutEndIn = (ways: readonly Way[]): number[] => {
  const phases = phasesOf(ways);
  return [...phases].flatMap(([circle, phase]) =>
    phase !== "idle" && !endsFrom(ways, circle, phases) ? [circle] : [],
  );
};

/** The states of the workflow whose recording no key ends any more once `edit`
 * is made, though one does now. */
export const losingTheirEnd = (
  exits: EditableExit[],
  edit: WorkflowEdit,
): number[] => {
  const now = withoutEndIn(exits);
  return withoutEndIn(waysAfter(exits, edit)).filter(
    (circle) => circle > 0 && !now.includes(circle),
  );
};
