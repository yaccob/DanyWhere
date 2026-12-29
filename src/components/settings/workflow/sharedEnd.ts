/**
 * DanyWhere: which exits a change at a box is made of. It goes for the exits
 * that box stands for and for no other, also where another end does the same
 * (`set_steps_of_end`).
 */
import { createContext, useContext } from "react";
import type { EditableExit } from "@/bindings";
import type { AllMoved } from "./boxActions";
import type { Step } from "./stepsOfExit";
import {
  several,
  type WorkflowEdit,
  type WorkflowTarget,
} from "./workflowEdits";

/** The change that gives the exits of a box the steps `steps`, each by itself. */
export const stepsOfBox = (
  exits: readonly EditableExit[],
  steps: Step[],
): WorkflowEdit =>
  several(exits.map(({ id }) => ({ op: "set_steps_of_end", exit: id, steps })));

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
