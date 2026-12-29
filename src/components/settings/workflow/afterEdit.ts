/**
 * DanyWhere: whether a recording has an end, for what the form of a new key
 * proposes. In which states no key ends one the program says, of the workflow
 * that is stored (`WorkflowView.without_end`), to whose answers a test holds
 * this, and of a change before one makes it (`useForeseen.ts`).
 */
import type { EditableExit } from "@/bindings";
import { phaseThrough } from "./boxActions";
import type { CirclePhase } from "./circleFacts";
import { stepsOf, type Step } from "./stepsOfExit";

/** What of an exit a change here is about; `id` is empty for a new one. */
export type Way = Pick<
  EditableExit,
  "id" | "from" | "to" | "on" | "keys" | "steps" | "end"
>;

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
