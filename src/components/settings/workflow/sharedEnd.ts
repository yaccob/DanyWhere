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
