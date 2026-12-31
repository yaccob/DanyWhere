/**
 * DanyWhere: what the page "Workflow" knows of a circle beside its number:
 * its name, whether a recording runs in it and which, how a recording in it
 * can end and whether a command from outside ends it; which keys are down
 * there says `possibleHere.ts`. Read from the
 * stored workflow (`get_workflow_editing`), never from the picture.
 */
import type {
  EditableExit,
  Lacks,
  StatePhase,
  WorkflowEditing,
} from "@/bindings";
import type { DrawnCircle } from "@/lib/workflowDiagram/draw";
import { hasTypingGuard } from "@/lib/keyRegistration";
import { phaseThrough } from "./boxActions";
import { stepsOf } from "./stepsOfExit";

/** What runs in a circle. */
export type CirclePhase = StatePhase;

/** Where a transition leaves: the states of the workflow, and what runs there,
 * which the state clicked in the picture says and nothing else: the same state
 * of the workflow may be come to with a recording and without one. */
export type Here = Pick<DrawnCircle, "circles" | "phase" | "oneOf">;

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

/** Whether a recording runs `here` and no command from outside ends it. Which
 * exit ends one the program says (`EditableExit.end`), and whether it runs here:
 * not where it lacks something (`lacks`). One that carries the name of an end
 * and lets the recording go on, for want of an action, ends none either. */
export const noCommandEnds = (
  { exits }: Pick<WorkflowEditing, "exits">,
  { circles, phase }: Here,
  lacks: (exit: string) => readonly Lacks[],
): boolean =>
  phase !== "idle" &&
  circles.every(
    (circle) =>
      !exits.some(
        (exit) =>
          exit.from === circle &&
          exit.on === "command" &&
          exit.end !== null &&
          lacks(exit.id).length === 0 &&
          phaseThrough(stepsOf(exit), phase) === "idle",
      ),
  );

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
