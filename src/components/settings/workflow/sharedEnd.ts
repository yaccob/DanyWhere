/**
 * DanyWhere: what a box says of its end where other keys reach it too: a
 * dictation's end reads every exit of the same end alike
 * (`set_steps_of_end`), so a change of its steps or pieces goes for their
 * dictations as well. The box names them before one changes anything, the
 * choice of a step says what it does there, and the page says it again once
 * the change is saved.
 */
import { createContext, useContext } from "react";
import { listNamed } from "./listNamed";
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
  several,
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

/** The ways into the states in which the key of a tap is down that aren't its
 * own `presses`: its release is theirs too. */
export const othersInto = (
  exits: readonly EditableExit[],
  presses: readonly EditableExit[],
): EditableExit[] =>
  exits.filter(
    (exit) =>
      presses.some(({ to }) => to === exit.to) &&
      !presses.some(({ id }) => id === exit.id),
  );

type Added = Extract<WorkflowEdit, { op: "add_exit" }>;

const partsOf = (edit: WorkflowEdit): WorkflowEdit[] =>
  edit.op === "several" ? edit.edits.flatMap(partsOf) : [edit];

/** `edit`, made at the tap of `presses`, for that tap alone: where others lead
 * to its release too (`othersInto`) and `edit` changes that, the tap gets a
 * state of its own in which its key is down, with the ways out the shared one
 * has but for what `edit` says, and the shared one stays as it is. What becomes
 * of the pieces at an end is that end's (`set_pieces_of_end`), and an edit that
 * names the other presses means them. */
export const forThisTap = (
  exits: readonly EditableExit[],
  presses: readonly EditableExit[],
  edit: WorkflowEdit,
): WorkflowEdit => {
  const others = othersInto(exits, presses);
  const shared = exits.filter(({ from }) =>
    others.some(({ to }) => to === from),
  );
  const parts = partsOf(edit);
  const names = (part: WorkflowEdit, { id }: EditableExit) =>
    "exit" in part && part.exit === id;
  const parted = shared.filter((exit) =>
    parts.some((part) => part.op !== "set_pieces_of_end" && names(part, exit)),
  );
  if (
    parted.length === 0 ||
    parts.some((part) => others.some((exit) => names(part, exit)))
  )
    return edit;
  const taken = parts.flatMap((part) =>
    [
      "to" in part ? part.to : null,
      "from" in part ? part.from : null,
      "circle" in part ? part.circle : null,
    ].flatMap((at) =>
      at !== null && typeof at === "object" && "new" in at ? [at.new] : [],
    ),
  );
  const own = new Map(
    [...new Set(parted.map(({ from }) => from))].map((circle, i) => [
      circle,
      { new: Math.max(-1, ...taken) + 1 + i },
    ]),
  );
  const at = (target: WorkflowTarget): WorkflowTarget =>
    ("circle" in target && own.get(target.circle)) || target;
  const leaving = shared.filter(({ from }) => own.has(from));
  const asIn = (exit: EditableExit): Added[] => {
    let one: Added = {
      op: "add_exit",
      from: at({ circle: exit.from }),
      on: exit.on,
      keys: exit.keys,
      ms: exit.ms,
      to: at({ circle: exit.to }),
      steps: exit.steps,
      // The same end of the lists, with what becomes of the pieces there.
      like: exit.end !== null || exit.entry || exit.pieces ? exit.id : null,
    };
    for (const part of parts.filter((part) => names(part, exit))) {
      // Another one comes in its place.
      if (part.op === "remove_exit") return [];
      if (part.op === "set_target") one = { ...one, to: part.to };
      if (part.op === "set_event")
        one = { ...one, on: part.on, keys: part.keys, ms: null };
      // Done otherwise it is an end of its own.
      if (part.op === "set_steps_of_end")
        one = { ...one, steps: part.steps, like: null };
      // They come along from the press whose steps it takes (`movingAll`).
      if (part.op === "set_pieces_of_end")
        one = {
          ...one,
          like:
            presses.find(({ pieces }) => pieces === part.pieces)?.id ?? null,
        };
    }
    return [one];
  };
  return several([
    ...leaving.flatMap(asIn),
    ...presses
      .filter(({ to }) => own.has(to))
      .map(
        ({ id, to }): WorkflowEdit => ({
          op: "set_target",
          exit: id,
          to: own.get(to)!,
        }),
      ),
    ...parts
      .filter((part) => !leaving.some((exit) => names(part, exit)))
      .map((part) =>
        part.op === "add_exit"
          ? { ...part, from: at(part.from), to: at(part.to) }
          : part,
      ),
  ]);
};

/** What makes a change at the box whose field is open that box's alone
 * (`forThisTap`): what is foreseen of a change is what is made of it. */
export const ForThisBox = createContext<(edit: WorkflowEdit) => WorkflowEdit>(
  (edit) => edit,
);
export const useForThisBox = () => useContext(ForThisBox);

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
