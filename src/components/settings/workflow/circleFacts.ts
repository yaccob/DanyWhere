/**
 * DanyWhere: what the page "Workflow" knows of a circle beside its number:
 * its name, whether a recording runs in it and which, which keys it takes
 * for granted as down, how a recording in it can end and whether a command
 * from outside ends it. Read from the
 * stored workflow (`get_workflow_editing`), never from the picture.
 */
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { hasTypingGuard } from "@/lib/keyRegistration";
import { identicalPress } from "@/lib/keyPress";
import { stepsOf } from "./stepsOfExit";

/** What runs in a circle, as `EditableExit.phase` names it. */
export type CirclePhase = "idle" | "secret" | "text" | "instruction";

/** The phase of `circle`: every one has a way out, which names it. */
export const phaseOfCircle = (
  editing: Pick<WorkflowEditing, "exits">,
  circle: number,
): CirclePhase =>
  circle === 0
    ? "idle"
    : ((editing.exits.find((exit) => exit.from === circle)
        ?.phase as CirclePhase) ?? "idle");

/** The circles in `phase`, in the workflow's order. */
export const circlesIn = (
  editing: Pick<WorkflowEditing, "exits" | "circles">,
  phase: CirclePhase,
): number[] =>
  editing.circles.filter((circle) => phaseOfCircle(editing, circle) === phase);

/** Whether a recording runs in each of `circles` and no command from outside
 * ends it there. Which exit ends one the program says (`EditableExit.end`);
 * a command that only leads on in a recording ends none. */
export const noCommandEnds = (
  editing: Pick<WorkflowEditing, "exits">,
  circles: readonly number[],
): boolean =>
  circles.length > 0 &&
  circles.every(
    (circle) =>
      phaseOfCircle(editing, circle) !== "idle" &&
      !editing.exits.some(
        (exit) =>
          exit.from === circle && exit.on === "command" && exit.end !== null,
      ),
  );

/** The keys `circle` waits for the release or the hold time of: whoever is
 * in it holds them. */
export const heldIn = (
  editing: Pick<WorkflowEditing, "exits">,
  circle: number,
): string[] => {
  const keys: string[] = [];
  for (const exit of editing.exits)
    if (
      exit.from === circle &&
      (exit.on === "release" || exit.on === "time") &&
      exit.keys !== null &&
      !keys.some((other) => identicalPress(other, exit.keys!))
    )
      keys.push(exit.keys);
  return keys;
};

/** The circle a recording goes on in with no key held, in the place of
 * `circle`: where letting go of its key leads without ending it, else the
 * first of the same phase that waits for no key. */
export const freeInstead = (
  editing: Pick<WorkflowEditing, "exits" | "circles">,
  circle: number,
): number | null => {
  const phase = phaseOfCircle(editing, circle);
  const free = (other: number) =>
    other !== circle &&
    phaseOfCircle(editing, other) === phase &&
    heldIn(editing, other).length === 0;
  const tapped = editing.exits.find(
    (exit) => exit.from === circle && exit.on === "release" && free(exit.to),
  );
  return tapped?.to ?? editing.circles.find(free) ?? null;
};

/** The key `circle` takes for granted that isn't down on the way there from
 * `from` by the press of `keys`; null where the way is good. */
export const missingKey = (
  editing: Pick<WorkflowEditing, "exits">,
  circle: number,
  from: number,
  keys: string,
): string | null => {
  const down = [keys, ...heldIn(editing, from)];
  return (
    heldIn(editing, circle).find(
      (held) => !down.some((other) => identicalPress(other, held)),
    ) ?? null
  );
};

/** The ends a recording in `phase` has in the workflow, one exit for each
 * end the dictation reads alike: first those pressed with no key held. */
export const endsOf = (
  editing: Pick<WorkflowEditing, "exits">,
  phase: CirclePhase,
): EditableExit[] => {
  const first = (exit: EditableExit) =>
    exit.on === "press" && heldIn(editing, exit.from).length === 0 ? 0 : 1;
  const ends: EditableExit[] = [];
  for (const exit of editing.exits
    .filter(
      (exit) =>
        exit.end !== null &&
        exit.phase === phase &&
        (exit.on === "press" || exit.on === "release") &&
        stepsOf(exit).some((step) => step.do === "stop_recording"),
    )
    .sort((a, b) => first(a) - first(b)))
    if (!ends.some((other) => other.end === exit.end)) ends.push(exit);
  return ends;
};

/** Whether `keys` alone type a character, which nobody can type while a
 * circle takes them: a letter, a digit, a sign or the space bar, with Shift
 * or without. */
export const typesACharacter = (keys: string): boolean => {
  if (hasTypingGuard(keys)) return false;
  const main = keys
    .split("+")
    .map((part) => part.trim().toLowerCase())
    .filter((part) => part !== "" && !/^(shift|fn|function)/.test(part));
  if (/\+\s*$/.test(keys)) main.push("+");
  return (
    main.length === 1 &&
    ([...main[0]].length === 1 ||
      main[0] === "space" ||
      SIGNS.has(main[0]) ||
      /^(num|numpad |keypad)\d$/.test(main[0]))
  );
};

/** The signs the core names in words (`key_combo::key`). */
const SIGNS = new Set([
  "minus",
  "equal",
  "equals",
  "leftbracket",
  "rightbracket",
  "backslash",
  "semicolon",
  "quote",
  "comma",
  "period",
  "slash",
  "grave",
  "backtick",
  "section",
]);

/** The name a person gave `circle`; null where it has none. */
export const nameOfCircle = (
  editing: Pick<WorkflowEditing, "circle_names">,
  circle: number,
): string | null =>
  editing.circle_names.find((one) => one.circle === circle)?.name ?? null;

/** How long a circle's name may be (`edit::CIRCLE_NAME_MAX`). */
export const CIRCLE_NAME_MAX = 40;
