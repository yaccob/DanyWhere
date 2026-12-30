/**
 * DanyWhere: the steps of an exit as the page "Workflow" changes them, by
 * the rules the core holds them to (`edit::carried_out`): the steps that
 * deliver the text may be removed, added and moved among themselves,
 * post-processing and "Check names" removed and added right after the
 * recognition; the others are always part of an end. What may be added
 * where, and what may go, says `boxActions.ts`. A dictation's end reads every
 * exit of the same end alike, so each change goes for the whole end
 * (`set_steps_of_end`). On the page a step is called an action (user,
 * 2026-12-28).
 */
import type { EditableExit, WorkflowStep } from "@/bindings";
import { STEP as CHECK_NAMES, withCheckNames } from "@/lib/checkNames";
import { PRESSED_KEY } from "@/lib/workflowDiagram/fromView";

/** A step as the file writes it. */
export type Step = Record<string, unknown> & { do: string };

/** The steps that deliver the text: moved freely among themselves. */
export const DELIVERING = [
  "insert",
  "clipboard",
  "type_text",
  "send_key",
  "append_typed",
];
const delivers = (step: Step | undefined) =>
  step !== undefined && DELIVERING.includes(step.do);
/** Removed and added, but only right after the recognition. */
export const POST_PROCESS = "post_process";
export { CHECK_NAMES };
/** The action that presses the key of its own box, chosen by a name of its
 * own: the step `send_key` with that key. */
export const PRESSED = "send_pressed_key";

export const stepsOf = (exit: EditableExit): Step[] =>
  Array.isArray(exit.steps) ? (exit.steps as unknown as Step[]) : [];

/** Whether `step` stands in no box: it always goes with another one. */
export const standsInNoBox = (step: Step): boolean =>
  step.do === "recognize" || step.do === "history";

/** The values in which a step differs from the workflow's defaults. */
export const ownOf = (step: Step): Record<string, unknown> =>
  step.values && typeof step.values === "object"
    ? (step.values as Record<string, unknown>)
    : {};

/** Whether the step at `at` may change places with the one `by` on. */
export const moves = (steps: Step[], at: number, by: number) =>
  delivers(steps[at]) && delivers(steps[at + by]);

export const moved = (steps: Step[], at: number, by: number): Step[] => {
  const next = [...steps];
  [next[at], next[at + by]] = [next[at + by], next[at]];
  return next;
};

/** A step new on the page, as the file writes it: which text or which key the
 * person says, and none is proposed (`lacks`). */
const newStep = (action: string): Step =>
  action === "type_text"
    ? { do: action, text: "" }
    : action === "send_key"
      ? { do: action, key: "" }
      : action === PRESSED
        ? { do: "send_key", key: PRESSED_KEY }
        : { do: action };

/** What `step` still lacks: the text it appends or the key it presses. It is
 * kept in the form until the person says it, and never stored so. */
export const lacks = (step: Step): "text" | "key" | null =>
  step.do === "type_text" && !step.text
    ? "text"
    : step.do === "send_key" && !step.key
      ? "key"
      : null;

/** `steps` with `step`: a delivering one last, the others right after the
 * recognition. */
export const placed = (steps: Step[], step: Step): Step[] => {
  if (step.do === CHECK_NAMES) return withCheckNames(steps, () => step);
  if (!step.do.startsWith(POST_PROCESS)) return [...steps, step];
  const at = steps.findIndex((step) => step.do === "recognize");
  return [...steps.slice(0, at + 1), step, ...steps.slice(at + 1)];
};

/** `steps` with a new one for `action`: at an end before what was typed, as
 * long as that is the last thing there. */
export const added = (steps: Step[], action: string): Step[] => {
  const ends = steps.some((step) => step.do === "recognize");
  const at =
    ends && steps[steps.length - 1].do === "append_typed" ? -1 : steps.length;
  return [...placed(steps.slice(0, at), newStep(action)), ...steps.slice(at)];
};

/** Where each step of `before` stands in `after`, the same end's steps once
 * they are others; `null` for one that is gone. A step that only holds
 * something else now is the one at its place. */
export const stepsNow = (before: Step[], after: Step[]): (number | null)[] => {
  const left = new Set(after.keys());
  const now: (number | null)[] = before.map(() => null);
  const pair = (is: (step: Step, at: number, to: number) => boolean) =>
    before.forEach((step, at) => {
      if (now[at] !== null) return;
      const to = [...left].find((to) => is(step, at, to));
      if (to === undefined) return;
      now[at] = to;
      left.delete(to);
    });
  const says = after.map((step) => JSON.stringify(step));
  pair((step, at, to) => at === to && JSON.stringify(step) === says[to]);
  pair((step, _at, to) => JSON.stringify(step) === says[to]);
  pair((step, at, to) => at === to && step.do === after[to].do);
  return now;
};

const text = (value: unknown) => (typeof value === "string" ? value : null);

/** A step as the picture reads it (`linesOfSteps`). */
export const asDrawn = (step: Step): WorkflowStep => ({
  action: step.do,
  prompt_id: text(step.prompt_id),
  earlier_dictations:
    typeof step.earlier_dictations === "boolean"
      ? step.earlier_dictations
      : null,
  text: text(step.text),
  key: text(step.key),
  values: Object.entries(ownOf(step)).map(([name, value]) => ({
    name,
    json: JSON.stringify(value),
  })),
});
