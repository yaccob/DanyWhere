/**
 * DanyWhere: which exits a change at a box is made of. It goes for the exits
 * that box stands for and for no other, also where another end does the same
 * (`set_steps_of_end`).
 */
import type { EditableExit } from "@/bindings";
import type { Step } from "./stepsOfExit";
import { several, type WorkflowEdit } from "./workflowEdits";

/** The change that gives the exits of a box the steps `steps`, each by itself. */
export const stepsOfBox = (
  exits: readonly EditableExit[],
  steps: Step[],
): WorkflowEdit =>
  several(exits.map(({ id }) => ({ op: "set_steps_of_end", exit: id, steps })));
