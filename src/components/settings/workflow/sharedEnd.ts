/**
 * DanyWhere: what a box says of its end where other keys reach it too: a
 * dictation's end reads every exit of the same end alike
 * (`set_steps_of_end`), so a change of its steps or pieces goes for their
 * dictations as well. The box names them before one changes anything, the
 * choice of a step says what it does there, and the page says it again once
 * the change is saved.
 */
import { listNamed } from "./listNamed";
import { several } from "./workflowEdits";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import { combinationNamer } from "@/lib/keyLock";
import { samePress } from "@/lib/keyPress";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn } from "@/lib/workflowDiagram/draw";
import { OTHER_KEY, type T } from "@/lib/workflowDiagram/fromView";
import type { AllMoved, Effect } from "./boxActions";
import { circleName } from "./circleNames";
import {
  actionOf,
  POST_PROCESS,
  SEND_PRESSED,
  sendsPressed,
  stepsOf,
  type Step,
} from "./stepsOfExit";
import {
  commandAsTyped,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

const B = "settings.workflow.box";
/** How many ways are named (`listNamed`). */
const NAMED = 3;

/** The steps whose adding reaches further than the text here: what the
 * choice says of each, and the page once it is saved. */
const FAR: Record<string, { before: string; after: string }> = {
  [POST_PROCESS]: { before: "sharedPostProcess", after: "nowPostProcess" },
  send_key: { before: "sharedSendKey", after: "nowSendKey" },
  [SEND_PRESSED]: { before: "sharedSendKey", after: "nowSendKey" },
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
  return listNamed(ways, t, language, NAMED);
};

/** A key at a state: one way to end a recording. */
type Way = Pick<EditableExit, "from" | "keys">;

/** The keys that arrive twice where one of `ends` ends the recording: a step
 * of `steps` presses them, and another the key that ended it. */
const arrivingTwice = (
  steps: readonly Step[],
  ends: readonly Way[],
  editing: WorkflowEditing,
): string[] => {
  if (!steps.some(sendsPressed)) return [];
  const boxAt = (from: number, key: string) =>
    editing.exits.some(
      (exit) =>
        exit.from === from &&
        exit.on === "press" &&
        samePress(exit.keys ?? "", key),
    );
  return steps
    .filter((step) => step.do === "send_key" && !sendsPressed(step))
    .map((step) => String(step.key ?? ""))
    .filter((key, at, all) => all.findIndex((k) => samePress(k, key)) === at)
    .filter((key) =>
      ends.some(({ from, keys }) =>
        keys === OTHER_KEY ? !boxAt(from, key) : samePress(keys ?? "", key),
      ),
    );
};

/** The keys that reach the end `end`. */
const keysTo = (end: string | null, { exits }: WorkflowEditing): Way[] =>
  end === null
    ? []
    : exits.filter((exit) => exit.on !== "command" && exit.end === end);

/** The keys that arrive twice at `exits`, one box's. The same steps run at
 * every way to its end, so it may be another box's key. */
export const sentTwice = (
  exits: readonly EditableExit[],
  editing: WorkflowEditing,
): string[] => {
  const [own] = exits;
  return arrivingTwice(
    stepsOf(own),
    [
      ...exits.filter(({ on }) => on !== "command"),
      ...keysTo(own.end, editing),
    ],
    editing,
  );
};

/** The same of a new key `keys` out of `from` that does `does`, which may be
 * an end there is. */
export const sentTwiceByNew = (
  { steps, like }: Pick<Effect, "steps" | "like">,
  from: readonly number[],
  keys: string,
  editing: WorkflowEditing,
): string[] => {
  const end = editing.exits.find(({ id }) => id === like)?.end ?? null;
  // The state a new key is down in has no number yet.
  const at = from.length > 0 ? from : [-1];
  return arrivingTwice(
    steps,
    [
      ...(keys ? at.map((from) => ({ from, keys })) : []),
      ...keysTo(end, editing),
    ],
    editing,
  );
};

/** What adding the step `action` does at the other `ways`. */
const AFTER_TEXT = ["type_text", "send_key"];

export const doesThere = (
  action: string,
  ways: string,
  t: T,
): string | undefined =>
  [
    // Two actions that write after the text: which does what.
    AFTER_TEXT.includes(action) ? t(`${B}.does.${action}`) : "",
    ways && FAR[action] ? t(`${B}.${FAR[action].before}`, { ways }) : "",
  ]
    .filter(Boolean)
    .join(" ") || undefined;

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
  const parts = edit.op === "several" ? edit.edits : [edit];
  // One that leaves the end leaves the others as they are.
  if (parts.some((one) => one.op === "remove_exit")) return undefined;
  const [own] = parts;
  const steps = own.op === "set_steps_of_end" ? (own.steps as Step[]) : [];
  const of = (action: string, all: Step[]) =>
    all.filter((step) => actionOf(step) === action);
  const now = Object.keys(FAR).flatMap((action) => {
    const after = of(action, steps);
    if (after.length <= of(action, stepsOf(exit)).length) return [];
    const key = String(after[after.length - 1].key ?? "");
    const keys =
      action === SEND_PRESSED
        ? t("settings.workflow.steps.pressedKey")
        : combinationNamer(os, t, language)(key);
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
 * `to` from then on where that is given. An exit that ends a dictation leaves
 * that end by one of its own in its place: one of the lists' ends has its steps
 * for good, and other boxes may share it and keep theirs. */
export const withoutSteps = (
  box: readonly EditableExit[],
  to?: WorkflowTarget,
): WorkflowEdit[] =>
  box.flatMap((of): WorkflowEdit[] =>
    of.end === null
      ? [
          stepsOfBox([of], []),
          ...(to ? [{ op: "set_target" as const, exit: of.id, to }] : []),
        ]
      : [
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
        ],
  );

/** The change that gives the actions of one half of a tap to its other one
 * (`allAtOther`), with what becomes of the pieces there. */
export const movingAll = ({
  left,
  at,
  steps,
}: Extract<AllMoved, { cannot: null }>): WorkflowEdit =>
  several([
    ...withoutSteps(left),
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
