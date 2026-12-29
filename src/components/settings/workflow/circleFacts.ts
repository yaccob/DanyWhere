/**
 * DanyWhere: what the page "Workflow" knows of a circle beside its number:
 * its name, whether a recording runs in it and which, how a recording in it
 * can end and whether a command from outside ends it; which keys are down
 * there says `possibleHere.ts`. Read from the
 * stored workflow (`get_workflow_editing`), never from the picture.
 */
import type { EditableExit, StatePhase, WorkflowEditing } from "@/bindings";
import { hasTypingGuard } from "@/lib/keyRegistration";
import { keysAt, surelyDownAt } from "./possibleHere";
import { stepsOf } from "./stepsOfExit";

/** What runs in a circle, as `EditableExit.phase` names it. */
export type CirclePhase = StatePhase;

/** The phase of `circle`, as the program says it (`keys_at`), else as a way
 * out of it names it. */
export const phaseOfCircle = (
  editing: Pick<WorkflowEditing, "exits" | "keys_at">,
  circle: number,
): CirclePhase =>
  circle === 0
    ? "idle"
    : (keysAt(editing, circle)?.phase ??
      (editing.exits.find((exit) => exit.from === circle)?.phase as
        | CirclePhase
        | undefined) ??
      "idle");

/** Whether `circle` is only on the way to rest: nothing but the release of the
 * keys an end left down leads out of it. The program has such circles between
 * an end and rest; an end that leads to one ends as one that leads to rest.
 * Releases that lead round in a circle never come there (`before`: the circles
 * already on the way). */
export const onlyWaits = <
  Way extends { from: number; to: number | null; on: string },
>(
  ways: readonly Way[],
  circle: number,
  does: (way: Way) => boolean,
  before: readonly number[] = [],
): boolean => {
  const out = ways.filter((way) => way.from === circle);
  return (
    circle !== 0 &&
    !before.includes(circle) &&
    out.length > 0 &&
    out.every(
      (way) =>
        way.on === "release" &&
        !does(way) &&
        (!way.to || onlyWaits(ways, way.to, does, [...before, circle])),
    )
  );
};

/** Where `exit` leads: rest too, where only releases are still to come. */
export const leadsTo = (
  editing: Pick<WorkflowEditing, "exits">,
  exit: EditableExit,
): number => (isOnTheWay(editing, exit.to) ? 0 : exit.to);

const isOnTheWay = (
  editing: Pick<WorkflowEditing, "exits">,
  circle: number,
): boolean =>
  onlyWaits(editing.exits, circle, (one) => stepsOf(one).length > 0);

/** The circles an exit can be led to, and `there`, where it leads. What only
 * waits before rest is no place to choose: whoever leads an exit to rest gets
 * the releases that belong to its own way. */
export const canBeLedTo = (
  editing: Pick<WorkflowEditing, "exits" | "circles">,
  there?: number,
): number[] =>
  editing.circles.filter(
    (circle) => circle === there || !isOnTheWay(editing, circle),
  );

/** The circles in `phase` an exit can be led to, in the workflow's order. */
export const circlesIn = (
  editing: Pick<WorkflowEditing, "exits" | "circles" | "keys_at">,
  phase: CirclePhase,
): number[] =>
  canBeLedTo(editing).filter(
    (circle) => phaseOfCircle(editing, circle) === phase,
  );

/** Whether a recording runs in each of `circles` and no command from outside
 * ends it there. Which exit ends one the program says (`EditableExit.end`);
 * a command that only leads on in a recording ends none. */
export const noCommandEnds = (
  editing: Pick<WorkflowEditing, "exits" | "keys_at">,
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

/** The circle a recording goes on in with no key held, in the place of
 * `circle`: where letting go of its key leads without ending it, else the
 * first of the same phase in which no key is down. */
export const freeInstead = (
  editing: Pick<WorkflowEditing, "exits" | "circles" | "keys_at">,
  circle: number,
): number | null => {
  const phase = phaseOfCircle(editing, circle);
  const free = (other: number) =>
    other !== circle &&
    phaseOfCircle(editing, other) === phase &&
    surelyDownAt(editing, [other]).length === 0;
  const tapped = editing.exits.find(
    (exit) => exit.from === circle && exit.on === "release" && free(exit.to),
  );
  return tapped?.to ?? editing.circles.find(free) ?? null;
};

/** The ends a recording in `phase` has in the workflow, one exit for each
 * end the dictation reads alike. */
export const endsOf = (
  editing: Pick<WorkflowEditing, "exits" | "keys_at">,
  phase: CirclePhase,
): EditableExit[] => {
  const ends: EditableExit[] = [];
  for (const exit of editing.exits)
    if (
      exit.end !== null &&
      exit.phase === phase &&
      (exit.on === "press" || exit.on === "release") &&
      stepsOf(exit).some((step) => step.do === "stop_recording") &&
      !ends.some((other) => other.end === exit.end)
    )
      ends.push(exit);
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

/** Whether `box` is a key that begins a recording at rest. */
export const isStart = (
  box: { from: number; on: string; exits: string[] },
  editing: Pick<WorkflowEditing, "exits"> | null,
): boolean =>
  box.from === 0 &&
  box.on === "press" &&
  !!editing?.exits.some(
    (exit) =>
      box.exits.includes(exit.id) &&
      stepsOf(exit).some((step) => step.do.startsWith("start_")),
  );
