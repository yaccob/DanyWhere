/**
 * DanyWhere: what a box says of its end where other keys reach it too: a
 * dictation's end reads every exit of the same end alike
 * (`set_steps_of_end`), so a change of its steps or pieces goes for their
 * dictations as well. The box names them before one changes anything, the
 * choice of a step says what it does there, and the page says it again once
 * the change is saved.
 */
import { several } from "./workflowEdits";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import { combinationNamer } from "@/lib/keyLock";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { OTHER_KEY, type T } from "@/lib/workflowDiagram/fromView";
import type { AllMoved } from "./boxActions";
import { circleName } from "./circleNames";
import { POST_PROCESS, stepsOf, type Step } from "./stepsOfExit";
import {
  commandAsTyped,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

const B = "settings.workflow.box";
/** How many ways are named; of more, one fewer and how many are left. */
const NAMED = 3;

/** The steps whose adding reaches further than the text here: what the
 * choice says of each, and the page once it is saved. */
const FAR: Record<string, { before: string; after: string }> = {
  [POST_PROCESS]: { before: "sharedPostProcess", after: "nowPostProcess" },
  send_key: { before: "sharedSendKey", after: "nowSendKey" },
};

/** The other ways to the end of `exits`, those of one box, in words: their
 * keys, a command from outside last; empty where there are none. */
export const otherWays = (
  exits: EditableExit[],
  editing: WorkflowEditing,
  drawn: Drawn,
  os: OSType,
  t: T,
  language: string,
): string => {
  const own = exits[0];
  if (!own?.end) return "";
  const keysOf = combinationNamer(os, t, language);
  const named = (exit: EditableExit): string => {
    const keys = exit.keys ?? "";
    if (exit.on === "command")
      return t(`${B}.sharedCommand`, {
        command: ownRunIn(t(`${B}.sharedCommand`), commandAsTyped(keys)),
      });
    if (keys === OTHER_KEY) return t("settings.workflow.drawing.otherKey");
    // Pressing it goes without saying, but where the box's own key is let
    // go.
    const plain =
      exit.on === "press" && (exit.keys !== own.keys || own.on === "press");
    const event = t(`settings.workflow.edit.events.${exit.on}`);
    return plain ? keysOf(keys) : `${keysOf(keys)} (${event})`;
  };
  const last = (exit: EditableExit) => (exit.on === "command" ? 1 : 0);
  const names = editing.exits
    .filter((exit) => exit.end === own.end && !exits.includes(exit))
    .sort((a, b) => last(a) - last(b))
    .map((exit) =>
      // The box's own key, out of another circle.
      exit.on === own.on && exit.keys === own.keys
        ? t("settings.workflow.edit.commandIn", {
            command: named(exit),
            circle: circleName(exit.from, drawn, t, "in"),
          })
        : named(exit),
    );
  const ways = [...new Set(names)];
  const shown =
    ways.length > NAMED
      ? [
          ...ways.slice(0, NAMED - 1),
          t(`${B}.sharedMore`, { n: ways.length - NAMED + 1 }),
        ]
      : ways;
  return new Intl.ListFormat(language, { type: "conjunction" }).format(shown);
};

/** What adding the step `action` does at the other `ways`. */
export const doesThere = (
  action: string,
  ways: string,
  t: T,
): string | undefined =>
  ways && FAR[action] ? t(`${B}.${FAR[action].before}`, { ways }) : undefined;

/** What the page says once `edit`, one of the end of `exit`, is saved. */
export const savedThere = (
  edit: WorkflowEdit,
  exit: EditableExit,
  ways: string,
  os: OSType,
  t: T,
  language: string,
): string | undefined => {
  if (!ways) return undefined;
  const own = edit.op === "several" ? edit.edits[0] : edit;
  const steps = own.op === "set_steps_of_end" ? (own.steps as Step[]) : [];
  const of = (action: string, all: Step[]) =>
    all.filter((step) => step.do === action);
  const now = Object.keys(FAR).flatMap((action) => {
    const after = of(action, steps);
    if (after.length <= of(action, stepsOf(exit)).length) return [];
    const key = String(after[after.length - 1].key ?? "");
    const keys = combinationNamer(os, t, language)(key);
    return [t(`${B}.${FAR[action].after}`, { keys })];
  });
  return [t(`${B}.savedShared`, { ways }), ...now].join(" ");
};

/** The change that gives every exit of a box the steps `steps`: one for each
 * end, which the program carries to all its exits, and one for each exit that
 * ends nothing. */
export const stepsOfBox = (
  exits: readonly EditableExit[],
  steps: Step[],
): WorkflowEdit =>
  several(
    exits
      .filter(
        ({ end }, at) =>
          end === null || exits.findIndex((one) => one.end === end) === at,
      )
      .map(({ id }) => ({ op: "set_steps_of_end", exit: id, steps })),
  );

/** The change that takes all actions from the exits of a box, which lead to
 * `to` from then on where that is given. An exit whose end other boxes share
 * leaves it by one of its own in its place, so that those keep theirs. */
export const withoutSteps = (
  box: readonly EditableExit[],
  editing: Pick<WorkflowEditing, "exits">,
  to?: WorkflowTarget,
): WorkflowEdit[] => {
  const isShared = ({ end }: EditableExit) =>
    end !== null &&
    editing.exits.some((exit) => exit.end === end && !box.includes(exit));
  const own = box.filter((exit) => !isShared(exit));
  return [
    ...box.filter(isShared).flatMap((of): WorkflowEdit[] => [
      {
        op: "add_exit",
        from: { circle: of.from },
        on: of.on,
        keys: of.keys,
        ms: of.ms,
        to: to ?? { circle: of.to },
        steps: [],
        like: null,
      },
      { op: "remove_exit", exit: of.id },
    ]),
    ...(own.length ? [stepsOfBox(own, [])] : []),
    ...(to
      ? own.map(({ id }): WorkflowEdit => ({ op: "set_target", exit: id, to }))
      : []),
  ];
};

/** The change that gives the actions of one half of a tap to its other one
 * (`allAtOther`), with what becomes of the pieces there. */
export const movingAll = (
  { left, at, steps }: Extract<AllMoved, { cannot: null }>,
  editing: Pick<WorkflowEditing, "exits">,
): WorkflowEdit =>
  several([
    ...withoutSteps(left, editing),
    stepsOfBox(at, steps),
    ...(left[0].pieces
      ? at.map(
          ({ id }): WorkflowEdit => ({
            op: "set_pieces_of_end",
            exit: id,
            pieces: left[0].pieces,
          }),
        )
      : []),
  ]);
