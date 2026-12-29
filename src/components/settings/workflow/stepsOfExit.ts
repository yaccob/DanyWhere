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
import type { Phase } from "@/lib/workflowDiagram/fromView";

/** A step as the file writes it. */
export type Step = Record<string, unknown> & { do: string };

/** The steps that deliver the text: moved freely among themselves. */
const DELIVERING = ["insert", "clipboard", "type_text", "send_key"];
const delivers = (step: Step | undefined) =>
  step !== undefined && DELIVERING.includes(step.do);
/** Removed and added, but only right after the recognition. */
export const POST_PROCESS = "post_process";
export { CHECK_NAMES };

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

/** A key that types a letter or a digit. */
const LETTER = /^[\p{L}\p{N}]$/u;

/** A step new on the page of a box on `keys`, as the file writes it. */
const newStep = (action: string, keys: string | null): Step =>
  action === "type_text"
    ? // A letter that ends a recording is most often to be typed itself; else
      // the person says what, and nothing is there before (`lacks`).
      { do: action, text: keys && LETTER.test(keys) ? keys : "" }
    : action === "send_key"
      ? // Which one the person says too: none is proposed.
        { do: action, key: "" }
      : { do: action };

/** What `step` still lacks: the text it appends or the key it presses. It is
 * kept in the form until the person says it, and never stored so. */
export const lacks = (step: Step): "text" | "key" | null =>
  step.do === "type_text" && !step.text
    ? "text"
    : step.do === "send_key" && !step.key
      ? "key"
      : null;

/** `steps` with one more: a delivering one last, the others right after the
 * recognition. */
export const added = (
  steps: Step[],
  action: string,
  keys: string | null = null,
): Step[] => {
  const step = newStep(action, keys);
  if (action === CHECK_NAMES) return withCheckNames(steps, () => step);
  if (!action.startsWith(POST_PROCESS)) return [...steps, step];
  const at = steps.findIndex((step) => step.do === "recognize");
  return [...steps.slice(0, at + 1), step, ...steps.slice(at + 1)];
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

/** What runs in the circle an exit leaves, in the picture's terms. */
export const phaseOf = (exit: EditableExit): Phase =>
  exit.phase === "secret"
    ? "ahead"
    : exit.phase === "text" || exit.phase === "instruction"
      ? exit.phase
      : "rest";
