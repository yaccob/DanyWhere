/**
 * DanyWhere: what a box says of its end where other keys reach it too: a
 * dictation's end reads every exit of the same end alike
 * (`set_steps_of_end`), so a change of its steps or pieces goes for their
 * dictations as well. The box names them before one changes anything, the
 * choice of a step says what it does there, and the page says it again once
 * the change is saved.
 */
import { createContext, useContext } from "react";
import type { EditableExit, WorkflowEditing } from "@/bindings";
import { ownRunIn } from "@/lib/bidi";
import { combinationNamer } from "@/lib/keyLock";
import type { OSType } from "@/lib/utils/keyboard";
import type { Drawn, DrawnBox } from "@/lib/workflowDiagram/draw";
import { OTHER_KEY, type T } from "@/lib/workflowDiagram/fromView";
import type { AllMoved } from "./boxActions";
import { circleName } from "./circleNames";
import { boxOf, type Chosen, type Renamed } from "./followPicture";
import { oneTapOf } from "./landing";
import { POST_PROCESS, stepsOf, type Step } from "./stepsOfExit";
import {
  commandAsTyped,
  several,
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
  const parts = edit.op === "several" ? edit.edits : [edit];
  // One that leaves the end leaves the others as they are.
  if (parts.some((one) => one.op === "remove_exit")) return undefined;
  const [own] = parts;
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

type ChosenBox = Extract<Chosen, { kind: "box" }>;
interface Shown {
  drawn: Drawn;
  editing: WorkflowEditing;
}

/** The exits the field open at `chosen` isn't for, in the workflow `after` a
 * change: those it wasn't opened with. The picture draws states that do the
 * same as one, so a change may bring another key's exit into the box that is
 * open, and the next one must not go for that too. An exit that is new is the
 * field's own. The program may number exits and states anew, so the others are
 * found by the keys that lead to them from rest, none of which is the field's;
 * those come to only through it by their number. */
const theirsThere = (
  chosen: ChosenBox,
  before: Shown,
  after: Shown,
  renamed?: Renamed | null,
): ReadonlySet<string> => {
  const [had, has] = [before.editing.exits, after.editing.exits];
  const theirs = chosen.theirs ?? notOf(chosen, before);
  const is = (one: EditableExit, from: number, was: EditableExit) =>
    one.from === from &&
    one.on === was.on &&
    (one.keys === was.keys ||
      (!!renamed && was.keys === renamed.from && one.keys === renamed.to));
  const found = new Map<string, string>();
  const walked: [was: number, now: number][] = [[0, 0]];
  for (const [was, now] of walked)
    for (const exit of had) {
      if (exit.from !== was || !theirs.has(exit.id) || found.has(exit.id))
        continue;
      const there = has.find((one) => is(one, now, exit));
      if (!there) continue;
      found.set(exit.id, there.id);
      walked.push([exit.to, there.to]);
    }
  for (const exit of had) {
    if (!theirs.has(exit.id) || found.has(exit.id)) continue;
    const there = has.find(({ id }) => id === exit.id);
    if (there && is(there, exit.from, exit)) found.set(exit.id, there.id);
  }
  return new Set(found.values());
};

/** All exits but those of the box `chosen`, which has its field opened just
 * now: with the other half of its tap, where that is this tap's alone. */
const notOf = (
  chosen: Chosen,
  { drawn, editing }: Shown,
): ReadonlySet<string> => {
  const box = boxOf(drawn, chosen);
  const tap = box && oneTapOf(drawn, box);
  const own = new Set([...(box?.exits ?? []), ...(tap?.first.exits ?? [])]);
  const presses = editing.exits.filter(({ id }) =>
    tap?.first.exits.includes(id),
  );
  if (tap && othersInto(editing.exits, presses).length === 0)
    for (const id of tap.release.exits) own.add(id);
  return new Set(editing.exits.flatMap(({ id }) => (own.has(id) ? [] : [id])));
};

/** Where the field open at the box `chosen` is in the picture drawn after a
 * change, `next` being where the picture's own way leads (`chosenThere`), and
 * the exits it isn't for there (`theirsThere`). Drawn as one with another box
 * and apart again, it goes with its own exits. */
export const fieldThere = (
  chosen: ChosenBox,
  next: Chosen | null,
  before: Shown,
  after: Shown,
  renamed?: Renamed | null,
): Chosen | null => {
  const theirs = theirsThere(chosen, before, after, renamed);
  const own = (box: DrawnBox | undefined) =>
    !!box?.exits.some((id) => !theirs.has(id));
  const was = boxOf(before.drawn, chosen);
  const box = boxOf(after.drawn, next);
  const there = own(box)
    ? box
    : (after.drawn.boxes.find(
        (one) =>
          one.on === was?.on &&
          one.exits.some((id) => was.exits.includes(id) && !theirs.has(id)),
      ) ?? box);
  return there ? { kind: "box", k: there.k, theirs } : null;
};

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
